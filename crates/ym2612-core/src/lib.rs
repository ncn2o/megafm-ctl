//! `ym2612-core` — the knowledge layer shared by the MEGAfm Controller plugin
//! and fmscope (Controller SPEC §0): what the YM2612 / MEGAfm parameters are,
//! how they travel on the wire, and what they mean musically.
//!
//! Deliberately free of nih-plug and any host types so that everything here
//! runs under plain `cargo test` and can be reused by a second plugin.
//!
//! * [`registry`] — the MEGAfm 5.0 protocol map as data (74 patch parameters
//!   plus the excluded device settings), with the firmware's quantisation.
//! * [`nrpn`] — NRPN encoder / decoder mirroring the firmware state machine.
//! * [`dump`] — the SysEx `5C` preset dump: parser and encoder (the P2 read
//!   path's only complete source of hardware state).
//! * [`music`] — MUL → cents, pitch classes, note names (ported from
//!   fmscope `analysis/music.rs`; fmscope switches to this copy at the
//!   workspace merge).

pub mod dump;
pub mod music;
pub mod nrpn;
pub mod registry;
