//! MIDI Scheduler (SPEC §6, §9; ARCHITECTURE decisions 5–6).
//!
//! Pure: it knows the registry and a `ValueSource`, nothing about nih-plug,
//! so the budget and coalescing rules are unit-tested offline. `tick()` runs
//! on the audio thread: no allocation after `new()`, no locks, no logging.
//!
//! Per block:
//! 1. every slot's Effective plain value → wire raw (`registry::ParamDef::to_raw`);
//!    if it differs from the last value sent, it becomes the slot's pending
//!    value (overwriting an older pending one — newest wins); if it equals
//!    what was sent, any pending value is dropped;
//! 2. tokens accrue at `rate_per_s × block / sample_rate`, capped at `burst`;
//! 3. round-robin from the last cursor over slots that are pending and whose
//!    per-parameter minimum interval has elapsed, one token each.
//!
//! `request_apply_all()` marks every slot pending regardless of what was
//! sent, so a whole patch streams out inside the same budget (SPEC §8.2,
//! "完整快照傳輸不得卡音").
//!
//! Hardware LFO links (`NRPN 1000+lfo = pot * 2 + linked`) are not plugin
//! parameters (decision 7) but they are NRPN all the same, so they queue
//! here too: `request_link()` marks one `(lfo, pot)` pending (newest wins)
//! and the round-robin walks the 74 patch slots and the 3 × 51 link cells
//! as one ring, spending from the same bucket. Links have no per-parameter
//! interval and are untouched by apply-all and holds.

use crate::registry::{self, ParamDef};

/// Where the scheduler reads Effective values from (audio thread).
pub trait ValueSource {
    /// Plain value of scheduler slot `slot` (step index / raw / choice).
    fn plain(&self, slot: usize) -> i32;
}

impl ValueSource for [i32] {
    fn plain(&self, slot: usize) -> i32 {
        self[slot]
    }
}

impl<const N: usize> ValueSource for [i32; N] {
    fn plain(&self, slot: usize) -> i32 {
        self[slot]
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Config {
    /// Global budget, transactions per second (P0: DIN ≈ 260 max).
    pub rate_per_s: f32,
    /// Minimum time between two sends of the same parameter.
    pub min_interval_ms: f32,
    /// Token cap: how many transactions one block may carry at most.
    pub burst: u32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            rate_per_s: 120.0,
            min_interval_ms: 20.0,
            burst: 4,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Slot {
    last_sent: Option<u8>,
    pending: Option<u8>,
    /// Sample clock value from which this slot may send again.
    next_ok: u64,
    /// While `now < hold_until` nothing is sent for this slot: the panel
    /// just reported a value and the GUI has not yet written it into Base
    /// (SPEC §8.1 follow mode). Without the hold the old Base would be sent
    /// back and fight the knob.
    hold_until: u64,
    /// A release the GUI asked for, waiting for Base to actually show this
    /// raw. The host applies a GUI parameter write asynchronously, so for a
    /// few blocks after `release()` Effective is still the old Base; releasing
    /// at once sent that old value back — one echo per followed report, and
    /// a dump of 74 entries undid whatever the unit had just been set to
    /// (measured 2026-10-17: 252 dumps, 252 sends).
    release_target: Option<u8>,
}

pub struct Scheduler {
    defs: &'static [ParamDef],
    slots: Vec<Slot>,
    cursor: usize,
    /// Token bucket, f64 so `rate × block / sr` sums exactly over time.
    tokens: f64,
    /// Sample clock, advanced by `tick()`.
    now: u64,
    apply_all: bool,
    /// Pending link writes, `lfo * LINK_POTS + pot`.
    links: [Option<bool>; LINK_CELLS],
}

/// One send decided by the scheduler.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Send {
    pub slot: usize,
    pub raw: u8,
}

/// Pots per LFO in the firmware's `linked[3][51]`.
pub const LINK_POTS: usize = 51;
const LINK_CELLS: usize = 3 * LINK_POTS;

/// A hardware LFO link write: `NRPN 1000+lfo = pot * 2 + on`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinkSend {
    pub lfo: u8,
    pub pot: u8,
    pub on: bool,
}

impl LinkSend {
    pub fn nrpn(&self) -> u16 {
        crate::dump::NRPN_LFO_LINK + self.lfo as u16
    }
    /// Data value on the wire, at most 101 — no legacy CC can carry it.
    pub fn value(&self) -> u8 {
        self.pot * 2 + self.on as u8
    }
}

/// What `tick()` emits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tx {
    Param(Send),
    Link(LinkSend),
}

