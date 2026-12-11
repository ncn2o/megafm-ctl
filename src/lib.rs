//! megafm-ctl — MEGAfm control-integration plugin (CLAP, nih-plug).
//!
//! P1 one-way MVP (SPEC §2.2). See ARCHITECTURE.md for the decisions and
//! the thread picture. `process()` does exactly the SPEC §9 four things:
//!
//! 1. scheduler tick: Effective values → wire values, coalesced and budgeted,
//!    emitted as NRPN (or legacy CC) at sample 0 of the block;
//! 2. every host event passes through once, untouched, after our CCs;
//! 3. `MIDI In Port` changes are handed to the background thread;
//! 4. the midir queue is drained into counters (P1: diagnostics only).

mod editor;
pub mod log;
pub mod midi_in;
pub mod midi_out;
pub mod params;
pub mod port_lock;
pub mod scene;
pub mod sched;
pub mod shared;
pub mod sysex_out;

// The knowledge layer lives in `ym2612-core`; re-exported so the plugin,
// its tests and examples keep their `megafm_ctl::registry` paths.
pub use ym2612_core::{dump, music, nrpn, registry};

use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use nih_plug::prelude::*;
use rtrb::Consumer;

use midi_in::{Counters, MidiIn, RxMsg};
use params::{MegafmParams, Profile};
use sched::{Scheduler, Tx, ValueSource};
use shared::Shared;

/// Capacity of the midir → process() queue (P0: never above a few entries).
const RX_QUEUE: usize = 4096;
/// Transactions one block may carry at most (ARCHITECTURE decision 5).
/// How long a slot stays on hold after the unit reported it, if the GUI
/// never writes it into Base (editor closed): SPEC §8.1 "GUI 關閉時只更新
/// Last Reported" — the hold simply expires and nothing is sent.
const HOLD_SECS: f32 = 2.0;
const BURST: u32 = 4;

/// Work for the nih-plug background thread.
#[derive(Clone, Copy, Debug)]
pub enum Task {
    /// (Re)open the preferred MIDI In port from `params.midi_in`.
    Connect,
    /// Hotplug check: reopen a missing port, drop a vanished one.
    Poll,
    /// End idle Follow gestures (decision 26), posted by `process()`.
    CloseGestures,
    /// Write the pending scene switch to the log (`Shared::scene_log_line`).
    LogScene,
    /// A scene switch to this scene: set its LFO link table.
    SceneLinks(i32),
    /// SysEx resend of refused values (decision 27), for the log.
    SysEx(SxLog),
    /// (Re)open the preferred MIDI Out port from `params.midi_out`.
    ConnectOut,
    /// Send `Shared::sx_buf` on the direct MIDI Out (decision 28).
    SendSysEx,
}

/// What a SysEx resend did. Slot masks: bit `slot` of the patch registry.
#[derive(Clone, Copy, Debug)]
pub enum SxLog {
    Sent(u128),
    Checked { ok: bool, still: u128 },
    NoDump,
}

/// Blocks between hotplug polls, in seconds of audio.
const POLL_SECS: f32 = 2.0;

/// Scheduler value source over the bound parameter pointers.
struct PtrSource<'a>(&'a [ParamPtr]);

impl ValueSource for PtrSource<'_> {
    #[inline]
    fn plain(&self, slot: usize) -> i32 {
        // SAFETY: the pointers target `MegafmCtl::params`, which lives as long
        // as the plugin instance; `PtrSource` never outlives a `process()` call.
        unsafe { self.0[slot].modulated_plain_value() }.round() as i32
    }
}

/// Host Effective plain value of `slot`.
#[inline]
fn host_plain(ptrs: &[ParamPtr], slot: usize) -> i32 {
    // SAFETY: as for `PtrSource`.
    unsafe { ptrs[slot].modulated_plain_value() }.round() as i32
}

/// Host Base (unmodulated) plain value of `slot`: what automation, a GUI
/// edit or Follow writes. The scene layer watches this one, so Bitwig
/// modulation does not take a slot out of its scene (decision 25).
#[inline]
fn base_plain(ptrs: &[ParamPtr], slot: usize) -> i32 {
    // SAFETY: as for `PtrSource`.
    unsafe { ptrs[slot].unmodulated_plain_value() }.round() as i32
}

/// A scene value with the host's modulation on top: the offset Bitwig adds
/// to the Base, in normalized units as Bitwig applies it, added to the
/// scene value instead and clamped to the range. No modulation → `held`.
///
/// # Safety
/// `ptr` must point at a live parameter.
#[inline]
pub(crate) unsafe fn scene_with_modulation(ptr: ParamPtr, held: i32) -> i32 {
    let offset = ptr.modulated_normalized_value() - ptr.unmodulated_normalized_value();
    if offset == 0.0 {
        return held;
    }
    let n = (ptr.preview_normalized(held as f32) + offset).clamp(0.0, 1.0);
    ptr.preview_plain(n).round() as i32
}

