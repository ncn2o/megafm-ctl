//! The MEGAfm SysEx preset dump (command `5C`): parser and encoder.
//!
//! The unit emits one whenever a preset is loaded, and on request when it
//! receives NRPN 10 (`NRPN_DUMP_CURRENT_SETTINGS`); both go through the same
//! `dumpPresetAsSysEx()` in firmware v5.0 `sysex.cpp`. It is the only
//! complete source of hardware state: parameters without a physical pot
//! (`op_env_mode`, `op_rate_scaling`) can never arrive as panel NRPN.
//!
//! Layout (all values 7-bit on the wire):
//!
//! ```text
//! F0 00 21 44 5C            manufacturer + command
//! len                       arp sequence length, 0..=16
//! len × (msb lsb)           arp steps, 14-bit, 255 = rest
//! N   × (id_hi id_lo v_hi v_lo)   NRPN number + value, 14-bit each
//! F7
//! ```
//!
//! The prefix is therefore **variable**: the 893-byte fixture has a
//! one-step sequence, a 16-step one gives 923 bytes. `N` is 221 on v5.0:
//! 86 parameters once each plus a 45-entry LFO link table for each of
//! NRPN 1000/1001/1002, encoded `(pot << 1) | linked`.

use crate::nrpn::megafm::SYSEX_ID;
use crate::registry::{self, PATCH_LEN};

/// SysEx command byte of a preset dump (`92`).
pub const CMD_PRESET_DUMP: u8 = 0x5C;
/// First NRPN number of the LFO link table (1000, 1001, 1002 = LFO 1–3).
pub const NRPN_LFO_LINK: u16 = 1000;
/// Arp step value meaning "rest".
pub const ARP_REST: u16 = 255;
/// Longest arp sequence the firmware stores (`byte seq[16]`).
pub const ARP_MAX_STEPS: usize = 16;

/// A decoded dump. `entries` keep wire order; link-table rows repeat their id.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Dump {
    pub arp: Vec<u16>,
    pub entries: Vec<(u16, u16)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// Fewer than the 7 bytes an empty dump needs.
    TooShort(usize),
    /// Does not start with `F0`.
    NotSysEx,
    /// Manufacturer bytes are not Twisted Electrons.
    WrongManufacturer([u8; 3]),
    /// Some other Twisted Electrons message (arp dump `94`, …).
    NotPresetDump(u8),
    /// The arp length byte claims more steps than the message holds.
    ArpTruncated { steps: usize },
    /// The message does not end in `F7`.
    Unterminated,
    /// The NRPN section is not a whole number of 4-byte entries.
    EntryTruncated { trailing: usize },
    /// A byte with bit 7 set inside the body.
    NotSevenBit { at: usize },
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for Error {}

/// Header check only — enough for a receive path to recognise a dump
/// before it is complete.
pub fn is_preset_dump(bytes: &[u8]) -> bool {
    bytes.len() >= 5 && bytes[0] == 0xF0 && bytes[1..4] == SYSEX_ID && bytes[4] == CMD_PRESET_DUMP
}

pub fn parse(bytes: &[u8]) -> Result<Dump, Error> {
    if bytes.len() < 7 {
        return Err(Error::TooShort(bytes.len()));
    }
    if bytes[0] != 0xF0 {
        return Err(Error::NotSysEx);
    }
    if bytes[1..4] != SYSEX_ID {
        return Err(Error::WrongManufacturer([bytes[1], bytes[2], bytes[3]]));
    }
    if bytes[4] != CMD_PRESET_DUMP {
        return Err(Error::NotPresetDump(bytes[4]));
    }
    if *bytes.last().unwrap() != 0xF7 {
        return Err(Error::Unterminated);
    }
    let body = &bytes[5..bytes.len() - 1];
    if let Some(at) = body.iter().position(|b| b & 0x80 != 0) {
        return Err(Error::NotSevenBit { at: at + 5 });
    }
    let steps = body[0] as usize;
    let seq = &body[1..];
    if seq.len() < steps * 2 {
        return Err(Error::ArpTruncated { steps });
    }
    let arp = seq[..steps * 2]
        .chunks_exact(2)
        .map(|p| ((p[0] as u16) << 7) | p[1] as u16)
        .collect();
    let rest = &seq[steps * 2..];
    if rest.len() % 4 != 0 {
        return Err(Error::EntryTruncated {
            trailing: rest.len() % 4,
        });
    }
    let entries = rest
        .chunks_exact(4)
        .map(|e| {
            (
                ((e[0] as u16) << 7) | e[1] as u16,
                ((e[2] as u16) << 7) | e[3] as u16,
            )
        })
        .collect();
    Ok(Dump { arp, entries })
}

