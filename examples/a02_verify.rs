//! **Run this with nothing else sending to the unit** — close the DAW, or at
//! least remove every modulator on the plugin. Two writers on one MIDI port
//! interleave their 4-CC NRPN transactions and the firmware's single receive
//! state machine then loses about every other one of ours: on 2026-10-17 a
//! Bitwig LFO left on OP1 MUL (12 tx/s) turned two full sweeps into
//! 102–138 NO-OPs with an alternating pass/fail pattern. The plugin's own
//! traffic is invisible from here (the unit does not echo), so this cannot
//! be detected automatically.
//!
//! A02 (SPEC §13) without ears: send each patch parameter's end points and
//! middle value, ask the unit for a `5C` dump after every send (NRPN 10),
//! and compare what came back against what the registry says should be
//! there. One row per value, a summary per parameter, and the list of ids
//! that can be flipped from `Verified::Documented` to `Verified::Ok`.
//!
//! The unit's state is read once at the start and written back at the end
//! (A07: "逾時或不完整不破壞既有狀態"), and also saved next to the cwd as
//! `a02-baseline-<unix time>.syx`.
//!
//! ```text
//! cargo run --example a02_verify -- --out "USB MIDI Device Port 1" --in "USB MIDI Device Port 1"
//! cargo run --example a02_verify -- --out "MEGAfm-sim IN" --in "MEGAfm-sim OUT"   # Linux, against the sim
//!
//! --ch <1-16>       master channel (default 1)
//! --only <id>       restrict to one parameter (repeatable)
//! --values a,b,c    plain values to try instead of min,mid,max
//! --wait-ms <n>     dump timeout (default 2000)
//! --no-restore      leave the unit in the last state sent
//! --restore <file>  replay a saved baseline dump onto the unit and exit
//! ```
//!
//! Verdicts per value: `exact` (dump raw == sent raw), `quantised` (raw
//! differs but decodes to the same plain value — the firmware stores a
//! transform, e.g. volume loses bit 0), `NO-OP` (the unit kept the value it
//! had — firmware 5.0 refuses some values, measured 2026-09-09: 0, and
//! possibly whatever shares the low 7 bits of the panel's last send),
//! `MISMATCH`, `absent`, `timeout`.
//!
//! Before every value the unit is first moved to a *different* value of the
//! same parameter, so that "unchanged" is distinguishable from "landed on
//! the value it already had".

use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use midir::{Ignore, MidiInput, MidiOutput, MidiOutputConnection};

use megafm_ctl::dump::{self, Dump};
use megafm_ctl::nrpn::{self, megafm};
use megafm_ctl::registry::{self, ParamDef, Verified};

struct Opts {
    out: String,
    inp: String,
    channel: u8,
    only: Vec<String>,
    values: Option<Vec<i32>>,
    wait: Duration,
    restore: bool,
    /// Replay a saved dump onto the unit and exit.
    restore_file: Option<String>,
}

fn parse_args() -> Opts {
    let mut o = Opts {
        out: String::new(),
        inp: String::new(),
        channel: 0,
        only: vec![],
        values: None,
        wait: Duration::from_millis(2000),
        restore: true,
        restore_file: None,
    };
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        let mut val = || it.next().unwrap_or_else(|| usage(&format!("{a} needs a value")));
        match a.as_str() {
            "--out" => o.out = val(),
            "--in" => o.inp = val(),
            "--ch" => o.channel = (val().parse::<u8>().unwrap_or(1).clamp(1, 16) - 1) & 0x0F,
            "--only" => o.only.push(val()),
            "--values" => {
                o.values = Some(val().split(',').filter_map(|v| v.trim().parse().ok()).collect())
            }
            "--wait-ms" => o.wait = Duration::from_millis(val().parse().unwrap_or(2000)),
            "--no-restore" => o.restore = false,
            "--restore" => o.restore_file = Some(val()),
            _ => usage(&format!("unknown argument {a}")),
        }
    }
    if o.out.is_empty() || o.inp.is_empty() {
        usage("--out and --in are required");
    }
    o
}

fn usage(msg: &str) -> ! {
    eprintln!("a02_verify: {msg}\n\n--out <port substring> --in <port substring> [--ch 1] [--only id]* [--values a,b,c] [--wait-ms 2000] [--no-restore] [--restore <baseline.syx>]");
    std::process::exit(2);
}

