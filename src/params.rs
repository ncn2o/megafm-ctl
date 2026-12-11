//! Host Adapter (SPEC §6): the nih-plug parameter tree. Ranges and defaults
//! come from the registry so the two cannot drift (enforced by
//! `tests/registry.rs`).
//!
//! Parameter ids: `#[nested(array)]` appends `_{n}` to the inner ids, so the
//! operator fields below become `op_mul_1 … op_mul_4` and the LFO fields
//! `lfo_rate_1 … lfo_rate_3` (ARCHITECTURE decision 10).

use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};

use nih_plug::prelude::*;
use serde::{Deserialize, Serialize};
use nih_plug_egui::EguiState;

use crate::registry::{self, ParamDef};

pub const DEFAULT_WIDTH: u32 = 980;
pub const DEFAULT_HEIGHT: u32 = 640;

/// Firmware profile (ARCHITECTURE decision 8).
#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    #[id = "fw50_nrpn"]
    #[name = "5.0 NRPN"]
    Fw50Nrpn,
    #[id = "fw41_cc"]
    #[name = "4.1 CC"]
    Fw41Cc,
    /// Official 5.2 and later: as 5.0, but CC 7 (volume) is ignored.
    #[id = "fw52_nrpn"]
    #[name = "5.2+ NRPN"]
    Fw52Nrpn,
    /// 5.3 with the echo-window patch (docs/firmware-eval-2026-11-11.md):
    /// nothing is refused, so no prediction, no CC fallback, no SysEx resend.
    #[id = "fw53_echo"]
    #[name = "5.3 echo fix"]
    Fw53Echo,
}

impl Profile {
    /// Patch values travel as NRPN (everything but 4.1).
    pub fn nrpn(self) -> bool {
        self != Profile::Fw41Cc
    }

    /// The firmware drops a value equal to its own last CC (decision 23).
    pub fn echo_filter(self) -> bool {
        matches!(self, Profile::Fw50Nrpn | Profile::Fw52Nrpn)
    }

