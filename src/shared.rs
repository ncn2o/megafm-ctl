//! Atomics shared between the audio thread, the GUI thread and the midir
//! callback (State Store, SPEC §6/§8). Everything here is lock-free.

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};

use nih_plug::prelude::{GuiContext, ParamPtr};

use crate::params::{LfoLinks, Scenes};
use crate::registry;
use crate::scene::{self, SCENES};

/// A slot seen under modulation within this many seconds is still treated
/// as modulated: an LFO crosses Base twice a cycle, so a single-instant
/// comparison would let a panel report through on the wrong frame
/// (measured 2026-09-10; decision 18).
pub const MODULATED_HOLD_SECS: f32 = 0.7;

/// Follow keeps one host gesture open per parameter while panel reports keep
/// coming, and ends them all after this long without one (decision 26): one
/// knob turn is one Bitwig undo entry, not one per step.
pub const GESTURE_IDLE_MS: u64 = 500;

pub struct Shared {
    /// Last raw value sent per scheduler slot, -1 = never.
    pub last_sent: Vec<AtomicI32>,
    /// Transactions sent since the instance was created.
    pub tx_total: AtomicU64,
    /// Slots waiting in the scheduler after the last block.
    pub queue_depth: AtomicU32,
    /// GUI → audio: stream the whole patch.
    pub apply_requested: AtomicBool,
    /// Audio → GUI: `process()` invocations (diagnostics).
    pub process_calls: AtomicU64,
    pub playing: AtomicBool,
    /// Sample rate seen at `initialize()`, as bits of an f32.
    pub sample_rate_bits: AtomicU32,
    /// Low 7 bits (the NRPN data LSB) the unit currently refuses, or -1.
    /// Firmware 5.0's echo filter drops an incoming CC equal to the last CC
    /// the unit sent, and a panel NRPN always ends in `CC 38 = value & 0x7F`
    /// (confirmed on the unit 2026-09-10). `process()` tracks it from the
    /// panel traffic on the diagnostic MIDI In; 0 is the start-up guess
    /// (the value most panel moves end on). A raw whose low 7 bits match
    /// goes out as a legacy CC when the parameter has one; the rest cannot
    /// be delivered until the panel moves again.
    pub refused_lsb: AtomicI32,
    /// How many of `tx_total` went out on the CC path because of that.
    pub tx_cc_fallback: AtomicU64,
    /// Per slot: the last value sent could not reach the unit (refused data
    /// LSB and no legacy CC to carry it). Set and cleared by `process()` at
    /// send time; the editor lists these so the user knows the hardware is
    /// behind until the panel moves and the value is sent again.
    pub undelivered: Vec<AtomicBool>,
    /// Last raw per slot known to be on the unit: what we last delivered, or
    /// what the panel last reported. -1 = unknown. Apply resends everything,
    /// and a refused resend of a value the unit already holds is not a
    /// value the hardware is behind on (2026-09-10: six raw-2 parameters
    /// were flagged after a second Apply while the dump showed all six at 2).
    pub delivered: Vec<AtomicI32>,
    /// P2 read path. Raw per slot from the last `5C` dump the unit sent
    /// (parsed on the midir thread), -1 = none yet.
    pub hw_patch: Vec<AtomicI32>,
    /// `now_ms()` of the last panel NRPN for the slot, 0 = none: the GUI
    /// draws the knob's unquantized position for a moment (stepped rows).
    pub panel_at_ms: Vec<AtomicU64>,
    /// Bumped for every complete dump parsed; the editor watches it.
    pub hw_dump_gen: AtomicU32,
    /// Entry count of that dump (221 on v5.0), for the status line.
    pub hw_dump_entries: AtomicU32,
    /// GUI → audio: send one `NRPN 10` dump request on the next block.
    pub read_requested: AtomicBool,
    /// The next dump is a check, not a Load: its values update what the
    /// plugin knows about the unit (`hw_patch`, `delivered`, the differ
    /// line) but never reach Base, even with follow on. Set for the
    /// automatic reads (port opened, after Apply); a click on Read clears it.
    pub quiet_read: AtomicBool,
    /// Bumped for every value the unit reports (panel NRPN or dump entry).
    pub hw_report_gen: AtomicU32,
    /// midir → GUI: `hw_patch[slot]` changed since the GUI last applied it
    /// (follow mode) — the GUI clears it.
    pub hw_dirty: Vec<AtomicBool>,
    /// midir → audio: the unit reported `slot`; in follow mode the scheduler
    /// holds it until the GUI has written Base (`hw_release`).
    pub hw_sync: Vec<AtomicBool>,
    /// GUI → audio: Base now equals `hw_patch[slot]`; the scheduler marks it
    /// sent so it does not echo back to the unit.
    pub hw_release: Vec<AtomicBool>,
    /// Values applied to Base by follow mode since the instance was created.
    pub follow_applied: AtomicU64,
    /// MIDI In ports `(id, name)` as last listed by the background poll;
    /// GUI reads it for the combo box. Never touched by `process()`.
    pub ports: Mutex<Vec<(String, String)>>,
    /// Host parameter per registry slot, bound once at construction. Shared
    /// so that follow mode can write parameters from the midir thread when
    /// the editor is closed (decision 14, (b)-lite).
    pub ptrs: OnceLock<Vec<ParamPtr>>,
    /// The wrapper's `GuiContext`, handed over at `initialize()` by the
    /// `ncn2o/nih-plug` fork; `None` on a wrapper without the extension.
    pub gui_ctx: Mutex<Option<Arc<dyn GuiContext>>>,
    /// Mirror of the `follow` parameter, written by `process()` each block.
    pub follow_on: AtomicBool,
    /// An editor window is open (it applies reports itself, with its frame
    /// pacing); otherwise the midir thread applies them immediately.
    pub editor_open: AtomicBool,
    /// Sample clock, advanced by `process()`.
    pub clock: AtomicU64,
    /// Sample clock at which `process()` last saw the slot modulated
    /// (Effective ≠ Base); 0 = never.
    pub modulated_at: Vec<AtomicU64>,
    /// The plugin's LFO link table (the `lfo-links` persist field), bound
    /// at construction like `ptrs`. GUI edits and dumps write it.
    pub links: OnceLock<Arc<RwLock<LfoLinks>>>,
    /// GUI → audio: link cells to switch on / off, one bit per pot per LFO.
    pub link_on: [AtomicU64; 3],
    pub link_off: [AtomicU64; 3],
    /// Link writes the unit refused (data LSB = `refused_lsb`, and a link
    /// has no CC to fall back on), or that the 4.1 profile cannot send.
    pub link_undelivered: [AtomicU64; 3],
    /// Arp sequence of the last dump (length, then 14-bit steps): a SysEx
    /// `91` resend must carry it, or it would rewrite the unit's arp
    /// (decision 27). Written before `hw_dump_gen` is bumped.
    pub hw_arp_len: AtomicU32,
    pub hw_arp: [AtomicU32; ym2612_core::dump::ARP_MAX_STEPS],
    /// Audio → GUI: a SysEx resend of refused values is under way / the
    /// last one did not reach the unit (decision 27).
    pub sx_busy: AtomicBool,
    pub sx_failed: AtomicBool,
    /// SysEx `91` messages sent, and how many of them were checked as landed.
    pub tx_sysex: AtomicU64,
    pub tx_sysex_ok: AtomicU64,
    /// Direct MIDI Out for SysEx (decision 28): status (`PortStatus` as
    /// i32), open flag for `process()`, port list for the GUI.
    pub out_status: AtomicI32,
    pub out_open: AtomicBool,
    pub out_ports: Mutex<Vec<(String, String)>>,
    /// Audio → background: the `91` message to send on the direct port.
    /// One at a time: the resend waits for its check dump before the next.
    pub sx_buf: [AtomicU8; crate::sysex_out::SX_MAX],
    pub sx_len: AtomicU32,
    /// Link table of the last dump, and whether one arrived.
    pub hw_links: [AtomicU64; 3],
    pub hw_links_known: AtomicBool,
    /// Stored scenes for the audio thread, `(n - 1) * PATCH_LEN + slot`,
    /// plain value or `scene::NONE`. Mirrors the `scenes` persist field: the
    /// GUI writes both, `initialize()` copies the field in after a load.
    pub scene_vals: Vec<AtomicI32>,
    /// Bit `n - 1` set = scene `n` holds something.
    pub scene_stored: AtomicU32,
    /// Audio → GUI: per slot, the plain value a scene holds it at, or
    /// `scene::NONE` (written every block).
    pub scene_held: Vec<AtomicI32>,
    /// GUI → audio: apply the current scene again (its button was clicked
    /// while selected).
    pub scene_reapply: AtomicBool,
    /// GUI → audio: drop every scene override (Take from MEGAfm).
    pub scene_drop_all: AtomicBool,
    /// Follow gestures (decision 26): which slots have a begun, not yet
    /// ended host gesture.
    gesture_open: Vec<AtomicBool>,
    /// Any slot in `gesture_open`; read by `process()` without the lock.
    gesture_any: AtomicBool,
    /// `now_ms()` of the last value written inside an open gesture.
    gesture_last_ms: AtomicU64,
    /// Serialises begin/set/end between the midir, GUI and background
    /// threads. Never taken on the audio thread.
    gesture_lock: Mutex<()>,
    /// `process()` posted a close task that has not run yet.
    pub gesture_close_posted: AtomicBool,
    epoch: std::time::Instant,
    /// Scene switch log (2026-11-10, after a switch left the unit silent
    /// with nothing to show which value did it): the scheduler's target per
    /// slot just before and just after the switch, written by `process()`,
    /// formatted by `Task::LogScene` on the background thread.
    pub scene_log_before: Vec<AtomicI32>,
    pub scene_log_after: Vec<AtomicI32>,
    pub scene_log_scene: AtomicI32,
    /// A log task is pending: `process()` must not overwrite the arrays.
    pub scene_log_posted: AtomicBool,
    /// Switches not logged because the previous one was still pending.
    pub scene_log_skipped: AtomicU32,
    /// Scene whose link table the background thread last applied (the
    /// `from` of `scene::links_for_switch`).
    pub links_scene: AtomicI32,
}