fn pick<T>(names: &[(T, String)], want: &str, dir: &str) -> usize {
    let w = want.to_lowercase();
    let hits: Vec<usize> = names
        .iter()
        .enumerate()
        .filter(|(_, (_, n))| n.to_lowercase().contains(&w))
        .map(|(i, _)| i)
        .collect();
    match hits.as_slice() {
        [i] => *i,
        [] => {
            eprintln!("no MIDI {dir} port matches {want:?}. Available:");
            for (_, n) in names {
                eprintln!("  {n}");
            }
            std::process::exit(1);
        }
        many => {
            eprintln!("{want:?} matches several MIDI {dir} ports, be more specific:");
            for i in many {
                eprintln!("  {}", names[*i].1);
            }
            std::process::exit(1);
        }
    }
}

/// Reassembles SysEx that a backend delivers in pieces and forwards every
/// complete message.
fn spawn_input(inp: &str) -> (Receiver<Vec<u8>>, midir::MidiInputConnection<()>) {
    let mut input = MidiInput::new("a02_verify").expect("system MIDI");
    input.ignore(Ignore::None);
    let ports = input.ports();
    let names: Vec<(midir::MidiInputPort, String)> = ports
        .into_iter()
        .map(|p| {
            let n = input.port_name(&p).unwrap_or_default();
            (p, n)
        })
        .collect();
    let i = pick(&names, inp, "in");
    eprintln!("in : {}", names[i].1);
    let (tx, rx) = mpsc::channel();
    let mut pending: Vec<u8> = Vec::new();
    let conn = input
        .connect(
            &names[i].0,
            "a02_verify in",
            move |_, bytes, _| {
                if !pending.is_empty() || bytes.first() == Some(&0xF0) {
                    pending.extend_from_slice(bytes);
                    if pending.last() == Some(&0xF7) {
                        let _ = tx.send(std::mem::take(&mut pending));
                    }
                } else {
                    let _ = tx.send(bytes.to_vec());
                }
            },
            (),
        )
        .expect("open MIDI in");
    (rx, conn)
}

fn open_output(out: &str) -> MidiOutputConnection {
    let output = MidiOutput::new("a02_verify").expect("system MIDI");
    let ports = output.ports();
    let names: Vec<(midir::MidiOutputPort, String)> = ports
        .into_iter()
        .map(|p| {
            let n = output.port_name(&p).unwrap_or_default();
            (p, n)
        })
        .collect();
    let i = pick(&names, out, "out");
    eprintln!("out: {}", names[i].1);
    output.connect(&names[i].0, "a02_verify out").expect("open MIDI out")
}

fn send_nrpn(out: &mut MidiOutputConnection, ch: u8, n: u16, v: u16) {
    let st = 0xB0 | ch;
    for (cc, val) in nrpn::encode(n, v) {
        out.send(&[st, cc, val]).expect("MIDI send");
    }
}

/// Drain stale input, ask for a dump, wait for the first message that parses.
///
/// The request value must be non-zero: measured on the unit 2026-09-09,
/// `NRPN 10 = 0` produces nothing at all while 1, 64 and 127 each return the
/// 893-byte dump. Reading the firmware source had suggested the number alone
/// was the trigger, which cost an evening of chasing cables and channels.
fn request_dump(out: &mut MidiOutputConnection, ch: u8, rx: &Receiver<Vec<u8>>, wait: Duration) -> Result<Dump, String> {
    while rx.try_recv().is_ok() {}
    send_nrpn(out, ch, megafm::NRPN_DUMP, 1);
    let deadline = Instant::now() + wait;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err("timeout".into());
        }
        match rx.recv_timeout(left) {
            Ok(msg) if dump::is_preset_dump(&msg) => {
                return dump::parse(&msg).map_err(|e| format!("bad dump ({} bytes): {e}", msg.len()));
            }
            Ok(_) => continue,
            Err(_) => return Err("timeout".into()),
        }
    }
}

