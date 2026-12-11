//! Regression fixture (SPEC §13 "實測 MIDI capture 作為 regression fixture").
//!
//! `fixtures/2026-09-07-panel-knobs-nrpn.txt` is 60 s of turning eight panel
//! knobs (OP1–4 MUL and level) on firmware 5.0, captured on macOS from the
//! RME UCX "USB MIDI Device Port 1" with a standalone midir tool. The
//! decoder must reproduce what the firmware's own state machine would see:
//! 693 complete transactions, nothing stray, all on channel 7, only the
//! eight expected NRPN numbers, values in 0–255.

use std::collections::BTreeMap;

use megafm_ctl::nrpn::Decoder;

const FIXTURE: &str = include_str!("../fixtures/2026-09-07-panel-knobs-nrpn.txt");

/// `(channel, cc, value)` for every `CC` line; anything else is skipped.
fn parse() -> Vec<(u8, u8, u8)> {
    FIXTURE
        .lines()
        .filter_map(|l| {
            let mut t = l.split_whitespace().rev();
            let val = t.next()?.strip_prefix("val=")?.parse().ok()?;
            let cc = t.next()?.strip_prefix("cc=")?.parse().ok()?;
            let ch = t.next()?.strip_prefix("ch")?.parse().ok()?;
            (t.next()? == "CC").then_some((ch, cc, val))
        })
        .collect()
}

#[test]
fn panel_knobs_decode_cleanly() {
    let msgs = parse();
    assert_eq!(msgs.len(), 2772, "every message line parsed");
    assert!(msgs.iter().all(|&(ch, _, _)| ch == 7), "all on channel 7");

    let mut d = Decoder::new();
    let mut per_nrpn: BTreeMap<u16, Vec<u16>> = BTreeMap::new();
    let mut stray = 0;
    for &(_, cc, val) in &msgs {
        match d.feed(cc, val) {
            Some((n, v)) => per_nrpn.entry(n).or_default().push(v),
            // A CC that neither starts nor advances a transaction. In this
            // capture every CC belongs to one, so the decoder must never
            // sit idle on one of the four NRPN CCs.
            None if !matches!(cc, 99 | 98 | 6) => stray += 1,
            None => {}
        }
    }
    let total: usize = per_nrpn.values().map(Vec::len).sum();
    assert_eq!(total, 693, "complete transactions");
    assert_eq!(total * 4, msgs.len(), "no leftover CCs: 4 per transaction");
    assert_eq!(stray, 0);

    let expected: Vec<u16> = vec![2001, 2002, 3001, 3002, 4001, 4002, 5001, 5002];
    assert_eq!(per_nrpn.keys().copied().collect::<Vec<_>>(), expected);
    for (n, vals) in &per_nrpn {
        assert!(vals.iter().all(|&v| v <= 255), "NRPN {n}: raw 8-bit values");
    }
}