impl Shared {
    pub fn new() -> Self {
        Self {
            last_sent: (0..registry::PATCH_LEN).map(|_| AtomicI32::new(-1)).collect(),
            tx_total: AtomicU64::new(0),
            queue_depth: AtomicU32::new(0),
            apply_requested: AtomicBool::new(false),
            process_calls: AtomicU64::new(0),
            playing: AtomicBool::new(false),
            sample_rate_bits: AtomicU32::new(48_000f32.to_bits()),
            refused_lsb: AtomicI32::new(0),
            tx_cc_fallback: AtomicU64::new(0),
            undelivered: (0..registry::PATCH_LEN).map(|_| AtomicBool::new(false)).collect(),
            delivered: (0..registry::PATCH_LEN).map(|_| AtomicI32::new(-1)).collect(),
            hw_patch: (0..registry::PATCH_LEN).map(|_| AtomicI32::new(-1)).collect(),
            panel_at_ms: (0..registry::PATCH_LEN).map(|_| AtomicU64::new(0)).collect(),
            hw_dump_gen: AtomicU32::new(0),
            hw_dump_entries: AtomicU32::new(0),
            read_requested: AtomicBool::new(false),
            quiet_read: AtomicBool::new(false),
            hw_report_gen: AtomicU32::new(0),
            hw_dirty: (0..registry::PATCH_LEN).map(|_| AtomicBool::new(false)).collect(),
            hw_sync: (0..registry::PATCH_LEN).map(|_| AtomicBool::new(false)).collect(),
            hw_release: (0..registry::PATCH_LEN).map(|_| AtomicBool::new(false)).collect(),
            follow_applied: AtomicU64::new(0),
            ports: Mutex::new(Vec::new()),
            ptrs: OnceLock::new(),
            gui_ctx: Mutex::new(None),
            follow_on: AtomicBool::new(false),
            editor_open: AtomicBool::new(false),
            clock: AtomicU64::new(0),
            modulated_at: (0..registry::PATCH_LEN).map(|_| AtomicU64::new(0)).collect(),
            links: OnceLock::new(),
            link_on: Default::default(),
            link_off: Default::default(),
            link_undelivered: Default::default(),
            hw_arp_len: AtomicU32::new(0),
            hw_arp: Default::default(),
            sx_busy: AtomicBool::new(false),
            sx_failed: AtomicBool::new(false),
            tx_sysex: AtomicU64::new(0),
            tx_sysex_ok: AtomicU64::new(0),
            out_status: AtomicI32::new(0),
            out_open: AtomicBool::new(false),
            out_ports: Mutex::new(Vec::new()),
            sx_buf: [const { AtomicU8::new(0) }; crate::sysex_out::SX_MAX],
            sx_len: AtomicU32::new(0),
            hw_links: Default::default(),
            hw_links_known: AtomicBool::new(false),
            scene_vals: (0..SCENES * registry::PATCH_LEN).map(|_| AtomicI32::new(scene::NONE)).collect(),
            scene_stored: AtomicU32::new(0),
            scene_held: (0..registry::PATCH_LEN).map(|_| AtomicI32::new(scene::NONE)).collect(),
            scene_reapply: AtomicBool::new(false),
            scene_drop_all: AtomicBool::new(false),
            gesture_open: (0..registry::PATCH_LEN).map(|_| AtomicBool::new(false)).collect(),
            gesture_any: AtomicBool::new(false),
            gesture_last_ms: AtomicU64::new(0),
            gesture_lock: Mutex::new(()),
            gesture_close_posted: AtomicBool::new(false),
            epoch: std::time::Instant::now(),
            scene_log_before: (0..registry::PATCH_LEN).map(|_| AtomicI32::new(0)).collect(),
            scene_log_after: (0..registry::PATCH_LEN).map(|_| AtomicI32::new(0)).collect(),
            scene_log_scene: AtomicI32::new(0),
            scene_log_posted: AtomicBool::new(false),
            scene_log_skipped: AtomicU32::new(0),
            links_scene: AtomicI32::new(0),
        }
    }

