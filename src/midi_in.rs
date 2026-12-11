//! System MIDI IN through `midir` (SPEC §5.2), P0 shape.
//!
//! Thread picture:
//!
//! ```text
//! midir callback thread ──log every message──▶ p0.log
//!          │ push RxMsg (Mutex<Producer>, never contended by the audio thread)
//!          ▼
//!     rtrb SPSC queue ──pop──▶ process()  (lock-free, allocation-free)
//! ```
//!
//! Everything in this module runs on non-audio threads: the nih-plug
//! background thread owns `MidiIn` and opens/closes ports; midir's own thread
//! runs the callback.

use std::sync::atomic::{AtomicI32, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use midir::{Ignore, MidiInput, MidiInputConnection};
use rtrb::Producer;

use crate::dump;
use crate::nrpn::{self, megafm};
use crate::port_lock::{Owner, PortLock};
use crate::registry;
use crate::shared::Shared;

/// One received short message. SysEx is logged on the callback thread and
/// pushed as a marker with `len == 0` so the audio thread still sees traffic.
#[derive(Clone, Copy, Debug)]
pub struct RxMsg {
    pub ts_us: u64,
    pub len: u8,
    pub bytes: [u8; 3],
}

/// Receive-side counters shared between the midir callback, `process()` and
/// the GUI (P1: diagnostics only, nothing is applied).
#[derive(Default)]
pub struct Counters {
    /// Messages received by the midir callback.
    pub rx: AtomicU64,
    /// Messages popped by `process()`.
    pub drained: AtomicU64,
    /// Pushes that failed because the queue was full.
    pub dropped: AtomicU64,
    /// Complete NRPN transactions decoded on the callback thread.
    pub rx_nrpn: AtomicU64,
    /// Last complete NRPN decoded by `process()`: `(nrpn << 16) | value`, 0 = none.
    pub last_nrpn: AtomicU32,
    /// 1 while a port is open, 0 otherwise.
    pub port_open: AtomicI32,
    /// Connection status for the GUI: see `PortStatus`.
    pub port_status: AtomicI32,
}

/// `Counters::port_status` values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PortStatus {
    /// No port chosen.
    None = 0,
    Open = 1,
    /// Chosen port is not present right now; polling for it.
    Missing = 2,
    /// Present but could not be opened.
    Failed = 3,
    /// Another Controller instance (this or another process) receives on it.
    InUse = 4,
}

impl PortStatus {
    pub fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::Open,
            2 => Self::Missing,
            3 => Self::Failed,
            4 => Self::InUse,
            _ => Self::None,
        }
    }
}

impl Counters {
    pub fn new() -> Self {
        Self::default()
    }
}

pub struct MidiIn {
    conn: Option<MidiInputConnection<CallbackState>>,
    producer: Arc<Mutex<Producer<RxMsg>>>,
    counters: Arc<Counters>,
    shared: Arc<Shared>,
    /// midir id of the open port, for the hotplug poll.
    open_id: Option<String>,
    /// Last "not present" name logged, so the poll does not spam the log.
    missing_logged: Option<String>,
    /// This instance's identity for the per-port lock (SPEC §5.2.3).
    owner: Owner,
    /// Held while a port is open; released on close.
    lock: Option<PortLock>,
}

struct CallbackState {
    producer: Arc<Mutex<Producer<RxMsg>>>,
    counters: Arc<Counters>,
    shared: Arc<Shared>,
    decoder: nrpn::Decoder,
    /// SysEx being reassembled (CoreMIDI may deliver a dump in pieces).
    sysex: Vec<u8>,
    warned_full: bool,
}

impl MidiIn {
    pub fn new(producer: Producer<RxMsg>, counters: Arc<Counters>, shared: Arc<Shared>) -> Self {
        Self {
            conn: None,
            producer: Arc::new(Mutex::new(producer)),
            counters,
            shared,
            open_id: None,
            missing_logged: None,
            owner: Owner::new(),
            lock: None,
        }
    }

