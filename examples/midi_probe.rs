//! Which MIDI output actually reaches the MEGAfm, and does NRPN 10 answer?
//!
//! Read-only: the single message it sends is the `NRPN 10` dump *request*.
//! Nothing on the unit is written, so this is safe to run against a patch
//! you care about.
//!
//! It opens every input port at once, then tries each output port in turn
//! (every channel and request value given), and reports which combination
//! produced a `5C` dump and which input carried it.
//!
//! The request value matters: a handler shaped like
//! `if (byte_val) dumpPresetAsSysEx();` ignores the 0 we would send by
//! default, so every value is tried unless `--val` says otherwise.
//!
//! ```text
//! cargo run --example midi_probe
//! cargo run --example midi_probe -- --ch 7 --wait-ms 1500
//! cargo run --example midi_probe -- --out "USB MIDI Device Port 2"   # just one
//! cargo run --example midi_probe -- --out "USB MIDI Device Port 1" --ch 7   # one route, all values
//! cargo run --example midi_probe -- --val 0,1,127
//! ```
//!
//! `--poke <nrpn>=<value>` (repeatable) writes one NRPN and reads the unit
//! back, printing that parameter before and after. Measured 2026-09-09:
//! `NRPN <n> = 0` is a no-op on this firmware — the value simply does not
//! change — so this is how to find out whether a 14-bit value whose low byte
//! is zero (256, 0x100) gets through where a plain 0 does not.
//! **`--poke` writes to the unit**, unlike the route sweep above.
//!
//! `--links` prints which registry slots each hardware LFO is linked to
//! (from one dump); with `--poke 1000=<pot*2+1>` it shows the tables before
//! and after, which is how the link write was verified on the unit.
//!
//! `--listen <seconds>` prints every message the unit sends while you work
//! the panel, and ends with the last CC seen — the (number, value) the
//! firmware's echo filter will refuse next. Combine: `--listen 10 --poke …`
//! runs the pokes after the window.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use midir::{Ignore, MidiInput, MidiOutput, MidiOutputConnection};