    pub fn sample_rate(&self) -> f32 {
        f32::from_bits(self.sample_rate_bits.load(Ordering::Relaxed))
    }

    /// Is `slot` under host modulation right now, or was it within
    /// `MODULATED_HOLD_SECS`?
    pub fn is_modulated(&self, slot: usize) -> bool {
        let at = self.modulated_at[slot].load(Ordering::Relaxed);
        if at == 0 {
            return false;
        }
        let now = self.clock.load(Ordering::Relaxed);
        let hold = (self.sample_rate() * MODULATED_HOLD_SECS) as u64;
        now.saturating_sub(at) < hold
    }

    /// Follow mode, one slot: write the value the unit reported into Base
    /// through the host's edit gesture (so the host can record it), unless
    /// the slot is modulated; then release it so the scheduler does not
    /// echo it back. The gesture is begun here and left open;
    /// [`Shared::close_gestures`] ends it once the panel has been quiet for
    /// [`GESTURE_IDLE_MS`] (decision 26). Returns whether a parameter was actually changed.
    /// Callable from the GUI thread (editor open) or the midir thread
    /// (editor closed, context from the fork).
    pub fn apply_report(&self, slot: usize, ctx: &dyn GuiContext) -> bool {
        let Some(plain) = self.hw_plain(slot) else { return false };
        let Some(ptrs) = self.ptrs.get() else { return false };
        if self.is_modulated(slot) {
            return false; // keep Base stable under modulation
        }
        let ptr = ptrs[slot];
        // SAFETY: the pointers target the plugin's `params`, which outlive `Shared`'s users.
        let base = unsafe { ptr.unmodulated_plain_value() }.round() as i32;
        let changed = base != plain;
        if changed {
            let _g = self.gesture_lock.lock();
            unsafe {
                let normalized = ptr.preview_normalized(plain as f32);
                if !self.gesture_open[slot].swap(true, Ordering::AcqRel) {
                    ctx.raw_begin_set_parameter(ptr);
                }
                ctx.raw_set_parameter_normalized(ptr, normalized);
            }
            self.gesture_last_ms.store(self.now_ms(), Ordering::Release);
            self.gesture_any.store(true, Ordering::Release);
            self.follow_applied.fetch_add(1, Ordering::Relaxed);
        }
        // Base now equals the unit, so the unit is not behind on this slot:
        // a refusal recorded before the knob moved is moot.
        self.undelivered[slot].store(false, Ordering::Relaxed);
        self.hw_release[slot].store(true, Ordering::Release);
        changed
    }