    /// The legacy CC that still reaches the unit for `def` on this firmware:
    /// 5.2 ignores CC 7 (volume), so it carries nothing there.
    pub fn legacy_cc(self, def: &ParamDef) -> Option<u8> {
        match def.legacy_cc {
            Some(7) if matches!(self, Profile::Fw52Nrpn | Profile::Fw53Echo) => None,
            cc => cc,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnvMode {
    Off,
    Forward,
    #[name = "Ping Pong"]
    PingPong,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum LfoShape {
    Square,
    #[name = "Inv Square"]
    InvSquare,
    Triangle,
    Saw,
    #[name = "Inv Saw"]
    InvSaw,
    #[name = "Random 2"]
    Random2,
    #[name = "Random 3"]
    Random3,
    #[name = "Random 4"]
    Random4,
    #[name = "Random 5"]
    Random5,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotePriority {
    Lowest,
    Highest,
    Last,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceMode {
    #[name = "Poly 12"]
    Poly12,
    #[name = "Wide 6"]
    Wide6,
    #[name = "Dual Ch3"]
    DualCh3,
    Unison,
    #[name = "Wide 4"]
    Wide4,
    #[name = "Wide 3"]
    Wide3,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArpMode {
    Off,
    Up,
    Down,
    #[name = "Up/Down"]
    UpDown,
    #[name = "Random 1"]
    Random1,
    #[name = "Random 2"]
    Random2,
    #[name = "Sequence 1"]
    Sequence1,
    #[name = "Sequence 2"]
    Sequence2,
}

/// Plain integer parameter over `0..=max_plain` from a registry entry.
fn int(def: &ParamDef) -> IntParam {
    IntParam::new(
        def.name,
        def.default as i32,
        IntRange::Linear {
            min: 0,
            max: def.max_plain(),
        },
    )
}

/// Octave Offset step -> what you hear: every step is +2 octaves.
fn octave_text(step: i32) -> String {
    format!("+{} oct", step * 2)
}

/// "+4 oct", "4" -> step 2. Odd counts round down to a reachable step.
fn octave_parse(s: &str) -> Option<i32> {
    let n: i32 = s.trim().trim_end_matches("oct").trim().trim_start_matches('+').parse().ok()?;
    (0..=6).contains(&n).then_some(n / 2)
}

fn bool_(def: &ParamDef) -> BoolParam {
    BoolParam::new(def.name, def.default != 0)
}

fn enum_<T: Enum + PartialEq + 'static>(def: &ParamDef) -> EnumParam<T> {
    EnumParam::new(def.name, T::from_index(def.default as usize))
}

#[derive(Params)]
pub struct OpParams {
    #[id = "op_detune"]
    pub detune: IntParam,
    #[id = "op_mul"]
    pub mul: IntParam,
    #[id = "op_level"]
    pub level: IntParam,
    #[id = "op_attack"]
    pub attack: IntParam,
    #[id = "op_decay"]
    pub decay: IntParam,
    #[id = "op_sustain_level"]
    pub sustain_level: IntParam,
    #[id = "op_sustain_rate"]
    pub sustain_rate: IntParam,
    #[id = "op_release"]
    pub release: IntParam,
    #[id = "op_env_mode"]
    pub env_mode: EnumParam<EnvMode>,
    #[id = "op_rate_scaling"]
    pub rate_scaling: IntParam,
}

impl OpParams {
    fn new(n: usize) -> Self {
        let d = |field: &str| registry::def(&format!("op_{field}_{n}"));
        Self {
            detune: int(d("detune"))
                .with_value_to_string(Arc::new(|v| {
                    registry::DETUNE_LABELS[(v.clamp(0, 7)) as usize].to_string()
                }))
                .with_string_to_value(Arc::new(registry::detune_parse)),
            // Short text in the value box (BACKLOG: long labels widened the
            // ParamSlider row and made the panel reflow at the LFO rate).
            mul: int(d("mul"))
                .with_value_to_string(Arc::new(registry::mul_short))
                .with_string_to_value(Arc::new(registry::mul_parse)),
            level: int(d("level")),
            attack: int(d("attack")),
            decay: int(d("decay")),
            sustain_level: int(d("sustain_level")),
            sustain_rate: int(d("sustain_rate")),
            release: int(d("release")),
            env_mode: enum_(d("env_mode")),
            rate_scaling: int(d("rate_scaling")),
        }
    }
}

#[derive(Params)]
pub struct LfoParams {
    #[id = "lfo_shape"]
    pub shape: EnumParam<LfoShape>,
    #[id = "lfo_looping"]
    pub looping: BoolParam,
    #[id = "lfo_retrigger"]
    pub retrigger: BoolParam,
    #[id = "lfo_clock_sync"]
    pub clock_sync: BoolParam,
    #[id = "lfo_rate"]
    pub rate: IntParam,
    #[id = "lfo_depth"]
    pub depth: IntParam,
}

impl LfoParams {
    fn new(n: usize) -> Self {
        let d = |field: &str| registry::def(&format!("lfo_{field}_{n}"));
        Self {
            shape: enum_(d("shape")),
            looping: bool_(d("looping")),
            retrigger: bool_(d("retrigger")),
            clock_sync: bool_(d("clock_sync")),
            rate: int(d("rate")),
            depth: int(d("depth")),
        }
    }
}

#[derive(Params)]
pub struct GlobalParams {
    #[id = "algorithm"]
    pub algorithm: IntParam,
    #[id = "feedback"]
    pub feedback: IntParam,
    #[id = "fat"]
    pub fat: IntParam,
    #[id = "volume"]
    pub volume: IntParam,
    #[id = "fine_tune"]
    pub fine_tune: IntParam,
    #[id = "glide"]
    pub glide: IntParam,
    #[id = "note_priority"]
    pub note_priority: EnumParam<NotePriority>,
    #[id = "voice_mode"]
    pub voice_mode: EnumParam<VoiceMode>,
    #[id = "octave_offset"]
    pub octave_offset: IntParam,
}

impl Default for GlobalParams {
    fn default() -> Self {
        let d = registry::def;
        Self {
            // Shown 1–8 like the panel; stored 0–7 like the register.
            algorithm: int(d("algorithm"))
                .with_value_to_string(Arc::new(|v| (v + 1).to_string()))
                .with_string_to_value(Arc::new(|s| s.trim().parse::<i32>().ok().map(|v| v - 1))),
            feedback: int(d("feedback")),
            fat: int(d("fat")),
            volume: int(d("volume")),
            fine_tune: int(d("fine_tune")),
            glide: int(d("glide")),
            note_priority: enum_(d("note_priority")),
            // NRPN 208 calls `resetVoices()` in firmware on every write (all 12
            // voices note-off), so it must never sit under a modulator.
            voice_mode: enum_(d("voice_mode")).non_automatable(),
            // The firmware adds the offset twice (pitchEngine.cpp, since 2023):
            // each step is two octaves. Shown as what you hear.
            octave_offset: int(d("octave_offset"))
                .with_value_to_string(Arc::new(octave_text))
                .with_string_to_value(Arc::new(octave_parse)),
        }
    }
}

#[derive(Params)]
pub struct ArpParams {
    #[id = "arp_mode"]
    pub mode: EnumParam<ArpMode>,
    #[id = "arp_clock_sync"]
    pub clock_sync: BoolParam,
    #[id = "arp_rate"]
    pub rate: IntParam,
    #[id = "arp_range"]
    pub range: IntParam,
}

impl Default for ArpParams {
    fn default() -> Self {
        let d = registry::def;
        Self {
            mode: enum_(d("arp_mode")),
            clock_sync: bool_(d("arp_clock_sync")),
            rate: int(d("arp_rate")),
            range: int(d("arp_range")),
        }
    }
}

#[derive(Params)]
pub struct VibratoParams {
    #[id = "vibrato_clock_sync"]
    pub clock_sync: BoolParam,
    #[id = "vibrato_rate"]
    pub rate: IntParam,
    #[id = "vibrato_depth"]
    pub depth: IntParam,
}

impl Default for VibratoParams {
    fn default() -> Self {
        let d = registry::def;
        Self {
            clock_sync: bool_(d("vibrato_clock_sync")),
            rate: int(d("vibrato_rate")),
            depth: int(d("vibrato_depth")),
        }
    }
}

/// Connection and scheduler settings: persisted, never automated, not part
/// of the patch (SPEC §7).
#[derive(Params)]
pub struct ConnParams {
    /// Channel of the plugin's own CC/NRPN events. Bitwig's HW Instrument
    /// re-channels them (measured 2026-09-10), so this only matters when
    /// the Controller feeds a device that passes channels through. 1–15:
    /// channel 16 is the firmware's tool-mode channel (decision 9).
    #[id = "channel"]
    pub channel: IntParam,
    #[id = "profile"]
    pub profile: EnumParam<Profile>,
    /// Global send budget, transactions per second.
    #[id = "rate_limit"]
    pub rate_limit: IntParam,
    /// Minimum interval between two sends of the same parameter.
    #[id = "min_interval_ms"]
    pub min_interval_ms: IntParam,
    /// P2 follow mode (SPEC §8.1): panel moves update Base and are reported
    /// to the host (editor closed too, via the fork's context). On by default
    /// since 2026-10-17 (decision 18); saved projects keep their value. Off:
    /// the plugin never fights the panel and never changes on its own.
    #[id = "follow"]
    pub follow: BoolParam,
}

impl Default for ConnParams {
    fn default() -> Self {
        Self {
            channel: IntParam::new("Out Channel", 1, IntRange::Linear { min: 1, max: 15 })
                .non_automatable(),
            profile: EnumParam::new("Firmware", Profile::Fw50Nrpn).non_automatable(),
            rate_limit: IntParam::new("Rate Limit", 120, IntRange::Linear { min: 20, max: 250 })
                .with_unit(" tx/s")
                .non_automatable(),
            min_interval_ms: IntParam::new("Param Interval", 20, IntRange::Linear { min: 0, max: 200 })
                .with_unit(" ms")
                .non_automatable(),
            // On by default (decision 18, revised 2026-10-17): the plugin exists
            // to show the unit's real values, and off-by-default left it silently
            // stale after every panel touch. Persisted, so a project that turned
            // it off stays off.
            follow: BoolParam::new("Follow Panel", true).non_automatable(),
        }
    }
}

/// The MIDI In port the user chose (SPEC §5.2.1): midir's id first, the
/// display name as the fallback and the hint. Empty = none.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MidiInPref {
    pub id: String,
    pub name: String,
}

impl MidiInPref {
    pub fn is_set(&self) -> bool {
        !self.id.is_empty() || !self.name.is_empty()
    }
}

/// The hardware LFO link table as the plugin knows it: one bit per firmware
/// pot (0–50) per LFO. Not a host parameter (decision 7: links are a P2
/// feature, written from the matrix UI, never automated); persisted so a
/// project reopens with the table it was saved with. A Read replaces it
/// with the unit's; nothing is sent on load (SPEC §10).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LfoLinks {
    pub mask: [u64; 3],
}

impl LfoLinks {
    pub fn get(&self, lfo: usize, pot: u8) -> bool {
        self.mask[lfo] >> pot & 1 == 1
    }
    pub fn set(&mut self, lfo: usize, pot: u8, on: bool) {
        if on {
            self.mask[lfo] |= 1 << pot;
        } else {
            self.mask[lfo] &= !(1 << pot);
        }
    }
    /// Which LFOs (bit 0 = LFO1) drive this registry id.
    pub fn lfos_for(&self, id: &str) -> u8 {
        registry::lfo_link_pot(id).map_or(0, |pot| {
            (0..3).filter(|l| self.get(*l, pot)).fold(0, |m, l| m | 1 << l)
        })
    }
}

/// Stored scenes (decision 25), persisted with the project. Values are plain
/// (step index / raw / choice) keyed by registry id, so a registry reorder
/// cannot shift them; an unknown id is ignored on load, a missing one leaves
/// that slot untouched by the scene.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scenes {
    /// Index 0 = scene 1. `None` = empty.
    pub slots: Vec<Option<BTreeMap<String, i32>>>,
    /// Hardware LFO link table per scene (index 0 = scene 1), `None` = the
    /// scene leaves links alone (every scene stored before 2026-11-10).
    #[serde(default)]
    pub links: Vec<Option<[u64; 3]>>,
    /// The link table as it was when the last scene was entered from Off;
    /// Off puts it back (`scene::links_for_switch`).
    #[serde(default)]
    pub base_links: Option<[u64; 3]>,
}

impl Scenes {
    pub fn get(&self, n: usize) -> Option<&BTreeMap<String, i32>> {
        self.slots.get(n.checked_sub(1)?)?.as_ref()
    }
    pub fn set(&mut self, n: usize, values: Option<BTreeMap<String, i32>>) {
        if n == 0 || n > crate::scene::SCENES {
            return;
        }
        if self.slots.len() < n {
            self.slots.resize(n, None);
        }
        self.slots[n - 1] = values;
    }
    pub fn links_of(&self, n: usize) -> Option<[u64; 3]> {
        *self.links.get(n.checked_sub(1)?)?
    }
    pub fn set_links(&mut self, n: usize, mask: Option<[u64; 3]>) {
        if n == 0 || n > crate::scene::SCENES {
            return;
        }
        if self.links.len() < n {
            self.links.resize(n, None);
        }
        self.links[n - 1] = mask;
    }
}

fn scene_param() -> IntParam {
    IntParam::new("Scene", 0, IntRange::Linear { min: 0, max: crate::scene::SCENES as i32 })
        .with_value_to_string(Arc::new(|v| if v == 0 { "Off".into() } else { v.to_string() }))
        .with_string_to_value(Arc::new(|s| {
            let s = s.trim();
            if s.eq_ignore_ascii_case("off") {
                Some(0)
            } else {
                s.parse().ok()
            }
        }))
}

#[derive(Params)]
pub struct MegafmParams {
    /// Chosen MIDI In port. Not a host parameter: an index is not stable
    /// across interface changes (ARCHITECTURE decision 19).
    #[persist = "midi-in"]
    pub midi_in: Arc<RwLock<MidiInPref>>,
    /// Chosen MIDI Out port for SysEx (decision 28); same shape as MIDI In.
    #[persist = "midi-out"]
    pub midi_out: Arc<RwLock<MidiInPref>>,
    #[persist = "editor-state"]
    pub editor_state: Arc<EguiState>,
    /// Hardware LFO links (see `LfoLinks`).
    #[persist = "lfo-links"]
    pub lfo_links: Arc<RwLock<LfoLinks>>,
    /// Stored scenes (see `Scenes`).
    #[persist = "scenes"]
    pub scenes: Arc<RwLock<Scenes>>,

    /// Which scene is in force: 0 = Off (the host parameters), 1..=8.
    /// Automatable: drawn in a clip, it switches many values at once
    /// without a preset change (decision 25).
    #[id = "scene"]
    pub scene: IntParam,

    #[nested(array, group = "Operator")]
    pub ops: [OpParams; 4],

    #[nested(group = "Global")]
    pub global: GlobalParams,

    #[nested(array, group = "LFO")]
    pub lfos: [LfoParams; 3],

    #[nested(group = "Arp")]
    pub arp: ArpParams,

    #[nested(group = "Vibrato")]
    pub vibrato: VibratoParams,

    #[nested(group = "Connection")]
    pub conn: ConnParams,
}

impl Default for MegafmParams {
    fn default() -> Self {
        Self {
            midi_in: Arc::new(RwLock::new(MidiInPref::default())),
            midi_out: Arc::new(RwLock::new(MidiInPref::default())),
            editor_state: EguiState::from_size(DEFAULT_WIDTH, DEFAULT_HEIGHT),
            lfo_links: Arc::new(RwLock::new(LfoLinks::default())),
            scenes: Arc::new(RwLock::new(Scenes::default())),
            scene: scene_param(),
            ops: std::array::from_fn(|i| OpParams::new(i + 1)),
            global: GlobalParams::default(),
            lfos: std::array::from_fn(|i| LfoParams::new(i + 1)),
            arp: ArpParams::default(),
            vibrato: VibratoParams::default(),
            conn: ConnParams::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn octave_offset_reads_as_what_you_hear() {
        let texts: Vec<_> = (0..=3).map(octave_text).collect();
        assert_eq!(texts, ["+0 oct", "+2 oct", "+4 oct", "+6 oct"]);
        for step in 0..=3 {
            assert_eq!(octave_parse(&octave_text(step)), Some(step));
        }
        assert_eq!(octave_parse("4"), Some(2));
        assert_eq!(octave_parse("3"), Some(1), "odd counts round down");
        assert_eq!(octave_parse("8"), None);
        assert_eq!(octave_parse("up"), None);
    }
}