/// Scheduler value source: the scene layer over the host parameters
/// (decision 25).
struct SceneSource<'a> {
    ptrs: &'a [ParamPtr],
    layer: &'a scene::SceneLayer,
}

impl ValueSource for SceneSource<'_> {
    #[inline]
    fn plain(&self, slot: usize) -> i32 {
        match self.layer.held(slot) {
            scene::NONE => host_plain(self.ptrs, slot),
            // SAFETY: as for `PtrSource`.
            held => unsafe { scene_with_modulation(self.ptrs[slot], held) },
        }
    }
}

pub struct MegafmCtl {
    params: Arc<MegafmParams>,
    shared: Arc<Shared>,
    /// Registry slot → host parameter, bound once at construction.
    ptrs: Vec<ParamPtr>,
    sched: Scheduler,
    sample_rate: f32,
    rx_counters: Arc<Counters>,
    rx: Consumer<RxMsg>,
    /// Handed to the task executor; `None` afterwards.
    /// Shared with the task executor so `deactivate()` can close the port:
    /// Bitwig keeps a deleted device alive for undo, so a lock held by an
    /// instance that will never be dropped would block every other one.
    midi_in: Arc<Mutex<Option<MidiIn>>>,
    /// Direct MIDI Out for SysEx (decision 28), used on the background thread.
    midi_out: Arc<Mutex<midi_out::MidiOut>>,
    decoder: nrpn::Decoder,
    /// Sample clock of the next hotplug poll.
    next_poll: u64,
    clock: u64,
    /// MIDI In was open at the end of the last block (auto Read on open).
    port_was_open: bool,
    /// Scene overrides over the host parameters (decision 25).
    scene: scene::SceneLayer,
    /// SysEx resend of refused values (decision 27) and the slots it sent.
    resend: sysex_out::Resend,
    sx_sent: u128,
}

impl Default for MegafmCtl {
    fn default() -> Self {
        let params = Arc::new(MegafmParams::default());
        let map: HashMap<String, ParamPtr> = params
            .param_map()
            .into_iter()
            .map(|(id, ptr, _)| (id, ptr))
            .collect();
        let ptrs: Vec<ParamPtr> = registry::patch()
            .iter()
            .map(|d| map[d.id])
            .collect();
        let (producer, rx) = rtrb::RingBuffer::new(RX_QUEUE);
        let rx_counters = Arc::new(Counters::new());
        let shared = Arc::new(Shared::new());
        let _ = shared.ptrs.set(ptrs.clone());
        let _ = shared.links.set(params.lfo_links.clone());
        let mut sched = Scheduler::new();
        sched.seed(&PtrSource(&ptrs));
        ctl_log!("=== instance created v{} log={:?}", env!("CARGO_PKG_VERSION"), log::path());
        Self {
            params,
            shared: shared.clone(),
            ptrs,
            sched,
            sample_rate: 48_000.0,
            rx_counters: rx_counters.clone(),
            rx,
            midi_in: Arc::new(Mutex::new(Some(MidiIn::new(producer, rx_counters, shared.clone())))),
            midi_out: Arc::new(Mutex::new(midi_out::MidiOut::new(shared))),
            decoder: nrpn::Decoder::new(),
            next_poll: 0,
            clock: 0,
            port_was_open: false,
            scene: scene::SceneLayer::new(),
            resend: sysex_out::Resend::default(),
            sx_sent: 0,
        }
    }
}

impl Drop for MegafmCtl {
    fn drop(&mut self) {
        self.release_port();
        ctl_log!("=== instance dropped");
    }
}

impl MegafmCtl {
    /// Close the MIDI In port and give up its cross-process lock. Called on
    /// deactivate and drop: a device Bitwig has deleted stays alive for undo
    /// (measured 2026-09-10: a second instance was refused for minutes after
    /// the first was removed), so waiting for Drop is not enough.
    fn release_port(&self) {
        if let Ok(mut guard) = self.midi_in.lock() {
            if let Some(m) = guard.as_mut() {
                if m.is_open() {
                    ctl_log!("midir: releasing the port (deactivated / dropped)");
                    m.close();
                }
            }
        }
        if let Ok(mut out) = self.midi_out.lock() {
            if out.is_open() {
                out.close();
            }
        }
    }
}

impl Plugin for MegafmCtl {
    const NAME: &'static str = "MEGAfm Controller";
    const VENDOR: &'static str = "ncn2o";
    const URL: &'static str = "https://github.com/ncn2o/megafm-ctl";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    // Note effect: no audio at all (P0 Q5: Bitwig accepts this in the HW
    // Instrument's Note FX slot).
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[];
    const MIDI_INPUT: MidiConfig = MidiConfig::MidiCCs;
    const MIDI_OUTPUT: MidiConfig = MidiConfig::MidiCCs;
    const SAMPLE_ACCURATE_AUTOMATION: bool = true;