    /// A panel knob moved `slot` (not a dump entry).
    pub fn note_panel(&self, slot: usize) {
        self.panel_at_ms[slot].store(self.now_ms().max(1), Ordering::Relaxed);
    }

    /// Milliseconds since the panel last moved `slot`, if it ever did.
    pub fn panel_age_ms(&self, slot: usize) -> Option<u64> {
        match self.panel_at_ms[slot].load(Ordering::Relaxed) {
            0 => None,
            t => Some(self.now_ms().saturating_sub(t)),
        }
    }

    fn now_ms(&self) -> u64 {
        self.epoch.elapsed().as_millis() as u64
    }

    /// Lock-free: are Follow gestures open and idle for [`GESTURE_IDLE_MS`]?
    /// Safe on the audio thread (`Instant::now` is a vDSO clock read).
    pub fn gestures_due(&self) -> bool {
        self.gesture_any.load(Ordering::Acquire)
            && self.now_ms().saturating_sub(self.gesture_last_ms.load(Ordering::Acquire)) >= GESTURE_IDLE_MS
    }

    /// End every open Follow gesture: when idle (`force` false) or now
    /// (`force`: Follow turned off, deactivate). Returns how many ended.
    /// Not on the audio thread.
    pub fn close_gestures(&self, ctx: &dyn GuiContext, force: bool) -> usize {
        let Ok(_g) = self.gesture_lock.lock() else { return 0 };
        if !force && !self.gestures_due() {
            return 0;
        }
        let Some(ptrs) = self.ptrs.get() else { return 0 };
        let mut n = 0;
        for (slot, open) in self.gesture_open.iter().enumerate() {
            if open.swap(false, Ordering::AcqRel) {
                // SAFETY: as in `apply_report`.
                unsafe { ctx.raw_end_set_parameter(ptrs[slot]) };
                n += 1;
            }
        }
        self.gesture_any.store(false, Ordering::Release);
        n
    }

