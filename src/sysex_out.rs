//! Resending refused values as SysEx `91` (`0x5B`), decision 27.
//!
//! Firmware 5.0's echo filter drops an incoming CC equal to the last CC the
//! unit sent, so an NRPN whose data LSB matches the panel's last one never
//! lands. A `91` message goes through `handleNRPN()` without that filter
//! (measured 2026-11-11, proposal §3 experiment 1). It always rewrites the
//! arp sequence too, so the arp it carries must be fresh: every resend first
//! asks for a dump, takes the arp from it, sends `91`, then asks for a second
//! dump to see whether the values landed.
//!
//! Pure state machine plus a fixed-size message; `process()` drives it and
//! does the sending (no allocation here).

use nih_plug::midi::sysex::SysExMessage;
use ym2612_core::dump::ARP_MAX_STEPS;
use ym2612_core::nrpn::megafm::SYSEX_ID;
use ym2612_core::registry::PATCH_LEN;

/// SysEx command byte "set a whole patch" (same layout as the `5C` dump).
pub const CMD_SET_PATCH: u8 = 0x5B;

/// Header (6) + arp + every patch slot + `F7`.
pub const SX_MAX: usize = 6 + 2 * ARP_MAX_STEPS + 4 * PATCH_LEN + 1;

/// One outgoing SysEx message, stored inline so `process()` can queue it
/// without allocating.
#[derive(Debug, Clone, PartialEq)]
pub struct Sx {
    buf: [u8; SX_MAX],
    len: usize,
}

impl Sx {
    /// A `91` message: `arp` steps (14-bit, at most 16 are used) and
    /// `(nrpn, value)` entries (at most `PATCH_LEN`).
    pub fn set_patch(arp: &[u16], entries: impl IntoIterator<Item = (u16, u16)>) -> Self {
        let mut buf = [0u8; SX_MAX];
        let mut n = 0;
        let mut put = |b: u8, n: &mut usize| {
            buf[*n] = b;
            *n += 1;
        };
        put(0xF0, &mut n);
        for b in SYSEX_ID {
            put(b, &mut n);
        }
        put(CMD_SET_PATCH, &mut n);
        let arp = &arp[..arp.len().min(ARP_MAX_STEPS)];
        put(arp.len() as u8, &mut n);
        for &s in arp {
            put(((s >> 7) & 0x7F) as u8, &mut n);
            put((s & 0x7F) as u8, &mut n);
        }
        for (id, v) in entries.into_iter().take(PATCH_LEN) {
            put(((id >> 7) & 0x7F) as u8, &mut n);
            put((id & 0x7F) as u8, &mut n);
            put(((v >> 7) & 0x7F) as u8, &mut n);
            put((v & 0x7F) as u8, &mut n);
        }
        put(0xF7, &mut n);
        Sx { buf, len: n }
    }

    pub fn bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }
}

impl SysExMessage for Sx {
    type Buffer = [u8; SX_MAX];

    /// Incoming SysEx is read on the midir thread, not through the host.
    fn from_buffer(_buffer: &[u8]) -> Option<Self> {
        None
    }

    fn to_buffer(self) -> (Self::Buffer, usize) {
        (self.buf, self.len)
    }
}

/// Timing, in seconds of audio.
pub const DUMP_TIMEOUT_S: f32 = 1.5;
/// Gap between sending `91` and asking for the check dump, so the unit has
/// finished the message before the request arrives. The message may go out
/// on the background thread (decision 28), the request through the host.
pub const VERIFY_DELAY_S: f32 = 0.1;
/// After a resend that landed: the next one may start this soon (a refused
/// value under automation keeps producing new ones).
pub const RETRY_OK_S: f32 = 0.25;
/// After a dump that never came.
pub const RETRY_FAIL_S: f32 = 10.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Idle,
    /// Asked for the dump that supplies the arp.
    Fetch { gen: u32, deadline: u64 },
    /// `91` sent; ask for the check dump at `ask_at`, then wait for it.
    Verify { gen: u32, ask_at: u64, asked: bool, deadline: u64 },
}

/// What `process()` should do this block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    None,
    /// Send one quiet `NRPN 10` dump request.
    RequestDump,
    /// A fresh dump is in: build and send `91` from the refused slots.
    Send,
    /// The check dump is in. `ok` = none of the slots sent is still refused.
    Checked { ok: bool },
    /// No dump arrived in time (MIDI In not delivering?).
    NoDump,
}

#[derive(Debug, Clone, Copy)]
pub struct Resend {
    state: State,
    next_try: u64,
    /// The last check failed: the host or the cable dropped the SysEx.
    pub failed: bool,
}

impl Default for Resend {
    fn default() -> Self {
        Resend { state: State::Idle, next_try: 0, failed: false }
    }
}