/// Put `target` on the unit and prove it with a dump. Slots the echo filter
/// refuses (data LSB equal to the panel's last) are retried over the legacy
/// CC where one exists; what is still off afterwards is returned with its
/// low 7 bits, which is the LSB the unit is refusing right now. The
/// 2026-09-10 run showed a blind "send 74 and hope" leaving 44 slots wrong.
fn restore(
    out: &mut MidiOutputConnection,
    ch: u8,
    rx: &Receiver<Vec<u8>>,
    wait: Duration,
    target: &[Option<u8>; registry::PATCH_LEN],
) -> Result<Vec<(&'static str, u8, u8)>, String> {
    let defs = registry::patch();
    for (slot, def) in defs.iter().enumerate() {
        if let Some(raw) = target[slot] {
            send_nrpn(out, ch, def.nrpn, raw as u16);
            std::thread::sleep(Duration::from_millis(8));
        }
    }
    std::thread::sleep(Duration::from_millis(150));
    let mut now = request_dump(out, ch, rx, wait)?.patch();
    let off: Vec<usize> = (0..defs.len())
        .filter(|&i| target[i].is_some() && now[i] != target[i])
        .collect();
    if !off.is_empty() {
        let st = 0xB0 | ch;
        for &i in &off {
            if let (Some(raw), Some(cc)) = (target[i], defs[i].legacy_cc) {
                if cc == nrpn::CC_DATA_LSB {
                    out.send(&[st, nrpn::CC_NRPN_MSB, 0x7F]).expect("MIDI send");
                }
                out.send(&[st, cc, raw >> 1]).expect("MIDI send");
                std::thread::sleep(Duration::from_millis(8));
            }
        }
        std::thread::sleep(Duration::from_millis(150));
        now = request_dump(out, ch, rx, wait)?.patch();
    }
    Ok((0..defs.len())
        .filter(|&i| target[i].is_some() && now[i] != target[i])
        .map(|i| (defs[i].id, target[i].unwrap(), now[i].unwrap_or(0)))
        .collect())
}

/// One tried value: `(plain, sent raw, dump value, verdict)`.
type Row = (i32, u8, Option<u16>, Verdict);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Verdict {
    Exact,
    Quantised,
    /// The dump still shows the value from before the send.
    NoOp,
    Mismatch,
    Absent,
    Timeout,
}

impl Verdict {
    fn ok(self) -> bool {
        matches!(self, Verdict::Exact | Verdict::Quantised)
    }
    fn label(self) -> &'static str {
        match self {
            Verdict::Exact => "exact",
            Verdict::Quantised => "quantised",
            Verdict::NoOp => "NO-OP",
            Verdict::Mismatch => "MISMATCH",
            Verdict::Absent => "absent",
            Verdict::Timeout => "timeout",
        }
    }
}

/// A raw value of the same parameter that differs from `raw` and is not 0
/// (0 is the one value known to be refused).
fn away_from(def: &ParamDef, raw: u8) -> u8 {
    let hi = def.to_raw(def.max_plain());
    if raw != hi {
        hi
    } else {
        def.to_raw((def.max_plain() / 2).max(1))
    }
}

fn values_for(def: &ParamDef, override_: &Option<Vec<i32>>) -> Vec<i32> {
    let max = def.max_plain();
    let mut v = match override_ {
        Some(v) => v.clone(),
        None => vec![0, max / 2, max],
    };
    v.retain(|x| (0..=max).contains(x));
    v.dedup();
    v
}