    /// [`Shared::close_gestures`] through the wrapper context (editor closed).
    pub fn close_gestures_bg(&self, force: bool) -> usize {
        let ctx = self.gui_ctx.lock().ok().and_then(|g| g.clone());
        ctx.map_or(0, |ctx| self.close_gestures(ctx.as_ref(), force))
    }

    /// One log line for the pending scene switch: every slot whose target
    /// changed, as `id before→after`. Background thread.
    pub fn scene_log_line(&self) -> String {
        let n = self.scene_log_scene.load(Ordering::Acquire);
        let changes: Vec<String> = registry::patch()
            .iter()
            .enumerate()
            .filter_map(|(slot, def)| {
                let a = self.scene_log_before[slot].load(Ordering::Relaxed);
                let b = self.scene_log_after[slot].load(Ordering::Relaxed);
                (a != b).then(|| format!("{} {a}\u{2192}{b}", def.id))
            })
            .collect();
        let skipped = self.scene_log_skipped.swap(0, Ordering::Relaxed);
        let name = if n <= 0 { "Off".to_string() } else { n.to_string() };
        let mut line = format!("scene {name}: {} values change", changes.len());
        if !changes.is_empty() {
            line.push_str(": ");
            line.push_str(&changes.join(", "));
        }
        if skipped > 0 {
            line.push_str(&format!(" ({skipped} earlier switches too fast to log)"));
        }
        line
    }

    /// The unit reported `raw` for `slot` (panel NRPN or dump entry).
    /// Called on the midir thread. With follow on and no editor open, the
    /// report is applied here, through the wrapper context (decision 14).
    pub fn report(&self, slot: usize, raw: u8) {
        self.note_report(slot, raw);
        self.hw_dirty[slot].store(true, Ordering::Release);
        self.hw_sync[slot].store(true, Ordering::Release);
        self.hw_report_gen.fetch_add(1, Ordering::Release);
        if self.follow_on.load(Ordering::Relaxed) && !self.editor_open.load(Ordering::Relaxed) {
            let ctx = self.gui_ctx.lock().ok().and_then(|g| g.clone());
            if let Some(ctx) = ctx {
                if self.hw_dirty[slot].swap(false, Ordering::AcqRel) {
                    self.apply_report(slot, ctx.as_ref());
                }
            }
        }
    }

    /// A dump entry from a quiet read: record what the unit holds, leave
    /// Base alone (no follow, no hold).
    pub fn report_quiet(&self, slot: usize, raw: u8) {
        self.note_report(slot, raw);
        self.hw_report_gen.fetch_add(1, Ordering::Release);
    }

    fn note_report(&self, slot: usize, raw: u8) {
        self.hw_patch[slot].store(raw as i32, Ordering::Relaxed);
        self.delivered[slot].store(raw as i32, Ordering::Relaxed);
        // The unit reporting the very value we last sent settles an old
        // "not delivered" mark: the line otherwise keeps naming a slot the
        // dump already shows in place (seen 2026-09-10 after Apply's
        // auto-Read).
        if self.last_sent[slot].load(Ordering::Relaxed) == raw as i32 {
            self.undelivered[slot].store(false, Ordering::Relaxed);
        }
    }

