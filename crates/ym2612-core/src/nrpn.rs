//! NRPN codec and the few MEGAfm protocol facts the P0 spike needs.
//!
//! Pure functions and a small state machine; no nih-plug types, so this runs
//! under plain `cargo test` (SPEC §6 "Codec 與 Registry 不依賴 nih-plug 型別").
//! The decoder mirrors the firmware's receive state machine in
//! `src/midi.cpp` (twistedelectrons/MEGAfm @ bc034f3, v5.0) so that what we
//! accept is what the hardware accepts.

/// CC 99: NRPN number MSB.
pub const CC_NRPN_MSB: u8 = 99;
/// CC 98: NRPN number LSB.
pub const CC_NRPN_LSB: u8 = 98;
/// CC 6: data entry MSB.
pub const CC_DATA_MSB: u8 = 6;
/// CC 38: data entry LSB.
pub const CC_DATA_LSB: u8 = 38;

/// One NRPN transaction as the four `(cc, value)` pairs the firmware expects,
/// in the order it expects them (99, 98, 6, 38). Both inputs are 14-bit.
pub fn encode(nrpn: u16, value: u16) -> [(u8, u8); 4] {
    debug_assert!(nrpn < 0x4000 && value < 0x4000);
    [
        (CC_NRPN_MSB, ((nrpn >> 7) & 0x7F) as u8),
        (CC_NRPN_LSB, (nrpn & 0x7F) as u8),
        (CC_DATA_MSB, ((value >> 7) & 0x7F) as u8),
        (CC_DATA_LSB, (value & 0x7F) as u8),
    ]
}

/// Incremental NRPN decoder fed one CC at a time.
///
/// Same rules as the firmware: CC 99 always starts a new transaction; 98, 6
/// and 38 are only accepted in that order; any other CC is ignored by the
/// decoder and does **not** abort a transaction in flight (the firmware treats
/// it as a plain pot move and keeps `nrpn_state`).
#[derive(Debug, Default, Clone, Copy)]
pub struct Decoder {
    state: u8,
    nrpn: u16,
    value: u16,
}

impl Decoder {
    pub const fn new() -> Self {
        Self {
            state: 0,
            nrpn: 0,
            value: 0,
        }
    }

    /// Feed one control change. Returns `Some((nrpn, value))` when the fourth
    /// CC completes a transaction.
    pub fn feed(&mut self, cc: u8, val: u8) -> Option<(u16, u16)> {
        let val = (val & 0x7F) as u16;
        match (cc, self.state) {
            (CC_NRPN_MSB, _) => {
                self.nrpn = val;
                self.state = 1;
                None
            }
            (CC_NRPN_LSB, 1) => {
                self.nrpn = (self.nrpn << 7) | val;
                self.state = 2;
                None
            }
            (CC_DATA_MSB, 2) => {
                self.value = val;
                self.state = 3;
                None
            }
            (CC_DATA_LSB, 3) => {
                self.value = (self.value << 7) | val;
                self.state = 0;
                Some((self.nrpn, self.value))
            }
            _ => None,
        }
    }
}

/// MEGAfm protocol constants used by the spike. Source: `NRPN.md` and the
/// firmware at twistedelectrons/MEGAfm @ bc034f3 (tag v5.0, 2026-06-14).
pub mod megafm {
    /// SysEx manufacturer ID (`F0 00 21 44 …`).
    pub const SYSEX_ID: [u8; 3] = [0x00, 0x21, 0x44];

    /// NRPN: operator 1 multiplier (`NRPN_OP1_BASE + NRPN_OP_MULT`). Firmware
    /// ≥ 5.0 only.
    pub const NRPN_OP1_MUL: u16 = 2001;
    /// NRPN: "dump current settings" → device answers with a SysEx `5C` dump.
    pub const NRPN_DUMP: u16 = 10;