impl Scheduler {
    /// Allocates the slot table (call from `initialize()`, never from the
    /// audio thread).
    pub fn new() -> Self {
        let defs = registry::patch();
        Self {
            defs,
            slots: vec![Slot::default(); defs.len()],
            cursor: 0,
            tokens: 0.0,
            now: 0,
            apply_all: false,
            links: [None; LINK_CELLS],
        }
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    /// Treat the current values as already on the hardware so nothing is
    /// sent until something changes (SPEC §10: no auto-apply on load).
    pub fn seed(&mut self, src: &(impl ValueSource + ?Sized)) {
        for (i, s) in self.slots.iter_mut().enumerate() {
            s.last_sent = Some(self.defs[i].to_raw(src.plain(i)));
            s.pending = None;
        }
    }

    /// Send the whole patch on the next ticks ("Apply to hardware").
    pub fn request_apply_all(&mut self) {
        self.apply_all = true;
    }

    /// The hardware reported a value for `slot`: send nothing for it during
    /// the next `samples`, giving the GUI time to write it into Base.
    pub fn hold(&mut self, slot: usize, samples: u64) {
        let s = &mut self.slots[slot];
        s.pending = None;
        s.hold_until = self.now + samples;
    }

    /// Base now equals what the hardware holds (`raw`): treat it as sent so
    /// it does not echo back, and lift the hold.
    pub fn release(&mut self, slot: usize, raw: u8) {
        let s = &mut self.slots[slot];
        s.pending = None;
        s.release_target = Some(raw);
    }

    /// Forget what was sent for `slot`, so the next tick sends its current
    /// value again (a refused value, after the unit's echo filter moved).
    pub fn resend(&mut self, slot: usize) {
        self.slots[slot].last_sent = None;
    }

    #[cfg(test)]
    fn is_held(&self, slot: usize) -> bool {
        self.now < self.slots[slot].hold_until
    }

    /// Queue a hardware LFO link write; a newer request for the same cell
    /// replaces an unsent one. Out-of-range cells are ignored.
    pub fn request_link(&mut self, lfo: u8, pot: u8, on: bool) {
        if (lfo as usize) < 3 && (pot as usize) < LINK_POTS {
            self.links[lfo as usize * LINK_POTS + pot as usize] = Some(on);
        }
    }

    /// Number of slots and link writes waiting to be sent.
    pub fn pending(&self) -> usize {
        self.slots.iter().filter(|s| s.pending.is_some()).count()
            + self.links.iter().filter(|l| l.is_some()).count()
    }

    pub fn last_sent(&self, slot: usize) -> Option<u8> {
        self.slots[slot].last_sent
    }

    /// One audio block. Calls `emit` for every transaction decided this
    /// block, in order; returns how many.
    pub fn tick(
        &mut self,
        block_len: u32,
        sample_rate: f32,
        cfg: &Config,
        src: &(impl ValueSource + ?Sized),
        mut emit: impl FnMut(Tx),
    ) -> u32 {
        // 1. Effective → raw, coalesce.
        let apply_all = std::mem::take(&mut self.apply_all);
        for (i, s) in self.slots.iter_mut().enumerate() {
            let raw = self.defs[i].to_raw(src.plain(i));
            if let Some(target) = s.release_target {
                if raw == target {
                    // Base has caught up with the unit: nothing to echo.
                    s.last_sent = Some(target);
                    s.pending = None;
                    s.hold_until = 0;
                    s.release_target = None;
                    continue;
                }
                if self.now < s.hold_until {
                    s.pending = None;
                    continue;
                }
                // Hold expired and Base never caught up (host refused the
                // write, or the parameter is automated): give up on the
                // release and fall through to the usual rule.
                s.release_target = None;
            }
            if self.now < s.hold_until {
                s.pending = None;
            } else if apply_all {
                s.last_sent = None;
                s.pending = Some(raw);
            } else if s.last_sent == Some(raw) {
                s.pending = None;
            } else {
                s.pending = Some(raw);
            }
        }

        // 2. Budget.
        let rate = cfg.rate_per_s.max(0.0) as f64;
        self.tokens = (self.tokens + rate * block_len as f64 / sample_rate.max(1.0) as f64)
            .min(cfg.burst.max(1) as f64);
        let interval = (cfg.min_interval_ms.max(0.0) / 1000.0 * sample_rate) as u64;

        // 3. Round-robin spend over patch slots, then link cells.
        let slots_n = self.slots.len();
        let n = slots_n + LINK_CELLS;
        let mut sent = 0;
        'spend: while self.tokens + 1e-9 >= 1.0 && n > 0 {
            let mut scanned = 0;
            loop {
                if scanned == n {
                    break 'spend; // nothing eligible this block
                }
                let i = self.cursor;
                self.cursor = (self.cursor + 1) % n;
                scanned += 1;
                if i >= slots_n {
                    let cell = i - slots_n;
                    if let Some(on) = self.links[cell].take() {
                        self.tokens -= 1.0;
                        sent += 1;
                        emit(Tx::Link(LinkSend {
                            lfo: (cell / LINK_POTS) as u8,
                            pot: (cell % LINK_POTS) as u8,
                            on,
                        }));
                        break;
                    }
                    continue;
                }
                let s = &mut self.slots[i];
                if let Some(raw) = s.pending {
                    if self.now >= s.next_ok {
                        s.pending = None;
                        s.last_sent = Some(raw);
                        s.next_ok = self.now + interval;
                        self.tokens -= 1.0;
                        sent += 1;
                        emit(Tx::Param(Send { slot: i, raw }));
                        break;
                    }
                }
            }
        }

        self.now += block_len as u64;
        sent
    }
}