    /// The plugin's link table (empty if none was bound, as in editor tests).
    pub fn link_table(&self) -> LfoLinks {
        self.links
            .get()
            .and_then(|l| l.read().ok().map(|t| t.clone()))
            .unwrap_or_default()
    }

    /// GUI: link or unlink `lfo` (0..3) to firmware `pot`. Updates the
    /// table and queues the NRPN for `process()`.
    pub fn set_link(&self, lfo: usize, pot: u8, on: bool) {
        if let Some(Ok(mut t)) = self.links.get().map(|l| l.write()) {
            t.set(lfo, pot, on);
        }
        let bit = 1u64 << pot;
        let (add, drop) = if on { (&self.link_on, &self.link_off) } else { (&self.link_off, &self.link_on) };
        drop[lfo].fetch_and(!bit, Ordering::AcqRel);
        add[lfo].fetch_or(bit, Ordering::AcqRel);
    }

    /// Background thread, on a scene switch to `to`: set the link table the
    /// scene asks for (`scene::links_for_switch`), queueing only the cells
    /// that change. Returns how many changed.
    pub fn apply_scene_links(&self, scenes: &RwLock<Scenes>, to: i32) -> usize {
        let from = self.links_scene.swap(to, Ordering::AcqRel);
        let current = self.link_table().mask;
        let target = {
            let Ok(mut sc) = scenes.write() else { return 0 };
            let stored = if to > 0 { sc.links_of(to as usize) } else { None };
            let (target, base) = scene::links_for_switch(from, to, current, stored, sc.base_links);
            sc.base_links = base;
            target
        };
        let Some(target) = target else { return 0 };
        let mut n = 0;
        for lfo in 0..3 {
            let diff = current[lfo] ^ target[lfo];
            for pot in 0..crate::sched::LINK_POTS as u8 {
                if diff >> pot & 1 == 1 {
                    self.set_link(lfo, pot, target[lfo] >> pot & 1 == 1);
                    n += 1;
                }
            }
        }
        n
    }

    /// midir thread: a dump carried the unit's link table. It becomes the
    /// plugin's table, which therefore matches the unit and owes it nothing.
    pub fn report_links(&self, mask: [u64; 3]) {
        for (lfo, m) in mask.iter().enumerate() {
            self.hw_links[lfo].store(*m, Ordering::Relaxed);
            self.link_undelivered[lfo].store(0, Ordering::Relaxed);
        }
        self.hw_links_known.store(true, Ordering::Release);
        if let Some(Ok(mut t)) = self.links.get().map(|l| l.write()) {
            t.mask = mask;
        }
    }

    /// midir thread: the panel's LFO-link button reported one cell
    /// (`NRPN 1000 + lfo = 2 * pot + on`, firmware `buttons.cpp`). The unit
    /// is the authority on its own links, as with a dump: the table takes the
    /// cell, nothing is sent back, and a queued request for it is dropped.
    pub fn report_link(&self, lfo: usize, pot: u8, on: bool) {
        if lfo >= 3 || pot >= 64 {
            return;
        }
        let bit = 1u64 << pot;
        if on {
            self.hw_links[lfo].fetch_or(bit, Ordering::Relaxed);
        } else {
            self.hw_links[lfo].fetch_and(!bit, Ordering::Relaxed);
        }
        self.link_on[lfo].fetch_and(!bit, Ordering::AcqRel);
        self.link_off[lfo].fetch_and(!bit, Ordering::AcqRel);
        self.link_undelivered[lfo].fetch_and(!bit, Ordering::Relaxed);
        if let Some(Ok(mut t)) = self.links.get().map(|l| l.write()) {
            t.set(lfo, pot, on);
        }
    }

    /// Plain value the hardware reported for `slot` (panel move or dump).
    pub fn hw_plain(&self, slot: usize) -> Option<i32> {
        let raw = self.hw_patch[slot].load(Ordering::Relaxed);
        (raw >= 0).then(|| registry::patch()[slot].from_raw(raw as u8))
    }