impl Resend {
    /// One block. `now` = sample clock, `sr` = sample rate, `want` = some
    /// slot is refused and resending is possible (5.0 profile, MIDI In
    /// open), `gen` = dump counter. `sent_still_stuck` is asked only when
    /// the check dump arrives.
    pub fn step(&mut self, now: u64, sr: f32, want: bool, gen: u32, sent_still_stuck: impl FnOnce() -> bool) -> Action {
        let secs = |s: f32| (s * sr) as u64;
        match self.state {
            State::Idle => {
                if want && now >= self.next_try {
                    self.state = State::Fetch { gen, deadline: now + secs(DUMP_TIMEOUT_S) };
                    return Action::RequestDump;
                }
                Action::None
            }
            State::Fetch { gen: g, deadline } => {
                if gen != g {
                    if !want {
                        // The dump showed the unit already holds the values.
                        self.state = State::Idle;
                        return Action::None;
                    }
                    self.state = State::Verify {
                        gen,
                        ask_at: now + secs(VERIFY_DELAY_S),
                        asked: false,
                        deadline: now + secs(DUMP_TIMEOUT_S),
                    };
                    return Action::Send;
                }
                if now >= deadline {
                    return self.give_up(now, sr);
                }
                Action::None
            }
            State::Verify { gen: g, ask_at, asked, deadline } => {
                if !asked {
                    if now >= ask_at {
                        self.state = State::Verify { gen, ask_at, asked: true, deadline: now + secs(DUMP_TIMEOUT_S) };
                        return Action::RequestDump;
                    }
                    return Action::None;
                }
                if gen != g {
                    let ok = !sent_still_stuck();
                    self.failed = !ok;
                    self.state = State::Idle;
                    // Not landed: the path drops SysEx (Bitwig, 2026-11-11), so
                    // retrying on a timer only costs two dumps every time.
                    // Wait for the panel to move the refused LSB instead.
                    self.next_try = if ok { now + secs(RETRY_OK_S) } else { u64::MAX };
                    return Action::Checked { ok };
                }
                if now >= deadline {
                    return self.give_up(now, sr);
                }
                Action::None
            }
        }
    }

    fn give_up(&mut self, now: u64, sr: f32) -> Action {
        self.state = State::Idle;
        self.next_try = now + (RETRY_FAIL_S * sr) as u64;
        Action::NoDump
    }

    /// A resend is under way (for the headline).
    pub fn busy(&self) -> bool {
        self.state != State::Idle
    }

    /// The refused LSB moved (the panel was turned): forget the back-off,
    /// a fresh attempt may work.
    pub fn reset_backoff(&mut self) {
        self.next_try = 0;
        self.failed = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ym2612_core::dump;

    const SR: f32 = 1000.0; // 1 sample = 1 ms

    #[test]
    fn the_message_is_a_5c_dump_with_another_command_byte() {
        let d = dump::Dump { arp: vec![60, 255], entries: vec![(209, 0), (220, 98)] };
        let mut want = dump::encode(&d);
        want[4] = CMD_SET_PATCH;
        let sx = Sx::set_patch(&d.arp, d.entries.iter().copied());
        assert_eq!(sx.bytes(), &want[..]);
        let (buf, len) = sx.to_buffer();
        assert_eq!(&buf[..len], &want[..]);
    }

    #[test]
    fn a_full_message_fits() {
        let arp = [255u16; 20]; // more than the firmware stores: cut to 16
        let sx = Sx::set_patch(&arp, (0..PATCH_LEN as u16).map(|i| (300 + i, 255)));
        assert_eq!(sx.bytes().len(), SX_MAX);
        assert_eq!(sx.bytes()[5], 16);
        assert_eq!(*sx.bytes().last().unwrap(), 0xF7);
    }

    #[test]
    fn fetch_send_check_in_order() {
        let mut r = Resend::default();
        assert_eq!(r.step(0, SR, false, 0, || true), Action::None, "nothing refused");
        assert_eq!(r.step(1, SR, true, 0, || true), Action::RequestDump);
        assert!(r.busy());
        assert_eq!(r.step(2, SR, true, 0, || true), Action::None, "dump not in yet");
        assert_eq!(r.step(300, SR, true, 1, || true), Action::Send, "fresh arp");
        assert_eq!(r.step(390, SR, true, 1, || true), Action::None, "let the unit finish 91");
        assert_eq!(r.step(400, SR, true, 1, || true), Action::RequestDump, "check");
        assert_eq!(r.step(410, SR, true, 1, || true), Action::None);
        assert_eq!(r.step(640, SR, false, 2, || false), Action::Checked { ok: true });
        assert!(!r.busy() && !r.failed);
        assert_eq!(r.step(700, SR, true, 2, || true), Action::None, "short pause");
        assert_eq!(r.step(890, SR, true, 2, || true), Action::RequestDump);
    }

    #[test]
    fn a_resend_that_did_not_land_backs_off() {
        let mut r = Resend::default();
        r.step(0, SR, true, 0, || true);
        r.step(1, SR, true, 1, || true); // Send
        r.step(101, SR, true, 1, || true); // RequestDump
        assert_eq!(r.step(110, SR, true, 2, || true), Action::Checked { ok: false });
        assert!(r.failed);
        assert_eq!(r.step(5000, SR, true, 2, || true), Action::None, "backing off");
        assert_eq!(r.step(60_000, SR, true, 2, || true), Action::None, "no timer retry after a miss");
        r.reset_backoff();
        assert_eq!(r.step(5001, SR, true, 2, || true), Action::RequestDump, "panel moved: try again");
        assert!(!r.failed);
    }

    #[test]
    fn a_fetch_dump_that_settles_everything_sends_nothing() {
        let mut r = Resend::default();
        r.step(0, SR, true, 0, || true);
        assert_eq!(r.step(5, SR, false, 1, || true), Action::None);
        assert!(!r.busy());
    }

    #[test]
    fn no_dump_gives_up_and_waits() {
        let mut r = Resend::default();
        r.step(0, SR, true, 0, || true);
        assert_eq!(r.step(1499, SR, true, 0, || true), Action::None);
        assert_eq!(r.step(1500, SR, true, 0, || true), Action::NoDump);
        assert_eq!(r.step(1501, SR, true, 0, || true), Action::None);
        assert_eq!(r.step(11500, SR, true, 0, || true), Action::RequestDump);
    }
}
