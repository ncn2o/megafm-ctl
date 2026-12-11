//! Stand-in for the MEGAfm when the hardware is not on the desk.
//!
//! Creates two virtual MIDI ports (ALSA seq on Linux, CoreMIDI on macOS)
//! that Bitwig and the plugin can see:
//!
//! * `MEGAfm-sim IN`  — connect Bitwig's HW Instrument MIDI OUT here; every
//!   byte received is printed, NRPN transactions are decoded.
//! * `MEGAfm-sim OUT` — pick this as the plugin's `MIDI In Port`; typing
//!   commands below sends on it, the way the hardware's panel would.
//!
//! Commands on stdin (all on the master channel):
//!
//! ```text
//! mul <0-255>        send NRPN 2001 (firmware 5.0 panel move)
//! cc <cc> <0-127>    send a raw CC (e.g. `cc 27 64` = legacy OP1 MUL)
//! nrpn <n> <v>       send any NRPN
//! dump               send a SysEx 5C preset dump of the sim's current state
//! set <id> <raw>     set a patch parameter by registry id (e.g. `set algorithm 160`)
//! show               print the 74 patch slots
//! links              print the three LFO link tables
//! link <1-3> <id> on|off   link/unlink locally, like holding an LFO button
//!                    and moving a pot (the panel sends no MIDI for it)
//! echo on|off        echo received NRPN back like the firmware (default off)
//! ch <1-16>          master channel (default 1)
//! q                  quit
//! ```
//!
//! The sim keeps a 74-slot patch (registry defaults at start). Every NRPN it
//! receives for a patch parameter is stored, and NRPN 10 answers with a real
//! `5C` dump built from that state through `ym2612_core::dump::encode`, so
//! `a02_verify` can be exercised end to end without the hardware.
//!
//! It also keeps the firmware's `linked[3][51]` table: `NRPN 1000+lfo =
//! pot * 2 + linked` sets one entry (v5.0 `nrpn.cpp`; pots ≥ 51 ignored),
//! and the dump's three link sections are built from it.
//!
//! `MEGAFM_SIM_REFUSE_LSB=<0-127>` makes the sim drop any NRPN whose data
//! LSB equals that value, the way firmware 5.0 does for the panel's last
//! sent LSB (measured 2026-09-09) — for exercising `a02_verify`'s NO-OP
//! verdict and the plugin's CC fallback offline.
//!
//! Run with `cargo run --example megafm_sim`.

use std::io::{self, BufRead, Write};
use std::sync::{Arc, Mutex};

use midir::os::unix::{VirtualInput, VirtualOutput};
use midir::{Ignore, MidiInput, MidiOutput, MidiOutputConnection};

use megafm_ctl::dump::{self, Dump, NRPN_LFO_LINK};
use megafm_ctl::nrpn::{self, megafm};
use megafm_ctl::registry::{self, PATCH_LEN};

struct Shared {
    out: MidiOutputConnection,
    channel: u8,
    echo: bool,
    /// Patch state as 8-bit wire values, registry slot order.
    patch: [u8; PATCH_LEN],
    /// `linked[lfo][pot]`, the firmware's LFO link table (RAM only).
    linked: [[bool; 51]; 3],
    /// NRPN data LSB the sim refuses (firmware 5.0 behaviour), if any.
    refuse_lsb: Option<u16>,
}

fn default_patch() -> [u8; PATCH_LEN] {
    let mut p = [0u8; PATCH_LEN];
    for (slot, def) in registry::patch().iter().enumerate() {
        p[slot] = def.to_raw(def.default as i32);
    }
    p
}

fn send_nrpn(sh: &mut Shared, n: u16, v: u16) {
    let st = 0xB0 | (sh.channel & 0x0F);
    for (cc, val) in nrpn::encode(n, v) {
        let _ = sh.out.send(&[st, cc, val]);
    }
    println!("→ NRPN {n} = {v}");
}