impl Default for Scheduler {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;
    /// 10 ms blocks.
    const BLOCK: u32 = 480;

    fn defaults() -> Vec<i32> {
        registry::patch().iter().map(|d| d.default as i32).collect()
    }

    fn collect(s: &mut Scheduler, cfg: &Config, src: &[i32]) -> Vec<Send> {
        collect_all(s, cfg, src)
            .into_iter()
            .filter_map(|t| match t {
                Tx::Param(x) => Some(x),
                Tx::Link(_) => None,
            })
            .collect()
    }

    fn collect_all(s: &mut Scheduler, cfg: &Config, src: &[i32]) -> Vec<Tx> {
        let mut out = Vec::new();
        s.tick(BLOCK, SR, cfg, src, |x| out.push(x));
        out
    }

    #[test]
    fn a_link_request_goes_out_once_with_the_firmware_encoding() {
        let mut s = Scheduler::new();
        let v = defaults();
        s.seed(&v[..]);
        let cfg = Config::default();
        // LFO2 → op_mul_3 (pot 10), as poked on the unit 2026-10-17.
        s.request_link(1, 10, true);
        assert_eq!(s.pending(), 1);
        let out = collect_all(&mut s, &cfg, &v);
        let want = LinkSend { lfo: 1, pot: 10, on: true };
        assert_eq!(out, vec![Tx::Link(want)]);
        assert_eq!((want.nrpn(), want.value()), (1001, 21));
        assert_eq!(LinkSend { lfo: 2, pot: 50, on: true }.value(), 101);
        assert!(collect_all(&mut s, &cfg, &v).is_empty());
        // Out of range: ignored.
        s.request_link(3, 0, true);
        s.request_link(0, 51, true);
        assert_eq!(s.pending(), 0);
    }