    /// Legacy (firmware ≤ 4.1) CC for operator 1 multiplier. The CC carries
    /// `raw >> 1`; the firmware reconstructs `val << 1`.
    pub const CC_OP1_MUL_LEGACY: u8 = 27;

    /// `fmShifts[1]`: how many bits the 8-bit pot value is shifted right to
    /// obtain the YM2612 MUL register (0–15). Verified against `FM.cpp`
    /// (`ym.setMultiply(data >> fmShifts[number])`); the shift table itself is
    /// in `MEGAfm.cpp`. Hardware test (SPEC §14 Q9) confirms the display.
    pub const MUL_SHIFT: u8 = 4;

    /// YM2612 MUL register value for an 8-bit pot/NRPN value.
    pub fn mul_register(raw: u8) -> u8 {
        raw >> MUL_SHIFT
    }

    /// Musical multiplier for a MUL register value: 0 means ×0.5, otherwise ×n.
    pub fn mul_factor(reg: u8) -> f32 {
        if reg == 0 {
            0.5
        } else {
            reg as f32
        }
    }

    /// Legacy 7-bit CC value for an 8-bit pot value.
    pub fn legacy_cc_value(raw: u8) -> u8 {
        raw >> 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_op1_mul() {
        // 2001 = 0b0000_1111_101_0001 → MSB 15, LSB 81; 128 → MSB 1, LSB 0.
        assert_eq!(
            encode(megafm::NRPN_OP1_MUL, 128),
            [(99, 15), (98, 81), (6, 1), (38, 0)]
        );
    }

    #[test]
    fn roundtrip_all_ops() {
        let mut d = Decoder::new();
        for nrpn in [10u16, 2001, 3001, 5009, 0x3FFF] {
            for value in [0u16, 1, 127, 128, 255, 0x3FFF] {
                let mut out = None;
                for (cc, v) in encode(nrpn, value) {
                    out = d.feed(cc, v);
                }
                assert_eq!(out, Some((nrpn, value)), "nrpn {nrpn} value {value}");
            }
        }
    }

    #[test]
    fn out_of_order_is_dropped() {
        let mut d = Decoder::new();
        assert_eq!(d.feed(98, 81), None);
        assert_eq!(d.feed(6, 1), None);
        assert_eq!(d.feed(38, 0), None);
        // A fresh 99 restarts cleanly afterwards.
        let mut out = None;
        for (cc, v) in encode(2001, 16) {
            out = d.feed(cc, v);
        }
        assert_eq!(out, Some((2001, 16)));
    }

    #[test]
    fn unrelated_cc_does_not_abort() {
        // Mirrors the firmware: a mod-wheel CC in the middle is a pot move,
        // the NRPN transaction still completes.
        let mut d = Decoder::new();
        assert_eq!(d.feed(99, 15), None);
        assert_eq!(d.feed(1, 64), None);
        assert_eq!(d.feed(98, 81), None);
        assert_eq!(d.feed(6, 0), None);
        assert_eq!(d.feed(38, 16), Some((2001, 16)));
    }

    #[test]
    fn restart_with_99_mid_transaction() {
        let mut d = Decoder::new();
        assert_eq!(d.feed(99, 15), None);
        assert_eq!(d.feed(98, 81), None);
        assert_eq!(d.feed(99, 0), None); // restart
        assert_eq!(d.feed(98, 10), None);
        assert_eq!(d.feed(6, 0), None);
        assert_eq!(d.feed(38, 1), Some((10, 1)));
    }

    #[test]
    fn mul_mapping() {
        assert_eq!(megafm::mul_register(0), 0);
        assert_eq!(megafm::mul_register(15), 0);
        assert_eq!(megafm::mul_register(16), 1);
        assert_eq!(megafm::mul_register(255), 15);
        assert_eq!(megafm::mul_factor(0), 0.5);
        assert_eq!(megafm::mul_factor(7), 7.0);
        assert_eq!(megafm::legacy_cc_value(255), 127);
    }
}