/// Exact inverse of [`parse`]: `parse(&encode(d)) == Ok(d)`.
pub fn encode(d: &Dump) -> Vec<u8> {
    let mut out = Vec::with_capacity(7 + d.arp.len() * 2 + d.entries.len() * 4);
    out.push(0xF0);
    out.extend_from_slice(&SYSEX_ID);
    out.push(CMD_PRESET_DUMP);
    out.push(d.arp.len().min(ARP_MAX_STEPS) as u8);
    for &s in d.arp.iter().take(ARP_MAX_STEPS) {
        out.push(((s >> 7) & 0x7F) as u8);
        out.push((s & 0x7F) as u8);
    }
    for &(id, v) in &d.entries {
        out.push(((id >> 7) & 0x7F) as u8);
        out.push((id & 0x7F) as u8);
        out.push(((v >> 7) & 0x7F) as u8);
        out.push((v & 0x7F) as u8);
    }
    out.push(0xF7);
    out
}

impl Dump {
    /// Value of the first entry with this NRPN number.
    pub fn get(&self, nrpn: u16) -> Option<u16> {
        self.entries.iter().find(|(n, _)| *n == nrpn).map(|&(_, v)| v)
    }

    /// The 74 registry patch slots as 8-bit wire values, in scheduler slot
    /// order. `None` where the dump has no such entry or the value does not
    /// fit in a byte.
    pub fn patch(&self) -> [Option<u8>; PATCH_LEN] {
        let mut out = [None; PATCH_LEN];
        for (slot, def) in registry::patch().iter().enumerate() {
            out[slot] = self.get(def.nrpn).and_then(|v| u8::try_from(v).ok());
        }
        out
    }