    #[test]
    fn links_coalesce_and_share_the_budget_with_parameters() {
        let cfg = Config {
            rate_per_s: 100.0, // one token per block
            min_interval_ms: 0.0,
            burst: 1,
        };
        let mut s = Scheduler::new();
        let mut v = defaults();
        s.seed(&v[..]);
        s.request_link(0, 2, true);
        s.request_link(0, 2, false); // newest wins, one send
        s.request_link(2, 36, true);
        let fat = registry::slot_of("fat").unwrap();
        v[fat] = 99;
        let mut all = Vec::new();
        for _ in 0..10 {
            let out = collect_all(&mut s, &cfg, &v);
            assert!(out.len() <= 1, "the bucket holds one token per block");
            all.extend(out);
        }
        assert_eq!(all.len(), 3);
        assert!(all.contains(&Tx::Param(Send { slot: fat, raw: 99 })));
        assert!(all.contains(&Tx::Link(LinkSend { lfo: 0, pot: 2, on: false })));
        assert!(all.contains(&Tx::Link(LinkSend { lfo: 2, pot: 36, on: true })));
        assert_eq!(s.pending(), 0);
    }

    #[test]
    fn apply_all_leaves_links_alone() {
        let mut s = Scheduler::new();
        let v = defaults();
        s.seed(&v[..]);
        s.request_apply_all();
        let mut links = 0;
        for _ in 0..200 {
            links += collect_all(&mut s, &Config::default(), &v)
                .iter()
                .filter(|t| matches!(t, Tx::Link(_)))
                .count();
        }
        assert_eq!(links, 0);
    }

    #[test]
    fn nothing_is_sent_after_seeding() {
        let mut s = Scheduler::new();
        let v = defaults();
        s.seed(&v[..]);
        let cfg = Config::default();
        for _ in 0..20 {
            assert!(collect(&mut s, &cfg, &v).is_empty());
        }
    }

    #[test]
    fn resend_sends_the_current_value_of_that_slot_only() {
        let mut s = Scheduler::new();
        let mut v = defaults();
        s.seed(&v[..]);
        let cfg = Config::default();
        let arp = registry::slot_of("arp_mode").unwrap();
        v[arp] = 2;
        assert_eq!(collect(&mut s, &cfg, &v).len(), 1); // first try (refused on the unit)
        s.resend(arp);
        let raw = registry::patch()[arp].to_raw(2);
        // Within the per-parameter interval it waits; then exactly once.
        let out: Vec<Send> = (0..10).flat_map(|_| collect(&mut s, &cfg, &v)).collect();
        assert_eq!(out, vec![Send { slot: arp, raw }]);
    }

    #[test]
    fn one_change_one_send_with_the_right_raw() {
        let mut s = Scheduler::new();
        let mut v = defaults();
        s.seed(&v[..]);
        let cfg = Config::default();
        let mul = registry::slot_of("op_mul_1").unwrap();
        v[mul] = 3;
        let out = collect(&mut s, &cfg, &v);
        assert_eq!(out, vec![Send { slot: mul, raw: 3 << 4 }]);
        assert!(collect(&mut s, &cfg, &v).is_empty(), "no resend of an unchanged value");
    }

    #[test]
    fn budget_limits_sends_per_second() {
        // 100 tx/s, 10 ms blocks → exactly one token per block.
        let cfg = Config {
            rate_per_s: 100.0,
            min_interval_ms: 0.0,
            burst: 1,
        };
        let mut s = Scheduler::new();
        let mut v = defaults();
        s.seed(&v[..]);
        for (i, val) in v.iter_mut().enumerate().take(10) {
            // Wrap so a slot already at its maximum still changes.
            *val = (*val + 1) % (registry::patch()[i].max_plain() + 1);
        }
        let mut total = 0;
        for _ in 0..10 {
            let n = collect(&mut s, &cfg, &v).len();
            assert!(n <= 1);
            total += n;
        }
        assert_eq!(total, 10, "ten dirty slots drain at one per block");
        assert!(collect(&mut s, &cfg, &v).is_empty());
    }