use megafm_ctl::dump;
use megafm_ctl::nrpn::{self, megafm};
use megafm_ctl::registry;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let val = |k: &str| {
        args.iter()
            .position(|a| a == k)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let only_out = val("--out");
    let channels: Vec<u8> = match val("--ch") {
        Some(c) => vec![c.parse::<u8>().expect("--ch 1-16") - 1],
        None => (0..16).collect(),
    };
    let values: Vec<u16> = match val("--val") {
        Some(v) => v.split(',').map(|s| s.trim().parse().expect("--val n,n,n")).collect(),
        None => vec![0, 1, 64, 127],
    };
    let ccs: Vec<(u8, u8)> = args
        .iter()
        .enumerate()
        .filter(|(_, a)| a.as_str() == "--cc")
        .filter_map(|(i, _)| args.get(i + 1))
        .map(|kv| {
            let (n, v) = kv.split_once('=').expect("--cc <cc>=<value>");
            (n.trim().parse().expect("cc"), v.trim().parse().expect("value"))
        })
        .collect();
    let listen: Option<Duration> = val("--listen")
        .map(|s| Duration::from_secs(s.parse().expect("--listen <seconds>")));
    let links = args.iter().any(|a| a == "--links");
    let reads: Vec<u16> = args
        .iter()
        .enumerate()
        .filter(|(_, a)| a.as_str() == "--read")
        .filter_map(|(i, _)| args.get(i + 1))
        .map(|n| n.trim().parse().expect("--read <nrpn>"))
        .collect();
    let pokes: Vec<(u16, u16)> = args
        .iter()
        .enumerate()
        .filter(|(_, a)| a.as_str() == "--poke")
        .filter_map(|(i, _)| args.get(i + 1))
        .map(|kv| {
            let (n, v) = kv.split_once('=').expect("--poke <nrpn>=<value>");
            (n.trim().parse().expect("nrpn"), v.trim().parse().expect("value"))
        })
        .collect();
    let wait = Duration::from_millis(
        val("--wait-ms")
            .and_then(|s| s.parse().ok())
            .unwrap_or(1200),
    );

    // Every input, all listening at once, each tagged with its name.
    let (tx, rx) = mpsc::channel::<(String, Vec<u8>)>();
    let mut probe = MidiInput::new("megafm-probe-list").expect("MidiInput");
    probe.ignore(Ignore::None);
    let in_ports = probe.ports();
    let mut _conns = Vec::new();
    let offline = megafm_ctl::midi_in::offline_ids();
    println!("inputs ({}):", in_ports.len());
    for p in &in_ports {
        let name = probe.port_name(p).unwrap_or_else(|_| "?".into());
        // CoreMIDI keeps unplugged interfaces listed; say so.
        println!("  {name}{}", if offline.contains(&p.id()) { "   (offline - unplugged)" } else { "" });
        let mut input = MidiInput::new("megafm-probe").expect("MidiInput");
        input.ignore(Ignore::None);
        let tx = tx.clone();
        let n = name.clone();
        match input.connect(p, "probe", move |_, b, _| { let _ = tx.send((n.clone(), b.to_vec())); }, ()) {
            Ok(c) => _conns.push(c),
            Err(e) => println!("    (cannot open: {e})"),
        }
    }
    drop(tx);

    let outs = MidiOutput::new("megafm-probe-out").expect("MidiOutput");
    let out_ports = outs.ports();
    println!("\noutputs ({}):", out_ports.len());
    for p in &out_ports {
        println!("  {}", outs.port_name(p).unwrap_or_else(|_| "?".into()));
    }

    // `--listen <seconds>`: print everything the unit sends while the user
    // works the panel. The last CC seen is what the firmware's echo filter
    // (midi.cpp handleControlChange, lastSentCC) will now refuse.
    if let Some(window) = listen {
        println!("\nlistening {}s — work the panel now", window.as_secs());
        let mut decoders: std::collections::HashMap<String, nrpn::Decoder> = Default::default();
        let mut last_cc: Option<(String, u8, u8, u8)> = None;
        let end = Instant::now() + window;
        while let Ok((from, msg)) = rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
            let st = msg.first().copied().unwrap_or(0);
            if st & 0xF0 == 0xB0 && msg.len() == 3 {
                let (cc, v) = (msg[1], msg[2]);
                last_cc = Some((from.clone(), (st & 0x0F) + 1, cc, v));
                let dec = decoders.entry(from.clone()).or_default();
                match dec.feed(cc, v) {
                    Some((n, value)) => println!("  {from}  ch {}  CC {cc:>3} = {v:<3}  => NRPN {n} = {value}", (st & 0x0F) + 1),
                    None => println!("  {from}  ch {}  CC {cc:>3} = {v}", (st & 0x0F) + 1),
                }
            } else if st == 0xF0 {
                println!("  {from}  SysEx {} bytes", msg.len());
            } else if st != 0xF8 && st != 0xFE {
                println!("  {from}  {:02X?}", &msg[..msg.len().min(8)]);
            }
        }
        // Does this long-lived process still see the current port list after
        // the window? CoreMIDI delivers setup changes through the run loop of
        // the thread that created the client; a thread that never runs one
        // keeps a stale list. `--pump` runs the loop briefly before re-listing.
        if args.iter().any(|a| a == "--pump") {
            #[cfg(target_os = "macos")]
            {
                use core_foundation::runloop::{kCFRunLoopDefaultMode, CFRunLoop};
                CFRunLoop::run_in_mode(unsafe { kCFRunLoopDefaultMode }, Duration::from_millis(50), false);
            }
            println!("(pumped the run loop)");
        }
        let again = MidiInput::new("megafm-probe-relist").expect("MidiInput");
        println!("inputs now: {} (was {})", again.ports().len(), in_ports.len());
        match last_cc {
            Some((from, ch, cc, v)) => println!(
                "last CC on {from}: ch {ch} CC {cc} = {v}  -> echo filter now refuses (CC {cc}, {v}); NRPN low 7 bits {v} is poisoned{}",
                if cc == 38 { "" } else { " (last CC was not 38 — NRPN sends unaffected)" }
            ),
            None => println!("nothing received."),
        }
        if pokes.is_empty() && ccs.is_empty() && reads.is_empty() {
            return;
        }
    }

    if !pokes.is_empty() || !ccs.is_empty() || !reads.is_empty() || links {
        let out_name = only_out.expect("--poke needs --out");
        let ch = *channels.first().expect("--poke needs --ch");
        let port = out_ports
            .iter()
            .find(|p| outs.port_name(p).as_deref().ok() == Some(out_name.as_str()))
            .expect("no such output");
        let outs2 = MidiOutput::new("megafm-poke").expect("MidiOutput");
        let mut conn = outs2.connect(port, "poke").expect("connect");
        let read = |conn: &mut _, rx: &std::sync::mpsc::Receiver<(String, Vec<u8>)>| {
            while rx.try_recv().is_ok() {}
            for (cc, v) in nrpn::encode(megafm::NRPN_DUMP, 1) {
                MidiOutputConnection::send(conn, &[0xB0 | ch, cc, v]).expect("send");
            }
            let deadline = Instant::now() + wait;
            let mut got = None;
            while let Ok((_, msg)) = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                if dump::is_preset_dump(&msg) {
                    got = dump::parse(&msg).ok();
                    break;
                }
            }
            got
        };
        // The 4.1 CC path carries `raw >> 1`, so a CC of 0 is the only way to
        // ask for raw 0 or 1. Whether the firmware's CC handler has the same
        // non-zero guard as its NRPN handler is the question.
        // `--read <nrpn>`: one dump, print that parameter and the low 7 bits
        // the unit's echo filter would remember if the panel had just sent it.
        if !reads.is_empty() {
            let d = read(&mut conn, &rx);
            for n in &reads {
                match d.as_ref().and_then(|d| d.get(*n)) {
                    Some(v) => println!("read NRPN {n} = {v}  (low 7 bits {})", v & 0x7F),
                    None => println!("read NRPN {n}: no dump / not in dump"),
                }
            }
        }
        // `--links`: the three LFO link tables from one dump, by registry id.
        let show_links = |conn: &mut MidiOutputConnection, rx: &std::sync::mpsc::Receiver<(String, Vec<u8>)>| {
            match read(conn, rx) {
                Some(d) => {
                    for lfo in 0..3u8 {
                        let on: Vec<String> = d
                            .lfo_links(lfo)
                            .filter(|(_, linked)| *linked)
                            .map(|(pot, _)| registry::lfo_link_target(pot).map(str::to_string).unwrap_or_else(|| format!("pot{pot}")))
                            .collect();
                        println!("LFO{} links ({}): {}", lfo + 1, on.len(), if on.is_empty() { "-".into() } else { on.join(", ") });
                    }
                }
                None => println!("links: no dump"),
            }
        };
        if links {
            show_links(&mut conn, &rx);
        }
        for (cc, v) in &ccs {
            let nrpn = registry::patch()
                .iter()
                .find(|d| d.legacy_cc == Some(*cc))
                .map(|d| d.nrpn);
            let before = nrpn.and_then(|n| read(&mut conn, &rx).and_then(|d| d.get(n)));
            conn.send(&[0xB0 | ch, *cc, *v]).expect("send");
            std::thread::sleep(Duration::from_millis(60));
            let after = nrpn.and_then(|n| read(&mut conn, &rx).and_then(|d| d.get(n)));
            let target = (*v as u16) << 1;
            let verdict = match (before, after) {
                (Some(b), _) if b == target => "INCONCLUSIVE (already at target)",
                (_, Some(a)) if a == target => "APPLIED",
                (Some(b), Some(a)) if a == b => "ignored (unchanged)",
                (None, _) | (_, None) => "no dump",
                _ => "changed to something else",
            };
            println!(
                "cc  {cc} = {v} (nrpn {nrpn:?}, expects raw {target}): before {before:?} after {after:?}  {verdict}"
            );
        }
        for (n, v) in &pokes {
            let before = read(&mut conn, &rx).and_then(|d| d.get(*n));
            for (cc, val) in nrpn::encode(*n, *v) {
                conn.send(&[0xB0 | ch, cc, val]).expect("send");
            }
            std::thread::sleep(Duration::from_millis(60));
            let after = read(&mut conn, &rx).and_then(|d| d.get(*n));
            // `before == target` cannot tell an applied write from an
            // ignored one, so say so rather than claiming a pass.
            let target = v & 0xFF;
            let verdict = match (before, after) {
                (Some(b), _) if b == target => "INCONCLUSIVE (already at target)",
                (_, Some(a)) if a == target => "APPLIED",
                (Some(b), Some(a)) if a == b => "ignored (unchanged)",
                _ => "changed to something else",
            };
            println!(
                "poke NRPN {n} = {v} (byte {target}): before {before:?} after {after:?}  {verdict}"
            );
        }
        if links && !pokes.is_empty() {
            println!("after pokes:");
            show_links(&mut conn, &rx);
        }
        return;
    }

    println!("\nasking for a dump (NRPN {}) on each output:", megafm::NRPN_DUMP);
    let mut hits = Vec::new();
    for p in &out_ports {
        let name = outs.port_name(p).unwrap_or_else(|_| "?".into());
        if only_out.as_deref().is_some_and(|o| o != name) {
            continue;
        }
        let outs = MidiOutput::new("megafm-probe-out").expect("MidiOutput");
        let Ok(mut conn) = outs.connect(p, "probe") else {
            println!("  {name:<34} (cannot open)");
            continue;
        };
        for &ch in &channels {
          for &value in &values {
            while rx.try_recv().is_ok() {}
            for (cc, v) in nrpn::encode(megafm::NRPN_DUMP, value) {
                conn.send(&[0xB0 | ch, cc, v]).expect("MIDI send");
            }
            let deadline = Instant::now() + wait;
            loop {
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    break;
                }
                match rx.recv_timeout(left) {
                    Ok((from, msg)) if dump::is_preset_dump(&msg) => {
                        println!("  {name:<34} ch {:<3} val {value:<4} -> DUMP {} bytes on {from}", ch + 1, msg.len());
                        hits.push((name.clone(), ch + 1, value, from));
                        break;
                    }
                    Ok(_) => continue,
                    Err(_) => break,
                }
            }
          }
        }
    }

    println!();
    match hits.first() {
        Some((out, ch, value, inp)) => {
            println!("found it (request value {value}). run A02 with:");
            println!("  cargo run --example a02_verify -- --out \"{out}\" --in \"{inp}\" --ch {ch}");
        }
        None => println!(
            "no output/channel/value produced a dump — NRPN 10 does not answer on any route."
        ),
    }
}
