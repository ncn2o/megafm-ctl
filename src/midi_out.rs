//! Direct MIDI Out, for SysEx only (decision 28).
//!
//! Bitwig does not forward a plugin's CLAP SysEx through the HW Instrument
//! (measured 2026-11-11, decision 27), so the `91` resend goes straight to
//! the interface port instead. Notes and CCs still travel through the host;
//! this port carries nothing but SysEx. Lives on the background thread:
//! `process()` never touches it.
//!
//! No cross-process lock as for MIDI In (decision 20): ALSA sequencer and
//! CoreMIDI both merge several writers to one port, and two Controller
//! instances resending to the same unit is harmless.

use std::sync::atomic::Ordering;
use std::sync::Arc;

use midir::{MidiOutput, MidiOutputConnection};

use crate::midi_in::PortStatus;
use crate::shared::Shared;

pub struct MidiOut {
    conn: Option<MidiOutputConnection>,
    open_id: Option<String>,
    missing_logged: Option<String>,
    shared: Arc<Shared>,
}

impl MidiOut {
    pub fn new(shared: Arc<Shared>) -> Self {
        Self { conn: None, open_id: None, missing_logged: None, shared }
    }

    pub fn is_open(&self) -> bool {
        self.conn.is_some()
    }

    fn set_status(&self, s: PortStatus) {
        self.shared.out_status.store(s as i32, Ordering::Relaxed);
        self.shared.out_open.store(s == PortStatus::Open, Ordering::Release);
    }

    /// `(id, name)` of every output port, in midir's order.
    pub fn list() -> Vec<(String, String)> {
        match MidiOutput::new("MEGAfm Controller (list out)") {
            Ok(out) => out
                .ports()
                .iter()
                .map(|p| (p.id(), out.port_name(p).unwrap_or_else(|_| "?".to_string())))
                .collect(),
            Err(e) => {
                crate::ctl_log!("midi out: MidiOutput::new failed: {e}");
                Vec::new()
            }
        }
    }

    /// Open the preferred port, by id first, then by exact name (as MIDI In).
    pub fn open_pref(&mut self, id: &str, name: &str) -> PortStatus {
        self.close();
        if id.is_empty() && name.is_empty() {
            self.set_status(PortStatus::None);
            return PortStatus::None;
        }
        let out = match MidiOutput::new("MEGAfm Controller") {
            Ok(o) => o,
            Err(e) => {
                crate::ctl_log!("midi out: MidiOutput::new failed: {e}");
                self.set_status(PortStatus::Failed);
                return PortStatus::Failed;
            }
        };
        let ports = out.ports();
        let listed: Vec<(String, String)> =
            ports.iter().map(|p| (p.id(), out.port_name(p).unwrap_or_default())).collect();
        let found = crate::midi_in::match_port(&listed, id, name).map(|i| ports[i].clone());
        let Some(port) = found else {
            if self.missing_logged.as_deref() != Some(name) {
                self.missing_logged = Some(name.to_string());
                crate::ctl_log!("midi out: preferred port {name:?} (id {id:?}) not present");
            }
            self.set_status(PortStatus::Missing);
            return PortStatus::Missing;
        };
        let pid = port.id();
        match out.connect(&port, "megafm-ctl-out") {
            Ok(conn) => {
                self.conn = Some(conn);
                self.open_id = Some(pid.clone());
                self.missing_logged = None;
                crate::ctl_log!("midi out: OPEN {name:?} id={pid}");
                self.set_status(PortStatus::Open);
                PortStatus::Open
            }
            Err(e) => {
                // The 2 s poll retries; log a failure once, not every time.
                // Linux + Bitwig: Bitwig opens the raw MIDI device for
                // writing, which leaves no ALSA sequencer subscription to
                // the same port (2026-11-11), so this fails until Bitwig lets go.
                if self.missing_logged.as_deref() != Some(name) {
                    self.missing_logged = Some(name.to_string());
                    crate::ctl_log!("midi out: connect to {name:?} failed: {e} (another program holds the port for writing?)");
                }
                self.set_status(PortStatus::Failed);
                PortStatus::Failed
            }
        }
    }

    /// Hotplug poll: refresh the list for the GUI, reopen a missing port,
    /// drop one that vanished.
    pub fn poll(&mut self, id: &str, name: &str) {
        let ports = Self::list();
        if let Ok(mut p) = self.shared.out_ports.lock() {
            if *p != ports {
                *p = ports.clone();
            }
        }
        match &self.open_id {
            Some(open) => {
                if !ports.iter().any(|(pid, _)| pid == open) {
                    crate::ctl_log!("midi out: open port id {open:?} vanished; closing");
                    self.close();
                    self.set_status(PortStatus::Missing);
                }
            }
            None => {
                if !id.is_empty() || !name.is_empty() {
                    self.open_pref(id, name);
                }
            }
        }
    }

    pub fn close(&mut self) {
        if let Some(conn) = self.conn.take() {
            conn.close();
            crate::ctl_log!("midi out: closed");
        }
        self.open_id = None;
        self.set_status(PortStatus::None);
    }

    /// Send one complete message. False if no port is open or the send failed.
    pub fn send(&mut self, bytes: &[u8]) -> bool {
        let Some(conn) = self.conn.as_mut() else { return false };
        match conn.send(bytes) {
            Ok(()) => true,
            Err(e) => {
                crate::ctl_log!("midi out: send failed: {e}");
                false
            }
        }
    }
}