    #[test]
    fn coalescing_keeps_only_the_newest_value() {
        // Budget too small to send for a while; value keeps moving.
        let cfg = Config {
            rate_per_s: 10.0, // 0.1 token per block
            min_interval_ms: 0.0,
            burst: 1,
        };
        let mut s = Scheduler::new();
        let mut v = defaults();
        s.seed(&v[..]);
        let fat = registry::slot_of("fat").unwrap();
        let mut sends = Vec::new();
        for step in 1..=9 {
            v[fat] = step * 10;
            sends.extend(collect(&mut s, &cfg, &v));
        }
        // 9 blocks × 0.1 = 0.9 tokens: nothing yet; the 10th block sends 90.
        assert!(sends.is_empty());
        v[fat] = 100;
        let out = collect(&mut s, &cfg, &v);
        assert_eq!(out, vec![Send { slot: fat, raw: 100 }]);
    }

    #[test]
    fn revert_before_send_cancels_the_pending_value() {
        let cfg = Config {
            rate_per_s: 10.0,
            min_interval_ms: 0.0,
            burst: 1,
        };
        let mut s = Scheduler::new();
        let mut v = defaults();
        s.seed(&v[..]);
        let fat = registry::slot_of("fat").unwrap();
        let orig = v[fat];
        v[fat] = 200;
        assert!(collect(&mut s, &cfg, &v).is_empty());
        v[fat] = orig;
        for _ in 0..30 {
            assert!(collect(&mut s, &cfg, &v).is_empty());
        }
        assert_eq!(s.pending(), 0);
    }

    #[test]
    fn per_parameter_interval_is_respected() {
        // Plenty of global budget, but one parameter may only send every 50 ms.
        let cfg = Config {
            rate_per_s: 1000.0,
            min_interval_ms: 50.0,
            burst: 8,
        };
        let mut s = Scheduler::new();
        let mut v = defaults();
        s.seed(&v[..]);
        let fat = registry::slot_of("fat").unwrap();
        let mut sends = 0;
        for i in 0..20 {
            v[fat] = i + 1; // changes every block
            sends += collect(&mut s, &cfg, &v).len();
        }
        // 20 blocks = 200 ms → sends at t=0,50,100,150 = 4.
        assert_eq!(sends, 4);
    }

    #[test]
    fn round_robin_is_fair() {
        let cfg = Config {
            rate_per_s: 100.0,
            min_interval_ms: 0.0,
            burst: 1,
        };
        let mut s = Scheduler::new();
        let mut v = defaults();
        s.seed(&v[..]);
        let a = registry::slot_of("fat").unwrap();
        let b = registry::slot_of("glide").unwrap();
        let mut order = Vec::new();
        for i in 1..=6 {
            v[a] = i;
            v[b] = i;
            order.extend(collect(&mut s, &cfg, &v).into_iter().map(|x| x.slot));
        }
        assert_eq!(order.len(), 6);
        assert_ne!(order[0], order[1]);
        assert_eq!(order[0], order[2]);
        assert_eq!(order[1], order[3]);
    }

    #[test]
    fn apply_all_streams_the_whole_patch_once() {
        let cfg = Config::default(); // 120/s, burst 4
        let mut s = Scheduler::new();
        let v = defaults();
        s.seed(&v[..]);
        s.request_apply_all();
        let mut all = Vec::new();
        let mut blocks = 0;
        while blocks < 500 {
            let out = collect(&mut s, &cfg, &v);
            blocks += 1;
            if out.is_empty() && s.pending() == 0 && blocks > 1 {
                break;
            }
            all.extend(out);
        }
        assert_eq!(all.len(), registry::PATCH_LEN);
        let mut slots: Vec<usize> = all.iter().map(|x| x.slot).collect();
        slots.sort_unstable();
        slots.dedup();
        assert_eq!(slots.len(), registry::PATCH_LEN, "each slot exactly once");
        // 74 sends at 120/s ≈ 0.62 s ≈ 62 blocks of 10 ms.
        assert!((55..=80).contains(&blocks), "took {blocks} blocks");
        for x in &all {
            assert_eq!(x.raw, registry::patch()[x.slot].to_raw(v[x.slot]));
        }
    }