    type SysExMessage = sysex_out::Sx;
    type BackgroundTask = Task;

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, async_executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        editor::create(
            self.params.clone(),
            self.shared.clone(),
            self.rx_counters.clone(),
            async_executor,
        )
    }

    fn task_executor(&mut self) -> TaskExecutor<Self> {
        let midi_in = self.midi_in.clone();
        let pref = self.params.midi_in.clone();
        let shared = self.shared.clone();
        let scenes = self.params.scenes.clone();
        let midi_out = self.midi_out.clone();
        let out_pref = self.params.midi_out.clone();
        // Throughput log with the editor closed: the GUI's once-a-second line
        // stops with the window, and a day of use (2026-09-11/12) logged nine
        // active seconds against 6880 transactions. This runs on every 2 s
        // poll, writes when something was sent, and heartbeats otherwise.
        let last = Mutex::new((std::time::Instant::now(), 0u64, 0u32));
        Box::new(move |task| {
            if let Task::SceneLinks(to) = task {
                let n = shared.apply_scene_links(&scenes, to);
                if n > 0 {
                    ctl_log!("scene {to}: {n} LFO links change");
                }
                return;
            }
            if let Task::LogScene = task {
                ctl_log!("{}", shared.scene_log_line());
                shared.scene_log_posted.store(false, Ordering::Release);
                return;
            }
            if let Task::SendSysEx = task {
                let len = (shared.sx_len.load(Ordering::Acquire) as usize).min(shared.sx_buf.len());
                let bytes: Vec<u8> = shared.sx_buf[..len].iter().map(|b| b.load(Ordering::Relaxed)).collect();
                let ok = midi_out.lock().map(|mut o| o.send(&bytes)).unwrap_or(false);
                if !ok {
                    ctl_log!("sysex 91: direct MIDI Out not available, {len} bytes not sent");
                }
                return;
            }
            if matches!(task, Task::ConnectOut | Task::Poll) {
                let (oid, oname) = out_pref.read().map(|p| (p.id.clone(), p.name.clone())).unwrap_or_default();
                if let Ok(mut o) = midi_out.lock() {
                    if matches!(task, Task::ConnectOut) {
                        o.open_pref(&oid, &oname);
                        return;
                    }
                    o.poll(&oid, &oname);
                }
            }
            if let Task::SysEx(e) = task {
                let names = |mask: u128| {
                    registry::patch()
                        .iter()
                        .enumerate()
                        .filter(|(slot, _)| mask >> slot & 1 == 1)
                        .map(|(slot, d)| format!("{}={}", d.id, shared.last_sent[slot].load(Ordering::Relaxed)))
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                match e {
                    SxLog::Sent(m) => ctl_log!("sysex 91: resend refused {}", names(m)),
                    SxLog::Checked { ok: true, .. } => ctl_log!("sysex 91: check dump shows the values in place"),
                    SxLog::Checked { ok: false, still } => ctl_log!(
                        "sysex 91: still refused after resend: {} (host or cable dropped the SysEx?)",
                        names(still)
                    ),
                    SxLog::NoDump => ctl_log!("sysex 91: no dump came back; resend paused"),
                }
                return;
            }
            if let Task::CloseGestures = task {
                let n = shared.close_gestures_bg(false);
                shared.gesture_close_posted.store(false, Ordering::Release);
                if n > 0 {
                    ctl_log!("bg: follow gesture ended ({n} params)");
                }
                return;
            }
            let (id, name) = pref
                .read()
                .map(|p| (p.id.clone(), p.name.clone()))
                .unwrap_or_default();
            if let Ok(mut guard) = midi_in.lock() {
                let Some(m) = guard.as_mut() else { return };
                match task {
                    Task::Connect => {
                        m.open_pref(&id, &name);
                    }
                    Task::CloseGestures | Task::LogScene | Task::SceneLinks(_) | Task::SysEx(_) | Task::ConnectOut | Task::SendSysEx => {}
                    Task::Poll => {
                        m.poll(&id, &name);
                        if !shared.editor_open.load(Ordering::Relaxed) {
                            if let Ok(mut last) = last.lock() {
                                let now = std::time::Instant::now();
                                let total = shared.tx_total.load(Ordering::Relaxed);
                                let dt = now.duration_since(last.0).as_secs_f32().max(0.001);
                                last.2 += 1;
                                if total != last.1 || last.2 >= 30 {
                                    ctl_log!(
                                        "bg: tx_total={total} tx/s={:.0} queue={} cc_fallback={} refused_lsb={}",
                                        (total - last.1) as f32 / dt,
                                        shared.queue_depth.load(Ordering::Relaxed),
                                        shared.tx_cc_fallback.load(Ordering::Relaxed),
                                        shared.refused_lsb.load(Ordering::Relaxed),
                                    );
                                    *last = (now, total, 0);
                                }
                            }
                        }
                    }
                }
            }
        })
    }

    fn deactivate(&mut self) {
        // No gesture may outlive processing: nothing would post its end.
        self.shared.close_gestures_bg(true);
        // Reactivation reopens through the 2 s hotplug poll in process().
        self.release_port();
    }

    fn initialize(
        &mut self,
        _audio_io_layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        context: &mut impl InitContext<Self>,
    ) -> bool {
        self.sample_rate = buffer_config.sample_rate;
        // (b)-lite (decision 14): the fork hands us the wrapper's GuiContext so
        // follow mode can write host parameters with the editor closed.
        if let Ok(mut g) = self.shared.gui_ctx.lock() {
            if g.is_none() {
                *g = context.gui_context();
                ctl_log!("initialize: gui context {}", if g.is_some() { "available" } else { "not provided by this wrapper" });
            }
        }
        self.shared
            .sample_rate_bits
            .store(buffer_config.sample_rate.to_bits(), Ordering::Relaxed);
        // State may have just been restored: treat it as what the hardware
        // has, never auto-apply (SPEC §10). A project saved on a scene
        // reopens with that scene in force, also without sending.
        if let Ok(scenes) = self.params.scenes.read() {
            self.shared.load_scenes(&scenes);
        }
        let shared = &self.shared;
        let ptrs = &self.ptrs;
        shared.links_scene.store(self.params.scene.value(), Ordering::Release);
        self.scene.seed(|s| base_plain(ptrs, s), self.params.scene.value(), |n, s| shared.scene_value(n, s));
        self.sched.seed(&SceneSource { ptrs: &self.ptrs, layer: &self.scene });
        ctl_log!(
            "initialize: sr={} max_block={} mode={:?}",
            buffer_config.sample_rate,
            buffer_config.max_buffer_size,
            buffer_config.process_mode
        );
        true
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        // SPEC §9: no allocation, no locks, no logging, no I/O in here.
        let shared = &self.shared;
        shared.process_calls.fetch_add(1, Ordering::Relaxed);
        shared
            .playing
            .store(context.transport().playing, Ordering::Relaxed);
        if shared.apply_requested.swap(false, Ordering::AcqRel) {
            self.sched.request_apply_all();
        }
        // Follow mode (decision 18): a value the unit reported puts its slot on
        // hold so the old Base is not sent back before the GUI has written the
        // new one; the GUI's release marks it sent. With follow off the flags
        // are drained and ignored — the plugin neither follows nor fights.
        let follow = self.params.conn.follow.value();
        shared.follow_on.store(follow, Ordering::Relaxed);
        shared.clock.store(self.clock, Ordering::Relaxed);
        let hold_samples = (self.sample_rate * HOLD_SECS) as u64;
        let scene_in = scene::StepIn {
            scene: self.params.scene.value(),
            reapply: shared.scene_reapply.swap(false, Ordering::AcqRel),
            drop_all: shared.scene_drop_all.swap(false, Ordering::AcqRel),
        };
        for slot in 0..registry::PATCH_LEN {
            // Modulation clock for follow mode (Effective ≠ Base → modulated).
            // SAFETY: `ptrs` target `self.params`.
            let (base, eff) = unsafe { (self.ptrs[slot].unmodulated_plain_value(), self.ptrs[slot].modulated_plain_value()) };
            if (base - eff).abs() > 0.01 {
                shared.modulated_at[slot].store(self.clock.max(1), Ordering::Relaxed);
            }
            if shared.hw_sync[slot].swap(false, Ordering::AcqRel) && follow {
                self.sched.hold(slot, hold_samples);
                // The unit now holds the panel's value; a scene must not
                // send its own back.
                self.scene.drop_slot(slot);
            }
            if shared.hw_release[slot].swap(false, Ordering::AcqRel) {
                let raw = shared.hw_patch[slot].load(Ordering::Relaxed);
                if raw >= 0 {
                    let def = &registry::patch()[slot];
                    self.sched.release(slot, def.to_raw(def.from_raw(raw as u8)));
                }
            }
        }

        // Scene layer: host moves drop overrides, a scene change sets them.
        {
            let applies = self.scene.applies(&scene_in);
            // `process()` may not log (SPEC 9): record the targets around the
            // switch, a background task writes the line.
            let log = applies && !shared.scene_log_posted.load(Ordering::Acquire);
            if log {
                let src = SceneSource { ptrs: &self.ptrs, layer: &self.scene };
                for slot in 0..registry::PATCH_LEN {
                    shared.scene_log_before[slot].store(src.plain(slot), Ordering::Relaxed);
                }
            }
            let ptrs = &self.ptrs;
            self.scene.step(|s| base_plain(ptrs, s), scene_in, |n, s| shared.scene_value(n, s));
            for slot in 0..registry::PATCH_LEN {
                shared.scene_held[slot].store(self.scene.held(slot), Ordering::Relaxed);
            }
            if log {
                let src = SceneSource { ptrs: &self.ptrs, layer: &self.scene };
                for slot in 0..registry::PATCH_LEN {
                    shared.scene_log_after[slot].store(src.plain(slot), Ordering::Relaxed);
                }
                shared.scene_log_scene.store(scene_in.scene, Ordering::Release);
                shared.scene_log_posted.store(true, Ordering::Release);
                context.execute_background(Task::LogScene);
            } else if applies {
                shared.scene_log_skipped.fetch_add(1, Ordering::Relaxed);
            }
            if applies {
                context.execute_background(Task::SceneLinks(scene_in.scene));
            }
        }

        // Hardware LFO link edits from the GUI → the scheduler's link queue.
        for lfo in 0..3u8 {
            let on = shared.link_on[lfo as usize].swap(0, Ordering::AcqRel);
            let off = shared.link_off[lfo as usize].swap(0, Ordering::AcqRel);
            for pot in 0..sched::LINK_POTS as u8 {
                if on >> pot & 1 == 1 {
                    self.sched.request_link(lfo, pot, true);
                } else if off >> pot & 1 == 1 {
                    self.sched.request_link(lfo, pot, false);
                }
            }
        }

        // 1. Scheduler tick → our CCs first, at sample 0 (time-ordered output).
        let conn = &self.params.conn;
        let cfg = sched::Config {
            rate_per_s: conn.rate_limit.value() as f32,
            min_interval_ms: conn.min_interval_ms.value() as f32,
            burst: BURST,
        };
        let channel = (conn.channel.value() - 1).clamp(0, 15) as u8;
        let profile = conn.profile.value();
        let block = match buffer.samples() {
            0 => 64,
            n => n as u32,
        };
        let defs = registry::patch();
        // A firmware without the echo filter refuses nothing.
        let refused_lsb = if profile.echo_filter() { shared.refused_lsb.load(Ordering::Relaxed) } else { -1 };
        let cc_fallback = &shared.tx_cc_fallback;
        let skipped = std::cell::Cell::new(0u32);
        let sent = self.sched.tick(
            block,
            self.sample_rate,
            &cfg,
            &SceneSource { ptrs: &self.ptrs, layer: &self.scene },
            |tx| {
                let cc = |cc: u8, v: u8| NoteEvent::MidiCC {
                    timing: 0,
                    channel,
                    cc,
                    value: v as f32 / 127.0,
                };
                let s = match tx {
                    Tx::Param(s) => s,
                    Tx::Link(l) => {
                        // A link value (≤ 101) has no legacy CC: refused or on
                        // the 4.1 profile it cannot go out at all, and the GUI
                        // says so until a Read shows the unit's table.
                        let bit = 1u64 << l.pot;
                        let undelivered = &shared.link_undelivered[l.lfo as usize];
                        if profile == Profile::Fw41Cc || l.value() as i32 == refused_lsb {
                            undelivered.fetch_or(bit, Ordering::Relaxed);
                            skipped.set(skipped.get() + 1);
                        } else {
                            undelivered.fetch_and(!bit, Ordering::Relaxed);
                            for (c, v) in nrpn::encode(l.nrpn(), l.value() as u16) {
                                context.send_event(cc(c, v));
                            }
                        }
                        return;
                    }
                };
                let def = &defs[s.slot];
                // Firmware 5.0 drops an NRPN whose data LSB equals the one the
                // panel sent last (measured 2026-09-09; BACKLOG「協定硬限制」).
                // Such a value can still travel as the legacy CC, at 7-bit
                // resolution (`raw >> 1`, the firmware reconstructs `<< 1`).
                let refused = refused_lsb >= 0 && (s.raw & 0x7F) as i32 == refused_lsb;
                let legacy_cc = profile.legacy_cc(def);
                let fallback = profile.nrpn() && refused && legacy_cc.is_some();
                if fallback {
                    cc_fallback.fetch_add(1, Ordering::Relaxed);
                }
                let ok = deliverable(profile == Profile::Fw41Cc, refused_lsb, legacy_cc, s.raw);
                let held = shared.delivered[s.slot].load(Ordering::Relaxed);
                shared.undelivered[s.slot].store(stuck(ok, held, s.raw), Ordering::Relaxed);
                if ok {
                    shared.delivered[s.slot].store(s.raw as i32, Ordering::Relaxed);
                }
                if profile == Profile::Fw41Cc || fallback {
                    if let Some(c) = legacy_cc {
                        // The firmware's NRPN receive machine may be sitting in
                        // state 3 (waiting for CC 38) after any refused
                        // transaction, and in that state it swallows every CC —
                        // on the unit (2026-09-10) the CC fallbacks of a whole
                        // Apply were lost that way. CC 99 first restarts the
                        // machine; in state 1 a plain CC, CC 38 included, falls
                        // through to the pot path (midi.cpp).
                        context.send_event(cc(nrpn::CC_NRPN_MSB, 0x7F));
                        context.send_event(cc(c, s.raw >> 1));
                    }
                } else if ok {
                    for (c, v) in nrpn::encode(def.nrpn, s.raw as u16) {
                        context.send_event(cc(c, v));
                    }
                } else {
                    // Refused and no CC to carry it: sending the NRPN anyway
                    // would only park the unit's receive machine in state 3
                    // and take the next CC fallbacks down with it.
                    skipped.set(skipped.get() + 1);
                }
                shared.last_sent[s.slot].store(s.raw as i32, Ordering::Relaxed);
            },
        );
        let sent = sent.saturating_sub(skipped.get());
        if sent > 0 {
            shared.tx_total.fetch_add(sent as u64, Ordering::Relaxed);
        }
        // Refused values without a CC to carry them: resend as SysEx `91`,
        // which bypasses the echo filter (decision 27). Fetch a dump for the
        // fresh arp, send, then check with a second dump.
        {
            let undelivered = |slot: usize| shared.undelivered[slot].load(Ordering::Relaxed);
            let listening = self.rx_counters.port_open.load(Ordering::Relaxed) != 0;
            let want = profile.echo_filter()
                && listening
                && (0..registry::PATCH_LEN).any(|slot| undelivered(slot) && shared.last_sent[slot].load(Ordering::Relaxed) >= 0);
            let gen = shared.hw_dump_gen.load(Ordering::Acquire);
            let sent = self.sx_sent;
            let still = || (0..registry::PATCH_LEN).filter(|&s| sent >> s & 1 == 1 && undelivered(s)).fold(0u128, |m, s| m | 1 << s);
            match self.resend.step(self.clock, self.sample_rate, want, gen, || still() != 0) {
                sysex_out::Action::None => {}
                sysex_out::Action::RequestDump => {
                    shared.quiet_read.store(true, Ordering::Release);
                    shared.read_requested.store(true, Ordering::Release);
                }
                sysex_out::Action::Send => {
                    let n = (shared.hw_arp_len.load(Ordering::Relaxed) as usize).min(shared.hw_arp.len());
                    let mut arp = [0u16; ym2612_core::dump::ARP_MAX_STEPS];
                    for (a, cell) in arp.iter_mut().zip(&shared.hw_arp).take(n) {
                        *a = cell.load(Ordering::Relaxed) as u16;
                    }
                    let mut mask = 0u128;
                    let entries = (0..registry::PATCH_LEN).filter_map(|slot| {
                        let raw = shared.last_sent[slot].load(Ordering::Relaxed);
                        (undelivered(slot) && raw >= 0).then(|| {
                            mask |= 1 << slot;
                            (defs[slot].nrpn, raw as u16)
                        })
                    });
                    let message = sysex_out::Sx::set_patch(&arp[..n], entries);
                    if shared.out_open.load(Ordering::Acquire) {
                        // Bitwig drops plugin SysEx (decision 27): the direct
                        // port carries it (decision 28).
                        let b = message.bytes();
                        for (cell, &v) in shared.sx_buf.iter().zip(b) {
                            cell.store(v, Ordering::Relaxed);
                        }
                        shared.sx_len.store(b.len() as u32, Ordering::Release);
                        context.execute_background(Task::SendSysEx);
                    } else {
                        context.send_event(NoteEvent::MidiSysEx { timing: 0, message });
                    }
                    self.sx_sent = mask;
                    shared.tx_sysex.fetch_add(1, Ordering::Relaxed);
                    context.execute_background(Task::SysEx(SxLog::Sent(mask)));
                }
                sysex_out::Action::Checked { ok } => {
                    if ok {
                        shared.tx_sysex_ok.fetch_add(1, Ordering::Relaxed);
                    }
                    context.execute_background(Task::SysEx(SxLog::Checked { ok, still: still() }));
                }
                sysex_out::Action::NoDump => context.execute_background(Task::SysEx(SxLog::NoDump)),
            }
            shared.sx_busy.store(self.resend.busy(), Ordering::Relaxed);
            shared.sx_failed.store(self.resend.failed, Ordering::Relaxed);
        }

        // P2 read: one `NRPN 10` dump request when the GUI asked for it. The
        // request value must be non-zero and must not be the data LSB the
        // unit's echo filter currently refuses.
        if shared.read_requested.swap(false, Ordering::AcqRel) {
            let v: u16 = if refused_lsb == 1 { 2 } else { 1 };
            for (c, val) in nrpn::encode(nrpn::megafm::NRPN_DUMP, v) {
                context.send_event(NoteEvent::MidiCC {
                    timing: 0,
                    channel,
                    cc: c,
                    value: val as f32 / 127.0,
                });
            }
            shared.tx_total.fetch_add(1, Ordering::Relaxed);
        }
        shared
            .queue_depth
            .store(self.sched.pending() as u32, Ordering::Relaxed);

        // 2. Host events pass through exactly once, untouched.
        while let Some(event) = context.next_event() {
            context.send_event(event);
        }

        // 3. Hotplug poll → background thread (the first one connects the
        // restored preference; SPEC §5.2.2 reconnect).
        if self.clock >= self.next_poll {
            self.next_poll = self.clock + (self.sample_rate * POLL_SECS) as u64;
            context.execute_background(Task::Poll);
        }
        // Follow gestures idle long enough: end them off the audio thread
        // (decision 26). Also covers the editor-closed case, where nothing
        // else runs periodically.
        if self.shared.gestures_due() && !self.shared.gesture_close_posted.swap(true, Ordering::AcqRel) {
            context.execute_background(Task::CloseGestures);
        }
        self.clock += block as u64;

        // MIDI In just opened (project load or reconnect): read the unit once
        // so the differ line says at once whether it matches the project.
        // Quiet: it never writes Base, and nothing but the request is sent.
        let open = self.rx_counters.port_open.load(Ordering::Relaxed) != 0;
        if open && !self.port_was_open {
            shared.quiet_read.store(true, Ordering::Release);
            shared.read_requested.store(true, Ordering::Release);
        }
        self.port_was_open = open;

        // 4. Drain the midir queue (P1: counters only, nothing is applied).
        let rxc = &self.rx_counters;
        while let Ok(m) = self.rx.pop() {
            rxc.drained.fetch_add(1, Ordering::Relaxed);
            if m.len == 3 && m.bytes[0] & 0xF0 == 0xB0 {
                // The unit's echo filter drops the next incoming CC that equals
                // the last CC it sent itself (midi.cpp handleControlChange).
                // Confirmed on the unit 2026-09-10: after the panel's
                // CC 38 = 109, NRPN data LSB 109 was refused while 110 and 0
                // went through. Only a data LSB (CC 38) can collide with an
                // NRPN of ours, so any other CC clears the mark. Needs the
                // diagnostic MIDI In port open; otherwise the start-up guess
                // in `Shared` stands.
                let refused = if m.bytes[1] == nrpn::CC_DATA_LSB {
                    (m.bytes[2] & 0x7F) as i32
                } else {
                    -1
                };
                let before = shared.refused_lsb.swap(refused, Ordering::Relaxed);
                // The panel finished an NRPN that moved the filter: whatever
                // it refused before may go through now. Resend only the
                // refused slots (their current value; newest wins), inside
                // the usual budget. Not a snapshot (SPEC §5.2.2): nothing
                // the unit already has is sent.
                if refused >= 0 && refused != before {
                    self.resend.reset_backoff();
                    for slot in 0..registry::PATCH_LEN {
                        if shared.undelivered[slot].load(Ordering::Relaxed) {
                            self.sched.resend(slot);
                        }
                    }
                }
                if let Some((n, v)) = self.decoder.feed(m.bytes[1], m.bytes[2]) {
                    rxc.last_nrpn
                        .store(((n as u32) << 16) | (v as u32 & 0xFFFF), Ordering::Relaxed);
                    // `delivered[]` / `hw_patch[]` are updated on the midir
                    // thread (`Shared::report`), where the same NRPN was decoded.
                }
            }
        }

        ProcessStatus::KeepAlive
    }
}