    pub fn is_open(&self) -> bool {
        self.conn.is_some()
    }

    /// Open the preferred port: by midir id first, then by exact name
    /// (SPEC §5.2.1: never by list index, never guessed). Returns the
    /// resulting status.
    pub fn open_pref(&mut self, id: &str, name: &str) -> PortStatus {
        self.close();
        if id.is_empty() && name.is_empty() {
            self.counters.port_status.store(PortStatus::None as i32, Ordering::Relaxed);
            return PortStatus::None;
        }
        let ports = Self::list();
        let Some((pid, pname)) = match_port(&ports, id, name).map(|i| &ports[i]) else {
            if self.missing_logged.as_deref() != Some(name) {
                self.missing_logged = Some(name.to_string());
                crate::ctl_log!("midir: preferred port {name:?} (id {id:?}) not present; {} ports listed", ports.len());
            }
            self.counters.port_status.store(PortStatus::Missing as i32, Ordering::Relaxed);
            return PortStatus::Missing;
        };
        let status = self.open_by_id(pid, pname);
        self.counters.port_status.store(status as i32, Ordering::Relaxed);
        if status == PortStatus::Open {
            self.missing_logged = None;
        }
        status
    }

    /// Hotplug poll (background thread, every couple of seconds): reopen a
    /// missing preferred port, drop a connection whose port vanished.
    pub fn poll(&mut self, id: &str, name: &str) {
        let ports = Self::list();
        if let Ok(mut p) = self.shared.ports.lock() {
            if *p != ports {
                *p = ports.clone();
            }
        }
        match &self.open_id {
            Some(open) => {
                if !ports.iter().any(|(pid, _)| pid == open) {
                    crate::ctl_log!("midir: open port id {open:?} vanished; closing");
                    self.close();
                    self.counters.port_status.store(PortStatus::Missing as i32, Ordering::Relaxed);
                }
            }
            None => {
                // Missing, failed or in use: try again — the interface may be
                // back, or the other instance may have let go.
                if !id.is_empty() || !name.is_empty() {
                    self.open_pref(id, name);
                }
            }
        }
    }

    /// List `(id, name)` of every input port visible right now, in midir's
    /// order. Index + 1 is what the `midi_in` parameter selects.
    pub fn list() -> Vec<(String, String)> {
        // CoreMIDI hands a process its device changes through the run loop
        // of the thread that created the MIDI client. This thread never runs
        // one, so without pumping it the list never changes after the first
        // call — on the Mac (2026-09-10) a process that opened its ports and
        // then just waited still counted 7 inputs after the Midihub came back,
        // and the plugin never saw the Midihub go while its port was open.
        // Pumped, an unplug showed up as 11 → 7.
        #[cfg(target_os = "macos")]
        {
            use core_foundation::runloop::{kCFRunLoopDefaultMode, CFRunLoop};
            CFRunLoop::run_in_mode(unsafe { kCFRunLoopDefaultMode }, std::time::Duration::from_millis(20), false);
        }
        let offline = offline_ids();
        match MidiInput::new("MEGAfm Controller (list)") {
            Ok(input) => input
                .ports()
                .iter()
                .map(|p| {
                    (
                        p.id(),
                        input.port_name(p).unwrap_or_else(|_| "?".to_string()),
                    )
                })
                // An unplugged interface is not "present" (see offline_ids).
                .filter(|(id, _)| !offline.contains(id))
                .collect(),
            Err(e) => {
                crate::ctl_log!("midir: MidiInput::new failed: {e}");
                Vec::new()
            }
        }
    }

    pub fn close(&mut self) {
        if let Some(conn) = self.conn.take() {
            let (_input, state) = conn.close();
            crate::ctl_log!(
                "midir: closed (rx total {}, nrpn {})",
                state.counters.rx.load(Ordering::Relaxed),
                state.counters.rx_nrpn.load(Ordering::Relaxed)
            );
        }
        self.open_id = None;
        self.lock = None;
        self.counters.port_open.store(0, Ordering::Relaxed);
    }