fn main() {
    let o = parse_args();
    let (rx, _in_conn) = spawn_input(&o.inp);
    let mut out = open_output(&o.out);
    let ch = o.channel;

    // `--restore <file>`: put a saved dump back and report what stuck.
    if let Some(path) = &o.restore_file {
        let bytes = std::fs::read(path).unwrap_or_else(|e| usage(&format!("{path}: {e}")));
        let saved = dump::parse(&bytes).unwrap_or_else(|e| usage(&format!("{path}: bad dump: {e}")));
        match restore(&mut out, ch, &rx, o.wait, &saved.patch()) {
            Ok(left) if left.is_empty() => println!("restored {path}: all slots match"),
            Ok(left) => {
                println!("restored {path}: {} slots still off (unit refuses data LSB {}?)", left.len(), left[0].1 & 0x7F);
                for (id, want, got) in &left {
                    println!("  {id}: want {want} unit has {got}");
                }
                println!("move a panel knob (so the refused LSB changes) and run --restore again");
            }
            Err(e) => println!("restore: could not re-read: {e}"),
        }
        return;
    }

    // Baseline: what the unit holds now.
    let baseline = match request_dump(&mut out, ch, &rx, o.wait) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("no baseline dump: {e}. Is MIDI Thru off and the unit on channel {}? (`cargo run --example midi_probe` finds the route)", ch + 1);
            std::process::exit(1);
        }
    };
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let path = format!("a02-baseline-{stamp}.syx");
    if let Err(e) = std::fs::write(&path, dump::encode(&baseline)) {
        eprintln!("could not save baseline to {path}: {e}");
    } else {
        eprintln!("baseline: {} entries, {} arp steps, saved to {path}", baseline.entries.len(), baseline.arp.len());
    }
    let base_patch = baseline.patch();

    let defs: Vec<&ParamDef> = registry::patch()
        .iter()
        .filter(|d| o.only.is_empty() || o.only.iter().any(|id| id == d.id))
        .collect();
    if defs.is_empty() {
        usage("--only matched no registry id");
    }

    let mut all_ok: Vec<&str> = vec![];
    let mut failed: Vec<(&str, Vec<Row>)> = vec![];
    let t0 = Instant::now();
    println!("{:<22} {:>5} {:>4} {:>4}  verdict", "id", "plain", "sent", "dump");
    for def in &defs {
        let mut rows: Vec<Row> = vec![];
        let mut ok = true;
        // What the unit holds for this parameter right now.
        let mut prev: Option<u16> = baseline.get(def.nrpn);
        for plain in values_for(def, &o.values) {
            let raw = def.to_raw(plain);
            // Park the parameter somewhere else first, so "unchanged" means
            // "refused" and not "already there".
            if prev == Some(raw as u16) || prev.is_none() {
                let away = away_from(def, raw);
                send_nrpn(&mut out, ch, def.nrpn, away as u16);
                std::thread::sleep(Duration::from_millis(150));
                if let Ok(d) = request_dump(&mut out, ch, &rx, o.wait) {
                    prev = d.get(def.nrpn);
                }
            }
            send_nrpn(&mut out, ch, def.nrpn, raw as u16);
            std::thread::sleep(Duration::from_millis(150));
            let (got, verdict) = match request_dump(&mut out, ch, &rx, o.wait) {
                Err(_) => (None, Verdict::Timeout),
                Ok(d) => match d.get(def.nrpn) {
                    None => (None, Verdict::Absent),
                    Some(v) => {
                        let verdict = if v == raw as u16 {
                            Verdict::Exact
                        } else if u8::try_from(v).map(|b| def.from_raw(b) == plain).unwrap_or(false) {
                            Verdict::Quantised
                        } else if Some(v) == prev {
                            Verdict::NoOp
                        } else {
                            Verdict::Mismatch
                        };
                        prev = Some(v);
                        (Some(v), verdict)
                    }
                },
            };
            ok &= verdict.ok();
            let got_txt = got.map(|v| v.to_string()).unwrap_or_else(|| "-".into());
            println!("{:<22} {:>5} {:>4} {:>4}  {}", def.id, plain, raw, got_txt, verdict.label());
            rows.push((plain, raw, got, verdict));
        }
        if ok {
            all_ok.push(def.id);
        } else {
            failed.push((def.id, rows));
        }
    }
    let elapsed = t0.elapsed();

    if o.restore {
        match restore(&mut out, ch, &rx, o.wait, &base_patch) {
            Ok(left) if left.is_empty() => eprintln!("restored: all {} slots match the baseline dump", base_patch.len()),
            Ok(left) => {
                eprintln!("restored with {} slots still off (unit refuses data LSB {}?):", left.len(), left[0].1 & 0x7F);
                for (id, want, got) in &left {
                    eprintln!("  {id}: want {want} unit has {got}");
                }
                eprintln!("move a panel knob and rerun with --restore <the baseline file>");
            }
            Err(e) => eprintln!("restore: could not re-read: {e}"),
        }
    }

    println!();
    println!(
        "{} of {} parameters pass on every value ({:.1} s)",
        all_ok.len(),
        defs.len(),
        elapsed.as_secs_f32()
    );
    let flip: Vec<&str> = all_ok
        .iter()
        .copied()
        .filter(|id| registry::def(id).verified == Verified::Documented)
        .collect();
    if !flip.is_empty() {
        println!("flip to Verified::Ok in registry.rs: {}", flip.join(", "));
    }
    let refused: Vec<String> = failed
        .iter()
        .flat_map(|(id, rows)| {
            rows.iter()
                .filter(|r| r.3 == Verdict::NoOp)
                .map(move |r| format!("{id}={}", r.1))
        })
        .collect();
    if !refused.is_empty() {
        println!("values the unit refused (NO-OP, raw): {}", refused.join(", "));
    }
    if !failed.is_empty() {
        println!("not verified:");
        for (id, rows) in &failed {
            let bad: Vec<String> = rows
                .iter()
                .filter(|r| !r.3.ok())
                .map(|(p, s, g, v)| format!("plain {p} sent {s} dump {} {}", g.map(|x| x.to_string()).unwrap_or("-".into()), v.label()))
                .collect();
            println!("  {id}: {}", bad.join("; "));
        }
        std::process::exit(1);
    }
}