impl ClapPlugin for MegafmCtl {
    const CLAP_ID: &'static str = "io.github.ncn2o.megafm-ctl";
    const CLAP_DESCRIPTION: Option<&'static str> = Some(
        "MEGAfm control integration: patch parameters, modulation and NRPN scheduling for Bitwig",
    );
    const CLAP_MANUAL_URL: Option<&'static str> = Some(Self::URL);
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::NoteEffect, ClapFeature::Utility];
}

nih_export_clap!(MegafmCtl);

/// Can this raw value reach the unit right now? Firmware 5.0 refuses an
/// NRPN whose data LSB equals `refused_lsb`; the legacy CC carries it
/// instead when the parameter has one — except OP4 Level, whose CC *is* 38
/// and meets the same filter when `raw >> 1 == refused_lsb`. On the CC
/// profile only parameters with a CC exist.
fn deliverable(cc_profile: bool, refused_lsb: i32, legacy_cc: Option<u8>, raw: u8) -> bool {
    let cc_ok = |c: u8| !(c == nrpn::CC_DATA_LSB && refused_lsb >= 0 && (raw >> 1) as i32 == refused_lsb);
    match legacy_cc {
        _ if cc_profile => legacy_cc.is_some_and(cc_ok),
        _ if refused_lsb < 0 || (raw & 0x7F) as i32 != refused_lsb => true,
        Some(c) => cc_ok(c),
        None => false,
    }
}