    fn open_by_id(&mut self, id: &str, name: &str) -> PortStatus {
        // One receiver per port across processes (decision 20).
        match PortLock::acquire(&crate::port_lock::default_dir(), id, self.owner) {
            Ok(Ok(lock)) => self.lock = Some(lock),
            Ok(Err(holder)) => {
                crate::ctl_log!(
                    "midir: {name:?} is held by another Controller instance (pid {} #{}); not opening",
                    holder.pid,
                    holder.instance
                );
                return PortStatus::InUse;
            }
            Err(e) => crate::ctl_log!("midir: port lock unavailable ({e}); opening without it"),
        }
        let mut input = match MidiInput::new("MEGAfm Controller") {
            Ok(i) => i,
            Err(e) => {
                crate::ctl_log!("midir: MidiInput::new failed: {e}");
                self.lock = None;
                return PortStatus::Failed;
            }
        };
        // We want SysEx (preset dumps) and clock too, to see what the device says.
        input.ignore(Ignore::None);
        let Some(port) = input.ports().into_iter().find(|p| p.id() == id) else {
            crate::ctl_log!("midir: port {name:?} disappeared between list and open");
            self.lock = None;
            return PortStatus::Missing;
        };
        let state = CallbackState {
            producer: self.producer.clone(),
            counters: self.counters.clone(),
            shared: self.shared.clone(),
            decoder: nrpn::Decoder::new(),
            sysex: Vec::with_capacity(1024),
            warned_full: false,
        };
        match input.connect(&port, "megafm-ctl-in", on_midi, state) {
            Ok(conn) => {
                self.conn = Some(conn);
                self.open_id = Some(id.to_string());
                self.counters.port_open.store(1, Ordering::Relaxed);
                crate::ctl_log!("midir: OPEN {name:?} id={id}");
                PortStatus::Open
            }
            Err(e) => {
                crate::ctl_log!("midir: connect to {name:?} failed: {e}");
                self.lock = None;
                PortStatus::Failed
            }
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Feed one delivered chunk into a SysEx reassembly buffer. Returns the
/// complete message when its `F7` arrives. A chunk that starts with `F0`
/// begins a message; a chunk of data bytes continues one in flight;
/// real-time bytes (`F8`–`FF`) interleaved by the sender are dropped;
/// any other status byte abandons the buffer.
/// Ids of MIDI sources CoreMIDI lists but has flagged offline. An unplugged
/// USB interface is normally removed from the list outright (measured
/// 2026-09-10: 11 → 7 inputs), but CoreMIDI keeps some devices around as
/// offline; either way such a port is not present. midir's macOS port id is
/// the CoreMIDI unique id as a string.
#[cfg(target_os = "macos")]
pub fn offline_ids() -> std::collections::HashSet<String> {
    use coremidi::{Properties, PropertyGetter};
    coremidi::Sources
        .into_iter()
        .filter(|src| Properties::offline().value_from(src).unwrap_or(false))
        .filter_map(|src| src.unique_id().map(|id| id.to_string()))
        .collect()
}

/// The part of an ALSA port that survives a renumbering: midir's ALSA id is
/// `client:port` and its name ends with that same id
/// (`"Fireface UCX:Fireface UCX Port 1 20:0"`). The client number follows the
/// sound card index, which moves when cards enumerate in another order
/// (2026-11-30: the Fireface went 20:0 → 24:0 and the saved port read as
/// unplugged). Returns `(name without the id, port number)`; `None` for
/// anything not shaped like that (CoreMIDI, WinMM).
fn alsa_key<'a>(id: &'a str, name: &'a str) -> Option<(&'a str, &'a str)> {
    let (client, port) = id.split_once(':')?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(client) || !digits(port) {
        return None;
    }
    let base = name.strip_suffix(id)?.strip_suffix(' ')?;
    Some((base, port))
}

/// Which listed port is the saved `(id, name)` (SPEC §5.2.1: never by list
/// index, never guessed). Shared by MIDI In and the direct MIDI Out.
///
/// * CoreMIDI and friends: the id is stable, so id first, then exact name.
/// * ALSA: the id alone is worthless — after a renumbering it can belong to
///   another device — so exact name first (it contains the id), then the
///   same device name and port number under a new client number, and only
///   if exactly one port fits (two identical interfaces stay unresolved).
pub fn match_port(ports: &[(String, String)], id: &str, name: &str) -> Option<usize> {
    let Some(want) = alsa_key(id, name) else {
        return ports
            .iter()
            .position(|(pid, _)| !id.is_empty() && pid == id)
            .or_else(|| ports.iter().position(|(_, n)| n == name));
    };
    if let Some(i) = ports.iter().position(|(_, n)| n == name) {
        return Some(i);
    }
    let mut fits = ports
        .iter()
        .enumerate()
        .filter(|(_, (pid, n))| alsa_key(pid, n) == Some(want))
        .map(|(i, _)| i);
    let first = fits.next()?;
    fits.next().is_none().then_some(first)
}

#[cfg(not(target_os = "macos"))]
pub fn offline_ids() -> std::collections::HashSet<String> {
    std::collections::HashSet::new()
}

pub fn sysex_feed(buf: &mut Vec<u8>, bytes: &[u8]) -> Option<Vec<u8>> {
    let status = *bytes.first()?;
    if status == 0xF0 {
        buf.clear();
    } else if status >= 0xF8 {
        return None;
    } else if status & 0x80 != 0 || buf.is_empty() {
        buf.clear();
        return None;
    }
    buf.extend(bytes.iter().copied().filter(|b| *b < 0xF8));
    if buf.last() == Some(&0xF7) {
        return Some(std::mem::take(buf));
    }
    None
}

/// A complete MEGAfm `5C` dump: parse it and publish the 74 patch slots to
/// `Shared` for the GUI (P2 read path). Runs on the midir thread, so
/// allocation is fine here.
fn on_dump(bytes: &[u8], st: &CallbackState) {
    match dump::parse(bytes) {
        Ok(d) => {
            let quiet = st.shared.quiet_read.swap(false, Ordering::AcqRel);
            let patch = d.patch();
            let mut present = 0;
            for (slot, raw) in patch.iter().enumerate() {
                if let Some(raw) = raw {
                    present += 1;
                    // The dump is the unit telling us what it holds.
                    if quiet {
                        st.shared.report_quiet(slot, *raw);
                    } else {
                        st.shared.report(slot, *raw);
                    }
                }
            }
            let mut links = [0u64; 3];
            let mut rows = 0;
            for (lfo, mask) in links.iter_mut().enumerate() {
                for (pot, on) in d.lfo_links(lfo as u8) {
                    rows += 1;
                    if on && pot < 64 {
                        *mask |= 1 << pot;
                    }
                }
            }
            if rows > 0 {
                st.shared.report_links(links);
            }
            st.shared.hw_dump_entries.store(d.entries.len() as u32, Ordering::Relaxed);
            let steps = d.arp.len().min(st.shared.hw_arp.len());
            for (cell, &v) in st.shared.hw_arp.iter().zip(&d.arp) {
                cell.store(v as u32, Ordering::Relaxed);
            }
            st.shared.hw_arp_len.store(steps as u32, Ordering::Relaxed);
            let gen = st.shared.hw_dump_gen.fetch_add(1, Ordering::Release) + 1;
            crate::ctl_log!(
                "dump #{gen}{}: {} bytes, {} entries, {} arp steps, {present}/{} patch slots, {rows} link rows, linked {:#x}/{:#x}/{:#x}",
                if quiet { " (quiet)" } else { "" },
                bytes.len(),
                d.entries.len(),
                d.arp.len(),
                registry::PATCH_LEN,
                links[0],
                links[1],
                links[2]
            );
        }
        Err(e) => crate::ctl_log!("dump: {} bytes rejected: {e}", bytes.len()),
    }
}

/// midir callback: runs on midir's thread. Logs, decodes NRPN for the log,
/// pushes into the SPSC queue for `process()`.
fn on_midi(ts_us: u64, bytes: &[u8], st: &mut CallbackState) {
    let n = st.counters.rx.fetch_add(1, Ordering::Relaxed) + 1;
    let status = bytes.first().copied().unwrap_or(0);
    let mut note = String::new();
    if status == 0xF0 || (status & 0x80 == 0 && !st.sysex.is_empty()) {
        if let Some(msg) = sysex_feed(&mut st.sysex, bytes) {
            if dump::is_preset_dump(&msg) {
                on_dump(&msg, st);
            }
        }
    }
    if status & 0xF0 == 0xB0 && bytes.len() == 3 {
        if let Some((nrpn, value)) = st.decoder.feed(bytes[1], bytes[2]) {
            st.counters.rx_nrpn.fetch_add(1, Ordering::Relaxed);
            note = format!(" => NRPN {nrpn} = {value}");
            if let Some(slot) = registry::patch().iter().position(|d| d.nrpn == nrpn) {
                st.shared.report(slot, (value & 0xFF) as u8);
                st.shared.note_panel(slot);
            }
            // The panel's LFO-link buttons: NRPN 1000..=1002 = 2 * pot + on.
            if (1000..=1002).contains(&nrpn) {
                st.shared.report_link((nrpn - 1000) as usize, (value >> 1) as u8, value & 1 == 1);
                note += &format!(" (LFO{} link pot {} {})", nrpn - 999, value >> 1, if value & 1 == 1 { "on" } else { "off" });
            }
            if nrpn == megafm::NRPN_OP1_MUL {
                let reg = megafm::mul_register(value as u8);
                note += &format!(" (OP1 MUL raw {value} → reg {reg} = ×{})", megafm::mul_factor(reg));
            }
        } else if bytes[1] == megafm::CC_OP1_MUL_LEGACY {
            note = format!(" (legacy CC27 → raw {})", bytes[2] << 1);
        }
    } else if status == 0xF0 {
        let mfr = bytes.get(1..4).map(|m| m == megafm::SYSEX_ID).unwrap_or(false);
        note = format!(
            " SysEx {} bytes{}{}",
            bytes.len(),
            if mfr { " MEGAfm" } else { "" },
            bytes.get(4).map(|c| format!(" cmd {c:02X}")).unwrap_or_default()
        );
    }
    // Clock (F8) and active sensing (FE) would flood the log; count only.
    if status != 0xF8 && status != 0xFE {
        // A MEGAfm dump is 893 bytes of (NRPN id, value) pairs — the P2 read
        // path's only complete source — so SysEx is logged whole. Everything
        // else keeps the 16-byte cap that stops note traffic filling the file.
        let cap = if status == 0xF0 { bytes.len() } else { 16 };
        let shown = if bytes.len() > cap { &bytes[..cap] } else { bytes };
        crate::ctl_log!(
            "rx #{n} ts={ts_us} [{}{}]{note} | drained={}",
            hex(shown),
            if bytes.len() > cap { " ..." } else { "" },
            st.counters.drained.load(Ordering::Relaxed),
        );
    }

    let msg = if bytes.len() <= 3 && status != 0xF0 {
        let mut b = [0u8; 3];
        b[..bytes.len()].copy_from_slice(bytes);
        RxMsg {
            ts_us,
            len: bytes.len() as u8,
            bytes: b,
        }
    } else {
        RxMsg {
            ts_us,
            len: 0,
            bytes: [status, 0, 0],
        }
    };
    if let Ok(mut p) = st.producer.lock() {
        if p.push(msg).is_err() {
            st.counters.dropped.fetch_add(1, Ordering::Relaxed);
            if !st.warned_full {
                st.warned_full = true;
                crate::ctl_log!("midir: SPSC queue full, dropping (is process() running?)");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{match_port, sysex_feed};

    fn ports(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter().map(|(i, n)| (i.to_string(), n.to_string())).collect()
    }

    const FF_OLD: &str = "Fireface UCX (23679117):Fireface UCX (23679117) Port 1 20:0";

    #[test]
    fn alsa_port_is_found_again_under_a_new_client_number() {
        // The list of 2026-11-30: the card moved from index 1 to 2.
        let p = ports(&[
            ("14:0", "Midi Through:Midi Through Port-0 14:0"),
            ("24:0", "Fireface UCX (23679117):Fireface UCX (23679117) Port 1 24:0"),
            ("24:1", "Fireface UCX (23679117):Fireface UCX (23679117) Port 2 24:1"),
            ("28:0", "X-TOUCH COMPACT:X-TOUCH COMPACT MIDI 1 28:0"),
        ]);
        assert_eq!(match_port(&p, "20:0", FF_OLD), Some(1));
    }

    #[test]
    fn alsa_id_alone_never_picks_another_device() {
        // Another card now sits at the Fireface's old client number.
        let p = ports(&[("20:0", "WORLDE:WORLDE MIDI 1 20:0")]);
        assert_eq!(match_port(&p, "20:0", FF_OLD), None);
        let p = ports(&[
            ("20:0", "WORLDE:WORLDE MIDI 1 20:0"),
            ("24:0", "Fireface UCX (23679117):Fireface UCX (23679117) Port 1 24:0"),
        ]);
        assert_eq!(match_port(&p, "20:0", FF_OLD), Some(1));
    }

    #[test]
    fn alsa_twins_are_not_guessed_but_an_exact_name_still_wins() {
        let p = ports(&[("24:0", "X6III:X6III 24:0"), ("28:0", "X6III:X6III 28:0")]);
        assert_eq!(match_port(&p, "20:0", "X6III:X6III 20:0"), None);
        assert_eq!(match_port(&p, "28:0", "X6III:X6III 28:0"), Some(1));
    }

    #[test]
    fn stable_ids_match_by_id_first_then_exact_name() {
        let p = ports(&[("-12345", "Midihub MH-1 Port 1"), ("777", "Fireface Port 1")]);
        assert_eq!(match_port(&p, "777", "renamed since"), Some(1));
        assert_eq!(match_port(&p, "999", "Midihub MH-1 Port 1"), Some(0));
        assert_eq!(match_port(&p, "999", "gone"), None);
        assert_eq!(match_port(&p, "", ""), None);
    }

    const DUMP: &[u8] = include_bytes!("../fixtures/dump-5c-2026-09-09.syx");

    #[test]
    fn whole_message_in_one_chunk() {
        let mut buf = Vec::new();
        assert_eq!(sysex_feed(&mut buf, DUMP).as_deref(), Some(DUMP));
        assert!(buf.is_empty());
    }

    #[test]
    fn split_delivery_is_reassembled_and_realtime_bytes_dropped() {
        let mut buf = Vec::new();
        let (a, rest) = DUMP.split_at(300);
        let (b, c) = rest.split_at(300);
        assert_eq!(sysex_feed(&mut buf, a), None);
        assert_eq!(sysex_feed(&mut buf, &[0xF8]), None, "clock in the middle");
        assert_eq!(sysex_feed(&mut buf, b), None);
        let mut c_with_clock = c.to_vec();
        c_with_clock.insert(10, 0xF8);
        assert_eq!(sysex_feed(&mut buf, &c_with_clock).as_deref(), Some(DUMP));
    }

    #[test]
    fn a_stray_status_abandons_the_buffer_and_data_without_start_is_ignored() {
        let mut buf = Vec::new();
        assert_eq!(sysex_feed(&mut buf, &DUMP[..100]), None);
        assert_eq!(sysex_feed(&mut buf, &[0xB6, 99, 15]), None);
        assert!(buf.is_empty());
        assert_eq!(sysex_feed(&mut buf, &[1, 2, 3]), None);
        assert!(buf.is_empty());
        // A new F0 after garbage starts clean.
        assert_eq!(sysex_feed(&mut buf, DUMP).as_deref(), Some(DUMP));
    }
}