    /// Stored plain value of `slot` in scene `n` (1-based). Lock-free.
    pub fn scene_value(&self, n: usize, slot: usize) -> Option<i32> {
        if n == 0 || n > SCENES {
            return None;
        }
        let v = self.scene_vals[(n - 1) * registry::PATCH_LEN + slot].load(Ordering::Relaxed);
        (v != scene::NONE).then_some(v)
    }

    pub fn scene_is_stored(&self, n: usize) -> bool {
        (1..=SCENES).contains(&n) && self.scene_stored.load(Ordering::Relaxed) >> (n - 1) & 1 == 1
    }

    /// Copy the persisted scenes into the atomics (`initialize()`, GUI).
    /// Values are clamped to each parameter's range.
    pub fn load_scenes(&self, scenes: &Scenes) {
        let mut mask = 0u32;
        for n in 1..=SCENES {
            let stored = scenes.get(n);
            if stored.is_some() {
                mask |= 1 << (n - 1);
            }
            for (slot, def) in registry::patch().iter().enumerate() {
                let v = stored
                    .and_then(|m| m.get(def.id))
                    .map(|&v| v.clamp(0, def.max_plain()))
                    .unwrap_or(scene::NONE);
                self.scene_vals[(n - 1) * registry::PATCH_LEN + slot].store(v, Ordering::Relaxed);
            }
        }
        self.scene_stored.store(mask, Ordering::Release);
    }

    pub fn last_sent_plain(&self, slot: usize) -> Option<i32> {
        let raw = self.last_sent[slot].load(Ordering::Relaxed);
        (raw >= 0).then(|| registry::patch()[slot].from_raw(raw as u8))
    }
}

impl Default for Shared {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::params::LfoLinks;

    fn bound() -> Shared {
        let s = Shared::new();
        let _ = s.links.set(Arc::new(RwLock::new(LfoLinks::default())));
        s
    }

    #[test]
    fn set_link_updates_the_table_and_queues_the_last_request() {
        let s = bound();
        s.set_link(1, 10, true);
        assert!(s.link_table().get(1, 10));
        assert_eq!(s.link_table().lfos_for("op_mul_3"), 0b010);
        assert_eq!(s.link_on[1].load(Ordering::Relaxed), 1 << 10);
        // Switched off before process() drained it: only the off request remains.
        s.set_link(1, 10, false);
        assert!(!s.link_table().get(1, 10));
        assert_eq!(s.link_on[1].load(Ordering::Relaxed), 0);
        assert_eq!(s.link_off[1].load(Ordering::Relaxed), 1 << 10);
    }

    #[test]
    fn a_panel_link_report_sets_the_cell_and_sends_nothing() {
        let s = bound();
        s.set_link(2, 20, false); // a request still queued for the same cell
        s.report_link(2, 20, true);
        assert!(s.link_table().get(2, 20));
        assert_eq!(s.link_on[2].load(Ordering::Relaxed), 0);
        assert_eq!(s.link_off[2].load(Ordering::Relaxed), 0);
        s.report_link(2, 20, false);
        assert!(!s.link_table().get(2, 20));
        s.report_link(3, 20, true); // out of range: ignored
        s.report_link(0, 64, true);
        assert_eq!(s.link_table().mask, [0, 0, 0]);
    }

    #[test]
    fn a_quiet_report_records_the_unit_but_never_reaches_base() {
        let s = bound();
        s.follow_on.store(true, Ordering::Relaxed);
        s.last_sent[3].store(40, Ordering::Relaxed);
        s.undelivered[3].store(true, Ordering::Relaxed);
        s.report_quiet(3, 40);
        assert_eq!(s.hw_patch[3].load(Ordering::Relaxed), 40);
        assert_eq!(s.delivered[3].load(Ordering::Relaxed), 40);
        assert!(!s.undelivered[3].load(Ordering::Relaxed), "the unit holds what we sent");
        assert!(!s.hw_dirty[3].load(Ordering::Relaxed), "follow must not apply it");
        assert!(!s.hw_sync[3].load(Ordering::Relaxed), "no hold either");
        s.report(4, 7);
        assert!(s.hw_dirty[4].load(Ordering::Relaxed) && s.hw_sync[4].load(Ordering::Relaxed));
    }