/// Whether a send leaves the hardware behind: it could not be delivered
/// *and* the unit is not already known to hold that raw. Apply resends
/// every slot, so refused resends of values delivered earlier are noise.
fn stuck(deliverable: bool, held: i32, raw: u8) -> bool {
    !deliverable && held != raw as i32
}

#[cfg(test)]
mod tests {
    use super::*;
    use nih_plug::midi::MidiResult;

    #[test]
    fn a_refused_resend_of_a_held_value_is_not_stuck() {
        // 2026-09-10: refused LSB 2, six raw-2 parameters resent by Apply.
        assert!(!stuck(false, 2, 2)); // the unit already had 2
        assert!(stuck(false, 64, 240)); // glide 240 over 64: really behind
        assert!(stuck(false, -1, 2)); // never delivered, unknown on the unit
        assert!(!stuck(true, -1, 2)); // deliverable: never stuck
    }

    #[test]
    fn deliverable_follows_the_refused_lsb_and_the_cc_table() {
        let env = registry::def("op_env_mode_1").legacy_cc; // no legacy CC
        let decay = registry::def("op_decay_1").legacy_cc; // CC 21
        let lvl4 = registry::def("op_level_4").legacy_cc; // CC 38
        // Nothing refused: everything goes.
        assert!(deliverable(false, -1, env, 0));
        // Refused 0: values whose low 7 bits are 0 need a CC.
        assert!(!deliverable(false, 0, env, 0));
        assert!(!deliverable(false, 0, env, 128));
        assert!(deliverable(false, 0, env, 1));
        assert!(deliverable(false, 0, decay, 0));
        // OP4 Level's CC is 38: raw 0 → CC 38 = 0, refused as well; raw 128 → CC 38 = 64, fine.
        assert!(!deliverable(false, 0, lvl4, 0));
        assert!(deliverable(false, 0, lvl4, 128));
        // Refused 109 (the Mac measurement): 109 and 237 collide, 110 does not.
        assert!(!deliverable(false, 109, env, 109));
        assert!(!deliverable(false, 109, env, 237));
        assert!(deliverable(false, 109, env, 110));
        // CC profile: only parameters with a CC exist at all.
        assert!(!deliverable(true, -1, env, 5));
        assert!(deliverable(true, -1, decay, 5));
    }