    /// LFO link table for `lfo` (0..3) as `(pot, linked)` rows.
    pub fn lfo_links(&self, lfo: u8) -> impl Iterator<Item = (u8, bool)> + '_ {
        let id = NRPN_LFO_LINK + lfo as u16;
        self.entries
            .iter()
            .filter(move |(n, _)| *n == id)
            .map(|&(_, v)| ((v >> 1) as u8, v & 1 == 1))
    }

    /// Entries that are neither patch slots nor link rows: the device
    /// settings (11, 112–114, 200–207).
    pub fn device_settings(&self) -> impl Iterator<Item = (u16, u16)> + '_ {
        self.entries.iter().copied().filter(|(n, _)| {
            !(NRPN_LFO_LINK..NRPN_LFO_LINK + 3).contains(n)
                && registry::patch().iter().all(|d| d.nrpn != *n)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &[u8] = include_bytes!("../../../fixtures/dump-5c-2026-09-09.syx");

    #[test]
    fn fixture_parses_to_the_documented_shape() {
        let d = parse(FIXTURE).unwrap();
        assert_eq!(FIXTURE.len(), 893);
        assert_eq!(d.arp, vec![0], "one-step sequence, not a fixed header");
        assert_eq!(d.entries.len(), 221);
        for lfo in 0..3 {
            assert_eq!(d.lfo_links(lfo).count(), 45, "LFO {lfo} link rows");
        }
        // 86 single entries = 74 patch + 12 device settings (decision 7).
        let dev: Vec<u16> = d.device_settings().map(|(n, _)| n).collect();
        assert_eq!(dev, [112, 113, 114, 200, 201, 11, 202, 203, 204, 205, 206, 207]);
    }

    #[test]
    fn every_patch_slot_is_present() {
        let d = parse(FIXTURE).unwrap();
        let p = d.patch();
        let missing: Vec<&str> = registry::patch()
            .iter()
            .zip(p.iter())
            .filter(|(_, v)| v.is_none())
            .map(|(def, _)| def.id)
            .collect();
        assert!(missing.is_empty(), "missing: {missing:?}");
        // Spot values read off the unit on 2026-09-09.
        assert_eq!(d.get(208), Some(3), "voice mode");
        assert_eq!(d.get(229), Some(130), "volume");
        assert_eq!(d.get(231), Some(160), "algorithm raw → step 5");
        assert_eq!(registry::def("algorithm").from_raw(160), 5);
        assert_eq!(d.get(5002), Some(222), "OP4 level");
    }

    #[test]
    fn links_decode_as_pot_and_flag() {
        let d = parse(FIXTURE).unwrap();
        let rows: Vec<(u8, bool)> = d.lfo_links(0).collect();
        let pots: Vec<u8> = rows.iter().map(|r| r.0).collect();
        // 51 pots minus the six the firmware skips (3, 12, 21, 30, 44, 45).
        let expected: Vec<u8> = (0..51u8)
            .filter(|p| ![3, 12, 21, 30, 44, 45].contains(p))
            .collect();
        assert_eq!(pots, expected);
    }

    #[test]
    fn encode_is_the_exact_inverse() {
        let d = parse(FIXTURE).unwrap();
        assert_eq!(encode(&d), FIXTURE);
    }

    #[test]
    fn arp_length_is_read_not_assumed() {
        let mut d = parse(FIXTURE).unwrap();
        d.arp = (0..16).map(|i| if i % 4 == 3 { ARP_REST } else { 60 + i }).collect();
        let bytes = encode(&d);
        assert_eq!(bytes.len(), 923);
        let back = parse(&bytes).unwrap();
        assert_eq!(back, d);
        assert_eq!(back.entries.len(), 221);
        // And an empty sequence.
        d.arp.clear();
        let bytes = encode(&d);
        assert_eq!(bytes.len(), 891);
        assert_eq!(parse(&bytes).unwrap(), d);
    }

    #[test]
    fn errors_are_specific() {
        assert_eq!(parse(&[0xF0, 0, 0x21, 0x44, 0x5C, 0]), Err(Error::TooShort(6)));
        assert_eq!(parse(&[0x90, 0, 0x21, 0x44, 0x5C, 0, 0xF7]), Err(Error::NotSysEx));
        assert_eq!(
            parse(&[0xF0, 0x7E, 0x21, 0x44, 0x5C, 0, 0xF7]),
            Err(Error::WrongManufacturer([0x7E, 0x21, 0x44]))
        );
        assert_eq!(
            parse(&[0xF0, 0, 0x21, 0x44, 0x5E, 0, 0xF7]),
            Err(Error::NotPresetDump(0x5E))
        );
        assert_eq!(
            parse(&[0xF0, 0, 0x21, 0x44, 0x5C, 0, 0x00]),
            Err(Error::Unterminated)
        );
        assert_eq!(
            parse(&[0xF0, 0, 0x21, 0x44, 0x5C, 2, 0, 60, 0xF7]),
            Err(Error::ArpTruncated { steps: 2 })
        );
        assert_eq!(
            parse(&[0xF0, 0, 0x21, 0x44, 0x5C, 0, 15, 81, 0, 0xF7]),
            Err(Error::EntryTruncated { trailing: 3 })
        );
        assert_eq!(
            parse(&[0xF0, 0, 0x21, 0x44, 0x5C, 0, 15, 0x81, 0, 0, 0xF7]),
            Err(Error::NotSevenBit { at: 7 })
        );
        let mut cut = FIXTURE.to_vec();
        cut.truncate(400);
        assert!(parse(&cut).is_err());
        assert!(is_preset_dump(&cut));
        assert!(!is_preset_dump(&[0xF0, 0, 0x21, 0x44, 0x5E]));
    }

    #[test]
    fn empty_dump_roundtrips() {
        let d = Dump::default();
        let b = encode(&d);
        assert_eq!(b, [0xF0, 0, 0x21, 0x44, 0x5C, 0, 0xF7]);
        assert_eq!(parse(&b), Ok(d));
    }
}