fn main() {
    let input = {
        let mut i = MidiInput::new("MEGAfm-sim").expect("system MIDI");
        i.ignore(Ignore::None);
        i
    };
    let output = MidiOutput::new("MEGAfm-sim").expect("system MIDI");
    let out = output
        .create_virtual("MEGAfm-sim OUT")
        .expect("virtual out");
    let shared = Arc::new(Mutex::new(Shared {
        out,
        channel: 0,
        echo: false,
        patch: default_patch(),
        linked: [[false; 51]; 3],
        refuse_lsb: std::env::var("MEGAFM_SIM_REFUSE_LSB").ok().and_then(|v| v.parse().ok()),
    }));

    let rx_shared = shared.clone();
    let mut decoder = nrpn::Decoder::new();
    let _conn = input
        .create_virtual(
            "MEGAfm-sim IN",
            move |ts, bytes, _| {
                let hex: Vec<String> = bytes.iter().map(|b| format!("{b:02X}")).collect();
                let mut note = String::new();
                if bytes.len() == 3 && bytes[0] & 0xF0 == 0xB0 {
                    let ch = (bytes[0] & 0x0F) + 1;
                    note = format!(" ch{ch} CC{} = {}", bytes[1], bytes[2]);
                    if let Some((n, v)) = decoder.feed(bytes[1], bytes[2]) {
                        note += &format!("  ⇒ NRPN {n} = {v}");
                        if n == megafm::NRPN_OP1_MUL {
                            let reg = megafm::mul_register(v as u8);
                            note += &format!(
                                "  [OP1 MUL raw {v} → reg {reg} = x{}]",
                                megafm::mul_factor(reg)
                            );
                        }
                        let mut sh = rx_shared.lock().unwrap();
                        if sh.refuse_lsb == Some(v & 0x7F) {
                            note += "  (refused: data LSB matches MEGAFM_SIM_REFUSE_LSB)";
                        } else if n == megafm::NRPN_DUMP {
                            note += "  (dump requested → sending 5C)";
                            send_dump(&mut sh);
                        } else if (NRPN_LFO_LINK..NRPN_LFO_LINK + 3).contains(&n) {
                            let (lfo, pot, on) = ((n - NRPN_LFO_LINK) as usize, (v >> 1) as usize, v & 1 == 1);
                            if pot < 51 {
                                sh.linked[lfo][pot] = on;
                                let target = registry::lfo_link_target(pot as u8).unwrap_or("(no target)");
                                note += &format!("  [LFO{} {} {target}]", lfo + 1, if on { "→" } else { "-/->" });
                            }
                        } else {
                            if let Some(slot) = registry::patch().iter().position(|d| d.nrpn == n) {
                                sh.patch[slot] = (v & 0xFF) as u8;
                            }
                            if sh.echo {
                                send_nrpn(&mut sh, n, v);
                            }
                        }
                    } else if let Some(slot) = registry::patch().iter().position(|d| d.legacy_cc == Some(bytes[1])) {
                        let raw = bytes[2] << 1;
                        note += &format!("  [legacy CC → {} raw {raw}]", registry::patch()[slot].id);
                        rx_shared.lock().unwrap().patch[slot] = raw;
                    }
                } else if bytes.len() == 3 && matches!(bytes[0] & 0xF0, 0x90 | 0x80) {
                    let kind = if bytes[0] & 0xF0 == 0x90 && bytes[2] > 0 { "NoteOn" } else { "NoteOff" };
                    note = format!(" ch{} {kind} {} vel {}", (bytes[0] & 0x0F) + 1, bytes[1], bytes[2]);
                }
                println!("← {ts:>12} [{}]{note}", hex.join(" "));
                let _ = io::stdout().flush();
            },
            (),
        )
        .expect("virtual in");

    println!("MEGAfm-sim up. Ports: 'MEGAfm-sim IN' (Bitwig HW Instrument → here), 'MEGAfm-sim OUT' (→ plugin MIDI In Port).");
    println!("Commands: mul <0-255> | cc <n> <v> | nrpn <n> <v> | dump | set <id> <raw> | show | links | link <1-3> <id> on|off | echo on|off | ch <1-16> | q");

    let stdin = io::stdin();
    for line in stdin.lock().lines() {
        let line = line.unwrap_or_default();
        let t: Vec<&str> = line.split_whitespace().collect();
        let mut sh = shared.lock().unwrap();
        match t.as_slice() {
            ["q"] | ["quit"] => break,
            ["mul", v] => {
                if let Ok(v) = v.parse::<u16>() {
                    send_nrpn(&mut sh, megafm::NRPN_OP1_MUL, v.min(255));
                }
            }
            ["nrpn", n, v] => {
                if let (Ok(n), Ok(v)) = (n.parse::<u16>(), v.parse::<u16>()) {
                    send_nrpn(&mut sh, n, v);
                }
            }
            ["cc", c, v] => {
                if let (Ok(c), Ok(v)) = (c.parse::<u8>(), v.parse::<u8>()) {
                    let st = 0xB0 | sh.channel;
                    let _ = sh.out.send(&[st, c & 0x7F, v & 0x7F]);
                    println!("→ CC{c} = {v}");
                }
            }
            ["dump"] => send_dump(&mut sh),
            ["set", id, raw] => match (registry::slot_of(id), raw.parse::<u8>()) {
                (Some(slot), Ok(raw)) => {
                    sh.patch[slot] = raw;
                    println!("{id} = {raw}");
                }
                _ => println!("? unknown id or raw not 0-255"),
            },
            ["show"] => {
                for (slot, def) in registry::patch().iter().enumerate() {
                    let raw = sh.patch[slot];
                    println!("{:>22}  nrpn {:>4}  raw {:>3}  plain {:>3}", def.id, def.nrpn, raw, def.from_raw(raw));
                }
            }
            ["links"] => {
                for lfo in 0..3 {
                    let ids: Vec<&str> = registry::LFO_LINK_POTS
                        .iter()
                        .filter(|(p, _)| sh.linked[lfo][*p as usize])
                        .map(|(_, id)| *id)
                        .collect();
                    println!("LFO{} → {}", lfo + 1, if ids.is_empty() { "(none)".to_string() } else { ids.join(", ") });
                }
            }
            ["link", lfo, id, on] => match (lfo.parse::<usize>(), registry::lfo_link_pot(id), *on) {
                (Ok(l @ 1..=3), Some(pot), "on" | "off") => {
                    sh.linked[l - 1][pot as usize] = *on == "on";
                    println!("LFO{l} {id} {on} (send `dump` to report it)");
                }
                _ => println!("? link <1-3> <linkable id> on|off"),
            },
            ["echo", on] => {
                sh.echo = *on == "on";
                println!("echo {}", if sh.echo { "on" } else { "off" });
            }
            ["ch", c] => {
                if let Ok(c) = c.parse::<u8>() {
                    sh.channel = (c.clamp(1, 16) - 1) & 0x0F;
                    println!("channel {}", sh.channel + 1);
                }
            }
            [] => {}
            _ => println!("?"),
        }
    }
}

/// A `5C` dump of the sim's state, laid out like the firmware's
/// `dumpPresetAsSysEx()`: a one-step arp, the 12 device settings at their
/// defaults, the 74 patch slots, and the LFO link table (45 rows per LFO,
/// pot order, `(pot << 1) | linked`).
fn send_dump(sh: &mut Shared) {
    let mut d = Dump {
        arp: vec![0],
        entries: Vec::with_capacity(221),
    };
    for def in registry::EXCLUDED.iter() {
        if matches!(def.nrpn, 11 | 112..=114 | 200..=207) {
            d.entries.push((def.nrpn, def.default as u16));
        }
    }
    for (slot, def) in registry::patch().iter().enumerate() {
        d.entries.push((def.nrpn, sh.patch[slot] as u16));
    }
    for lfo in 0..3u16 {
        for (pot, _) in registry::LFO_LINK_POTS.iter() {
            let on = sh.linked[lfo as usize][*pot as usize] as u16;
            d.entries.push((NRPN_LFO_LINK + lfo, (*pot as u16) << 1 | on));
        }
    }
    let msg = dump::encode(&d);
    let _ = sh.out.send(&msg);
    println!("→ SysEx 5C dump ({} bytes, {} entries)", msg.len(), d.entries.len());
}