    #[test]
    fn profiles_know_what_the_firmware_refuses_and_ignores() {
        let vol = registry::def("volume");
        let decay = registry::def("op_decay_1");
        assert_eq!(Profile::Fw50Nrpn.legacy_cc(vol), Some(7));
        assert_eq!(Profile::Fw41Cc.legacy_cc(vol), Some(7));
        assert_eq!(Profile::Fw52Nrpn.legacy_cc(vol), None, "5.2 ignores CC 7");
        assert_eq!(Profile::Fw53Echo.legacy_cc(vol), None);
        assert_eq!(Profile::Fw52Nrpn.legacy_cc(decay), Some(21));
        assert!(Profile::Fw50Nrpn.echo_filter() && Profile::Fw52Nrpn.echo_filter());
        assert!(!Profile::Fw53Echo.echo_filter() && !Profile::Fw41Cc.echo_filter());
        // 5.2: a refused volume has no CC left to carry it.
        assert!(!deliverable(false, 0, Profile::Fw52Nrpn.legacy_cc(vol), 0));
        assert!(deliverable(false, 0, Profile::Fw50Nrpn.legacy_cc(vol), 0));
    }

    /// The CC value crosses nih-plug as `f32` in `[0, 1]`; all 128 raw values
    /// must survive or NRPN data would be off by one on the wire.
    #[test]
    fn midi_cc_value_roundtrip_is_exact() {
        for v in 0u8..=127 {
            let ev: NoteEvent<()> = NoteEvent::MidiCC {
                timing: 0,
                channel: 6,
                cc: 6,
                value: v as f32 / 127.0,
            };
            match ev.as_midi() {
                Some(MidiResult::Basic(bytes)) => assert_eq!(bytes, [0xB6, 6, v], "value {v}"),
                other => panic!("unexpected {other:?} for {v}"),
            }
        }
    }

    #[test]
    fn plugin_constructs_and_binds_every_slot() {
        let p = MegafmCtl::default();
        assert_eq!(p.ptrs.len(), registry::PATCH_LEN);
        assert_eq!(p.sched.len(), registry::PATCH_LEN);
        // Seeded: the defaults are "already on the hardware".
        for (i, d) in registry::patch().iter().enumerate() {
            assert_eq!(p.sched.last_sent(i), Some(d.to_raw(d.default as i32)), "{}", d.id);
        }
        let src = PtrSource(&p.ptrs);
        assert_eq!(src.plain(registry::slot_of("op_mul_1").unwrap()), 1);
        assert_eq!(src.plain(registry::slot_of("note_priority").unwrap()), 2);
        assert_eq!(src.plain(registry::slot_of("lfo_looping_1").unwrap()), 1);
    }
}