    #[test]
    fn hold_suppresses_sends_until_release_or_timeout() {
        let mut s = Scheduler::new();
        let cfg = Config::default();
        let mut src = defaults();
        s.seed(&src[..]);
        let slot = registry::slot_of("op_mul_1").unwrap();

        // Panel reports MUL raw 112 (step 7); the plugin still holds step 1.
        s.hold(slot, 48_000); // 1 s at 48 kHz
        assert!(s.is_held(slot));
        // Base has not been written yet: nothing must go out for that slot,
        // even though Effective (1) differs from what the panel holds.
        for _ in 0..100 {
            assert!(collect(&mut s, &cfg, &src).is_empty());
        }
        // GUI writes Base = 7 and releases with the quantised raw: no echo.
        src[slot] = 7;
        s.release(slot, 112);
        assert!(collect(&mut s, &cfg, &src).is_empty());
        assert!(!s.is_held(slot));
        // A later user edit sends as usual.
        src[slot] = 8;
        assert_eq!(collect(&mut s, &cfg, &src), vec![Send { slot, raw: 128 }]);
    }

    /// The host applies a GUI write later; until Base shows the released
    /// raw, the old Base must not go out (2026-10-17: one echo per dump).
    #[test]
    fn release_waits_for_base_to_catch_up() {
        let mut s = Scheduler::new();
        let cfg = Config::default();
        let mut src = defaults();
        s.seed(&src[..]);
        let slot = registry::slot_of("op_mul_1").unwrap();
        s.hold(slot, 48_000);
        // GUI asked the host to write 7 and released — but Base still reads 1.
        s.release(slot, 112);
        for _ in 0..50 {
            assert!(collect(&mut s, &cfg, &src).is_empty(), "old Base echoed");
        }
        assert!(s.is_held(slot));
        // The host applies the write: release completes, still nothing sent.
        src[slot] = 7;
        assert!(collect(&mut s, &cfg, &src).is_empty());
        assert!(!s.is_held(slot));
        assert_eq!(s.last_sent(slot), Some(112));
        // A real edit afterwards goes out as usual.
        src[slot] = 8;
        assert_eq!(collect(&mut s, &cfg, &src), vec![Send { slot, raw: 128 }]);
    }

    /// If Base never catches up before the hold expires, the release is
    /// dropped and the slot behaves as before: nothing is sent until Base
    /// moves.
    #[test]
    fn release_gives_up_when_the_hold_expires() {
        let mut s = Scheduler::new();
        let cfg = Config::default();
        let src = defaults();
        s.seed(&src[..]);
        let slot = registry::slot_of("op_mul_1").unwrap();
        s.hold(slot, 640);
        s.release(slot, 112);
        for _ in 0..12 {
            assert!(collect(&mut s, &cfg, &src).is_empty());
        }
        assert!(!s.is_held(slot));
        assert_eq!(s.last_sent(slot), Some(registry::patch()[slot].to_raw(src[slot])));
    }

    #[test]
    fn hold_expires_without_touching_last_sent() {
        let mut s = Scheduler::new();
        let cfg = Config::default();
        let src = defaults();
        s.seed(&src[..]);
        let slot = registry::slot_of("op_level_2").unwrap();
        s.hold(slot, 640); // ten 64-sample blocks
        for _ in 0..10 {
            assert!(collect(&mut s, &cfg, &src).is_empty());
        }
        assert!(!s.is_held(slot));
        // Base unchanged and last_sent unchanged: still nothing to send
        // (GUI closed: SPEC §8.1 "只更新 Last Reported").
        assert!(collect(&mut s, &cfg, &src).is_empty());
        assert_eq!(s.last_sent(slot), Some(registry::patch()[slot].to_raw(src[slot])));
    }
}