    #[test]
    fn a_dump_replaces_the_table_and_settles_undelivered_links() {
        let s = bound();
        s.set_link(0, 2, true);
        s.link_undelivered[0].store(1 << 2, Ordering::Relaxed);
        s.report_links([0, 1 << 50, 0]);
        let t = s.link_table();
        assert!(!t.get(0, 2), "the unit's table wins");
        assert_eq!(t.lfos_for("fat"), 0b010);
        assert_eq!(s.link_undelivered[0].load(Ordering::Relaxed), 0);
        assert!(s.hw_links_known.load(Ordering::Relaxed));
    }

    /// Counts the gesture calls (decision 26).
    #[derive(Default)]
    struct CountGui {
        begin: AtomicU32,
        set: AtomicU32,
        end: AtomicU32,
    }

    impl GuiContext for CountGui {
        fn plugin_api(&self) -> nih_plug::prelude::PluginApi {
            nih_plug::prelude::PluginApi::Clap
        }
        fn request_resize(&self) -> bool {
            true
        }
        unsafe fn raw_begin_set_parameter(&self, _: ParamPtr) {
            self.begin.fetch_add(1, Ordering::Relaxed);
        }
        unsafe fn raw_set_parameter_normalized(&self, _: ParamPtr, _: f32) {
            self.set.fetch_add(1, Ordering::Relaxed);
        }
        unsafe fn raw_end_set_parameter(&self, _: ParamPtr) {
            self.end.fetch_add(1, Ordering::Relaxed);
        }
        fn get_state(&self) -> nih_plug::prelude::PluginState {
            unimplemented!()
        }
        fn set_state(&self, _: nih_plug::prelude::PluginState) {
            unimplemented!()
        }
    }

    #[test]
    fn one_knob_turn_is_one_gesture() {
        use nih_plug::prelude::Params;
        let params = Arc::new(crate::params::MegafmParams::default());
        let map: std::collections::HashMap<String, ParamPtr> =
            params.param_map().into_iter().map(|(id, ptr, _)| (id, ptr)).collect();
        let s = bound();
        let _ = s.ptrs.set(registry::patch().iter().map(|d| map[d.id]).collect());
        let ctx = CountGui::default();
        let slot = registry::slot_of("op_level_1").unwrap();
        // Three panel steps; the mock never moves the parameter, so each differs.
        for raw in [10u8, 20, 30] {
            s.hw_patch[slot].store(raw as i32, Ordering::Relaxed);
            assert!(s.apply_report(slot, &ctx));
        }
        let n = |c: &AtomicU32| c.load(Ordering::Relaxed);
        assert_eq!((n(&ctx.begin), n(&ctx.set), n(&ctx.end)), (1, 3, 0));
        assert!(!s.gestures_due(), "still moving");
        assert_eq!(s.close_gestures(&ctx, false), 0);
        // Quiet for the idle time: the gesture ends, once.
        std::thread::sleep(std::time::Duration::from_millis(GESTURE_IDLE_MS + 20));
        assert!(s.gestures_due());
        assert_eq!(s.close_gestures(&ctx, false), 1);
        assert_eq!(s.close_gestures(&ctx, true), 0);
        assert_eq!(n(&ctx.end), 1);
        // The next turn opens a new gesture.
        s.hw_patch[slot].store(40, Ordering::Relaxed);
        s.apply_report(slot, &ctx);
        assert_eq!(n(&ctx.begin), 2);
    }

    #[test]
    fn the_scene_log_names_only_what_changes() {
        let s = bound();
        let vol = registry::slot_of("volume").unwrap();
        let oct = registry::slot_of("octave_offset").unwrap();
        for slot in 0..registry::PATCH_LEN {
            s.scene_log_before[slot].store(5, Ordering::Relaxed);
            s.scene_log_after[slot].store(5, Ordering::Relaxed);
        }
        s.scene_log_after[vol].store(0, Ordering::Relaxed);
        s.scene_log_after[oct].store(3, Ordering::Relaxed);
        s.scene_log_scene.store(2, Ordering::Relaxed);
        s.scene_log_skipped.store(1, Ordering::Relaxed);
        let line = s.scene_log_line();
        assert!(line.starts_with("scene 2: 2 values change: "), "{line}");
        assert!(line.contains("volume 5\u{2192}0") && line.contains("octave_offset 5\u{2192}3"), "{line}");
        assert!(line.ends_with("(1 earlier switches too fast to log)"), "{line}");
        s.scene_log_scene.store(0, Ordering::Relaxed);
        assert!(s.scene_log_line().starts_with("scene Off: 2 values"));
    }
}
