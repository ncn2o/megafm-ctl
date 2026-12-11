//! Parameter Registry (SPEC §6, §7): the complete MEGAfm 5.0 protocol map as
//! data, plus the firmware's quantization rules.
//!
//! Pure Rust, no nih-plug types (this is the `ym2612-core` crate,
//! Controller ARCHITECTURE decision 1). Source of truth:
//! twistedelectrons/MEGAfm @ `bc034f3` (tag v5.0): `NRPN.md`, `FM.h`
//! (`fmShifts`), `constants.h` (pot ids = legacy CC numbers), `nrpn.cpp`.
//! Verification status per P0-REPORT.md.

/// How a plugin-side plain value becomes the 8-bit value on the wire.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The plugin parameter is `0..steps`; the firmware reads `raw >> shift`,
    /// so we send `step << shift` (the bucket's lowest raw, P0 Q9).
    Stepped { steps: u8, shift: u8 },
    /// Full 8-bit value sent as-is (`fmShifts` = 0 or not an FM register).
    Raw,
    /// Small enumeration / boolean sent as-is, `0..=max`.
    Choice { max: u8 },
}

/// SPEC §7 capability table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verified {
    /// Behaviour confirmed on the user's unit (P0-REPORT).
    Ok,
    /// In `NRPN.md` / firmware source, not yet exercised on hardware.
    Documented,
    /// Deliberately not a plugin parameter (ARCHITECTURE decision 7).
    Excluded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Op(u8),
    Lfo(u8),
    Global,
    Arp,
    Vibrato,
    Device,
}

#[derive(Clone, Copy, Debug)]
pub struct ParamDef {
    /// nih-plug parameter id (after `#[nested(array)]` suffixing).
    pub id: &'static str,
    pub name: &'static str,
    pub group: Group,
    pub nrpn: u16,
    /// Firmware ≤ 4.1 CC number (= hardware pot id), value `raw >> 1`.
    pub legacy_cc: Option<u8>,
    pub kind: Kind,
    /// Default in plain units (step index / raw / choice index).
    pub default: u8,
    pub verified: Verified,
}

impl ParamDef {
    /// Largest plain value (the `IntParam` range is `0..=max_plain`).
    pub const fn max_plain(&self) -> i32 {
        match self.kind {
            Kind::Stepped { steps, .. } => steps as i32 - 1,
            Kind::Raw => 255,
            Kind::Choice { max } => max as i32,
        }
    }

    /// Plain value → 8-bit wire value. Clamps.
    pub fn to_raw(&self, plain: i32) -> u8 {
        let p = plain.clamp(0, self.max_plain()) as u8;
        match self.kind {
            Kind::Stepped { shift, .. } => p << shift,
            Kind::Raw | Kind::Choice { .. } => p,
        }
    }

    /// 8-bit wire value → plain value (what the firmware would display/use).
    pub fn from_raw(&self, raw: u8) -> i32 {
        match self.kind {
            Kind::Stepped { shift, .. } => (raw >> shift) as i32,
            Kind::Raw => raw as i32,
            Kind::Choice { max } => raw.min(max) as i32,
        }
    }

    /// 7-bit value for the 4.1 CC path, if this parameter has one.
    pub fn legacy_cc_value(&self, plain: i32) -> Option<(u8, u8)> {
        self.legacy_cc.map(|cc| (cc, self.to_raw(plain) >> 1))
    }
}

macro_rules! op_entries {
    ($( ($n:literal, $base:literal, $dt:literal, $mul:literal, $lvl:literal, $atk:literal, $dec:literal, $sus:literal, $sr:literal, $rel:literal) ),* $(,)?) => {
        [ $(
            ParamDef { id: concat!("op_detune_", $n), name: concat!("OP", $n, " Detune"), group: Group::Op($n), nrpn: $base, legacy_cc: Some($dt), kind: Kind::Stepped { steps: 8, shift: 5 }, default: 4, verified: Verified::Ok },
            ParamDef { id: concat!("op_mul_", $n), name: concat!("OP", $n, " MUL"), group: Group::Op($n), nrpn: $base + 1, legacy_cc: Some($mul), kind: Kind::Stepped { steps: 16, shift: 4 }, default: 1, verified: Verified::Ok },
            ParamDef { id: concat!("op_level_", $n), name: concat!("OP", $n, " Level"), group: Group::Op($n), nrpn: $base + 2, legacy_cc: Some($lvl), kind: Kind::Stepped { steps: 128, shift: 1 }, default: 100, verified: Verified::Ok },
            ParamDef { id: concat!("op_attack_", $n), name: concat!("OP", $n, " Attack"), group: Group::Op($n), nrpn: $base + 3, legacy_cc: Some($atk), kind: Kind::Stepped { steps: 32, shift: 3 }, default: 0, verified: Verified::Ok },
            ParamDef { id: concat!("op_decay_", $n), name: concat!("OP", $n, " Decay"), group: Group::Op($n), nrpn: $base + 4, legacy_cc: Some($dec), kind: Kind::Stepped { steps: 32, shift: 3 }, default: 0, verified: Verified::Ok },
            ParamDef { id: concat!("op_sustain_level_", $n), name: concat!("OP", $n, " Sustain Lvl"), group: Group::Op($n), nrpn: $base + 5, legacy_cc: Some($sus), kind: Kind::Stepped { steps: 16, shift: 4 }, default: 15, verified: Verified::Ok },
            ParamDef { id: concat!("op_sustain_rate_", $n), name: concat!("OP", $n, " Sustain Rate"), group: Group::Op($n), nrpn: $base + 6, legacy_cc: Some($sr), kind: Kind::Stepped { steps: 32, shift: 3 }, default: 31, verified: Verified::Ok },
            ParamDef { id: concat!("op_release_", $n), name: concat!("OP", $n, " Release"), group: Group::Op($n), nrpn: $base + 7, legacy_cc: Some($rel), kind: Kind::Stepped { steps: 16, shift: 4 }, default: 8, verified: Verified::Ok },
            ParamDef { id: concat!("op_env_mode_", $n), name: concat!("OP", $n, " Env Mode"), group: Group::Op($n), nrpn: $base + 8, legacy_cc: None, kind: Kind::Choice { max: 2 }, default: 0, verified: Verified::Ok },
            ParamDef { id: concat!("op_rate_scaling_", $n), name: concat!("OP", $n, " Rate Scaling"), group: Group::Op($n), nrpn: $base + 9, legacy_cc: None, kind: Kind::Stepped { steps: 4, shift: 6 }, default: 0, verified: Verified::Ok },
        )* ]
    };
}

macro_rules! lfo_entries {
    ($( ($n:literal, $i:literal, $rate_cc:literal, $depth_cc:literal) ),* $(,)?) => {
        [ $(
            ParamDef { id: concat!("lfo_shape_", $n), name: concat!("LFO", $n, " Shape"), group: Group::Lfo($n), nrpn: 100 + $i, legacy_cc: None, kind: Kind::Choice { max: 8 }, default: 2, verified: Verified::Ok },
            ParamDef { id: concat!("lfo_looping_", $n), name: concat!("LFO", $n, " Looping"), group: Group::Lfo($n), nrpn: 103 + $i, legacy_cc: None, kind: Kind::Choice { max: 1 }, default: 1, verified: Verified::Ok },
            ParamDef { id: concat!("lfo_retrigger_", $n), name: concat!("LFO", $n, " Retrigger"), group: Group::Lfo($n), nrpn: 106 + $i, legacy_cc: None, kind: Kind::Choice { max: 1 }, default: 0, verified: Verified::Ok },
            ParamDef { id: concat!("lfo_clock_sync_", $n), name: concat!("LFO", $n, " Clock Sync"), group: Group::Lfo($n), nrpn: 109 + $i, legacy_cc: None, kind: Kind::Choice { max: 1 }, default: 0, verified: Verified::Ok },
            ParamDef { id: concat!("lfo_rate_", $n), name: concat!("LFO", $n, " Rate"), group: Group::Lfo($n), nrpn: 222 + $i, legacy_cc: Some($rate_cc), kind: Kind::Raw, default: 64, verified: Verified::Ok },
            ParamDef { id: concat!("lfo_depth_", $n), name: concat!("LFO", $n, " Depth"), group: Group::Lfo($n), nrpn: 225 + $i, legacy_cc: Some($depth_cc), kind: Kind::Raw, default: 0, verified: Verified::Ok },
        )* ]
    };
}

/// Operators: `(n, NRPN base, legacy CC: detune, mul, level, attack, decay,
/// sustain level, sustain rate, release)` — pot ids from `constants.h`, except
/// OP3 attack/decay/sustain (pots 8/0/7) which travel as CC 49/50/51 because
/// CC 0/7/8 have standard MIDI meanings (`dumpPreset()` + receive rewrite).
pub static OPS: [ParamDef; 40] = op_entries![
    (1, 2000, 18, 27, 19, 29, 21, 25, 17, 30),
    (2, 3000, 31, 32, 40, 36, 44, 42, 34, 11),
    (3, 4000, 20, 24, 16, 49, 50, 51, 45, 37),
    (4, 5000, 47, 39, 38, 46, 33, 41, 43, 35),
];

/// LFOs: `(n, index, legacy rate CC, legacy depth CC)`.
pub static LFOS: [ParamDef; 18] = lfo_entries![(1, 0, 15, 12), (2, 1, 10, 9), (3, 2, 14, 2)];

/// Everything else that is part of a patch.
pub static GLOBALS: [ParamDef; 16] = [
    ParamDef { id: "algorithm", name: "Algorithm", group: Group::Global, nrpn: 231, legacy_cc: Some(4), kind: Kind::Stepped { steps: 8, shift: 5 }, default: 0, verified: Verified::Ok },
    ParamDef { id: "feedback", name: "Feedback", group: Group::Global, nrpn: 230, legacy_cc: Some(3), kind: Kind::Stepped { steps: 8, shift: 5 }, default: 0, verified: Verified::Ok },
    ParamDef { id: "fat", name: "Fat", group: Group::Global, nrpn: 228, legacy_cc: Some(28), kind: Kind::Raw, default: 0, verified: Verified::Ok },
    // volume: firmware keeps `vol = 128 - (raw >> 1)` and dumps `(128 - vol) << 1`, so bit 0 never exists (v5.0 `pots.cpp`, `sysex.cpp`).
    ParamDef { id: "volume", name: "Volume", group: Group::Global, nrpn: 229, legacy_cc: Some(7), kind: Kind::Stepped { steps: 128, shift: 1 }, default: 127, verified: Verified::Ok },
    // Default 147, not the firmware's 128: measured 2026-12-10, 147 puts MUL
    // x1/x2/x4/x8 on octaves of the MIDI note (x8 in unison); 128 is 82 cents flat.
    ParamDef { id: "fine_tune", name: "Fine Tune", group: Group::Global, nrpn: 220, legacy_cc: None, kind: Kind::Raw, default: 147, verified: Verified::Ok },
    // glide: `glide = data >> 4` (0–15), dumped as `glide << 4` (v5.0 `pots.cpp` KNOB_FAT with voiceHeld).
    ParamDef { id: "glide", name: "Glide", group: Group::Global, nrpn: 221, legacy_cc: None, kind: Kind::Stepped { steps: 16, shift: 4 }, default: 0, verified: Verified::Ok },
    ParamDef { id: "note_priority", name: "Note Priority", group: Group::Global, nrpn: 232, legacy_cc: None, kind: Kind::Choice { max: 2 }, default: 2, verified: Verified::Ok },
    ParamDef { id: "voice_mode", name: "Voice Mode", group: Group::Global, nrpn: 208, legacy_cc: None, kind: Kind::Choice { max: 5 }, default: 0, verified: Verified::Ok },
    ParamDef { id: "octave_offset", name: "Octave Offset", group: Group::Global, nrpn: 209, legacy_cc: None, kind: Kind::Choice { max: 3 }, default: 0, verified: Verified::Ok },
    ParamDef { id: "arp_mode", name: "Arp Mode", group: Group::Arp, nrpn: 300, legacy_cc: None, kind: Kind::Choice { max: 7 }, default: 0, verified: Verified::Ok },
    ParamDef { id: "arp_clock_sync", name: "Arp Clock Sync", group: Group::Arp, nrpn: 301, legacy_cc: None, kind: Kind::Choice { max: 1 }, default: 0, verified: Verified::Ok },
    ParamDef { id: "arp_rate", name: "Arp Rate", group: Group::Arp, nrpn: 302, legacy_cc: Some(6), kind: Kind::Raw, default: 128, verified: Verified::Ok },
    ParamDef { id: "arp_range", name: "Arp Range", group: Group::Arp, nrpn: 303, legacy_cc: Some(5), kind: Kind::Raw, default: 0, verified: Verified::Ok },
    ParamDef { id: "vibrato_clock_sync", name: "Vibrato Clock Sync", group: Group::Vibrato, nrpn: 500, legacy_cc: None, kind: Kind::Choice { max: 1 }, default: 0, verified: Verified::Ok },
    ParamDef { id: "vibrato_rate", name: "Vibrato Rate", group: Group::Vibrato, nrpn: 501, legacy_cc: Some(48), kind: Kind::Raw, default: 64, verified: Verified::Ok },
    ParamDef { id: "vibrato_depth", name: "Vibrato Depth", group: Group::Vibrato, nrpn: 502, legacy_cc: Some(13), kind: Kind::Raw, default: 0, verified: Verified::Ok },
];

/// LFO link targets: the firmware's pot numbering (v5.0 `NRPN.md` "LFO Link
/// Target Pots", `nrpn.cpp` `linked[lfo][targetPot]`, 0–50 with gaps) mapped
/// to registry ids. A link is written as `NRPN 1000+lfo = pot * 2 + linked`
/// and read back the same way from the dump; it lives in RAM, not EEPROM.
/// Note the firmware's block order (OP1, OP3, OP2, OP4) and that sustain
/// rate precedes sustain level, unlike the NRPN layout. Volume, fine tune
/// and glide cannot be targets.
pub static LFO_LINK_POTS: [(u8, &str); 45] = [
    (0, "op_detune_1"), (1, "op_mul_1"), (2, "op_level_1"), (4, "op_attack_1"), (5, "op_decay_1"),
    (6, "op_sustain_rate_1"), (7, "op_sustain_level_1"), (8, "op_release_1"),
    (9, "op_detune_3"), (10, "op_mul_3"), (11, "op_level_3"), (13, "op_attack_3"), (14, "op_decay_3"),
    (15, "op_sustain_rate_3"), (16, "op_sustain_level_3"), (17, "op_release_3"),
    (18, "op_detune_2"), (19, "op_mul_2"), (20, "op_level_2"), (22, "op_attack_2"), (23, "op_decay_2"),
    (24, "op_sustain_rate_2"), (25, "op_sustain_level_2"), (26, "op_release_2"),
    (27, "op_detune_4"), (28, "op_mul_4"), (29, "op_level_4"), (31, "op_attack_4"), (32, "op_decay_4"),
    (33, "op_sustain_rate_4"), (34, "op_sustain_level_4"), (35, "op_release_4"),
    (36, "lfo_rate_1"), (37, "lfo_depth_1"), (38, "lfo_rate_2"), (39, "lfo_depth_2"),
    (40, "lfo_rate_3"), (41, "lfo_depth_3"), (42, "algorithm"), (43, "feedback"),
    (46, "arp_rate"), (47, "arp_range"), (48, "vibrato_rate"), (49, "vibrato_depth"), (50, "fat"),
];

/// Registry id for an LFO link target pot, if the pot exists.
pub fn lfo_link_target(pot: u8) -> Option<&'static str> {
    LFO_LINK_POTS.iter().find(|(p, _)| *p == pot).map(|(_, id)| *id)
}

/// The pot an LFO link would use to reach this registry id, if any.
pub fn lfo_link_pot(id: &str) -> Option<u8> {
    LFO_LINK_POTS.iter().find(|(_, i)| *i == id).map(|(p, _)| *p)
}

/// Protocol entries that are deliberately **not** plugin parameters
/// (ARCHITECTURE decision 7): EEPROM-backed device settings, commands, and
/// P2 features. Listed so the registry is the complete protocol map.
pub static EXCLUDED: [ParamDef; 18] = [
    ParamDef { id: "cmd_dump", name: "Dump Settings", group: Group::Device, nrpn: 10, legacy_cc: None, kind: Kind::Raw, default: 0, verified: Verified::Excluded },
    ParamDef { id: "dev_midi_feedback", name: "MIDI Feedback (display)", group: Group::Device, nrpn: 11, legacy_cc: None, kind: Kind::Choice { max: 1 }, default: 0, verified: Verified::Excluded },
    ParamDef { id: "cmd_program_change", name: "Program Change", group: Group::Device, nrpn: 20, legacy_cc: None, kind: Kind::Raw, default: 0, verified: Verified::Excluded },
    ParamDef { id: "dev_lfo1_velocity", name: "LFO1 Velocity", group: Group::Device, nrpn: 112, legacy_cc: None, kind: Kind::Choice { max: 1 }, default: 0, verified: Verified::Excluded },
    ParamDef { id: "dev_lfo2_modwheel", name: "LFO2 Mod Wheel", group: Group::Device, nrpn: 113, legacy_cc: None, kind: Kind::Choice { max: 1 }, default: 0, verified: Verified::Excluded },
    ParamDef { id: "dev_lfo3_aftertouch", name: "LFO3 Aftertouch", group: Group::Device, nrpn: 114, legacy_cc: None, kind: Kind::Choice { max: 1 }, default: 0, verified: Verified::Excluded },
    ParamDef { id: "dev_brightness", name: "Brightness", group: Group::Device, nrpn: 200, legacy_cc: None, kind: Kind::Choice { max: 15 }, default: 15, verified: Verified::Excluded },
    ParamDef { id: "dev_midi_thru", name: "MIDI Thru", group: Group::Device, nrpn: 201, legacy_cc: None, kind: Kind::Choice { max: 1 }, default: 0, verified: Verified::Excluded },
    ParamDef { id: "dev_pickup_mode", name: "Pickup Mode", group: Group::Device, nrpn: 202, legacy_cc: None, kind: Kind::Choice { max: 1 }, default: 0, verified: Verified::Excluded },
    ParamDef { id: "dev_stereo_ch3", name: "Stereo Channel 3", group: Group::Device, nrpn: 203, legacy_cc: None, kind: Kind::Choice { max: 1 }, default: 0, verified: Verified::Excluded },
    ParamDef { id: "dev_mpe", name: "MPE Mode", group: Group::Device, nrpn: 204, legacy_cc: None, kind: Kind::Choice { max: 1 }, default: 0, verified: Verified::Excluded },
    ParamDef { id: "dev_fat_spread", name: "Fat Spread", group: Group::Device, nrpn: 205, legacy_cc: None, kind: Kind::Choice { max: 1 }, default: 0, verified: Verified::Excluded },
    ParamDef { id: "dev_ignore_preset_volume", name: "Ignore Preset Volume", group: Group::Device, nrpn: 206, legacy_cc: None, kind: Kind::Choice { max: 1 }, default: 0, verified: Verified::Excluded },
    ParamDef { id: "dev_fat_mode", name: "Fat Mode", group: Group::Device, nrpn: 207, legacy_cc: None, kind: Kind::Choice { max: 1 }, default: 0, verified: Verified::Excluded },
    ParamDef { id: "cmd_arp_set_step", name: "Arp Set Step", group: Group::Device, nrpn: 304, legacy_cc: None, kind: Kind::Raw, default: 0, verified: Verified::Excluded },
    ParamDef { id: "lfo_link_1", name: "LFO1 Link", group: Group::Device, nrpn: 1000, legacy_cc: None, kind: Kind::Raw, default: 0, verified: Verified::Excluded },
    ParamDef { id: "lfo_link_2", name: "LFO2 Link", group: Group::Device, nrpn: 1001, legacy_cc: None, kind: Kind::Raw, default: 0, verified: Verified::Excluded },
    ParamDef { id: "lfo_link_3", name: "LFO3 Link", group: Group::Device, nrpn: 1002, legacy_cc: None, kind: Kind::Raw, default: 0, verified: Verified::Excluded },
];

/// Every patch parameter, in scheduler slot order. Built once.
pub fn patch() -> &'static [ParamDef] {
    use std::sync::OnceLock;
    static PATCH: OnceLock<Vec<ParamDef>> = OnceLock::new();
    PATCH.get_or_init(|| {
        OPS.iter()
            .chain(GLOBALS.iter())
            .chain(LFOS.iter())
            .copied()
            .collect()
    })
}

/// Number of patch parameters (scheduler slots).
pub const PATCH_LEN: usize = 40 + 16 + 18;

pub fn by_id(id: &str) -> Option<&'static ParamDef> {
    patch().iter().find(|d| d.id == id)
}

pub fn slot_of(id: &str) -> Option<usize> {
    patch().iter().position(|d| d.id == id)
}

/// Look a definition up or panic with the id — used while building the
/// parameter structs, where a typo must fail loudly.
pub fn def(id: &str) -> &'static ParamDef {
    by_id(id).unwrap_or_else(|| panic!("registry: no parameter {id:?}"))
}

// ── display helpers (SPEC §11: musical meaning next to raw values) ───────

/// YM2612 MUL register → frequency multiplier (0 means ×0.5).
pub fn mul_factor(step: i32) -> f32 {
    if step <= 0 {
        0.5
    } else {
        step as f32
    }
}

/// Cents above the carrier for a MUL step.
pub fn mul_cents(step: i32) -> f32 {
    1200.0 * mul_factor(step).log2()
}

/// `"x3 +19st +2c"` — factor, nearest semitones, deviation (fmscope §6.2 rule).
pub fn mul_label(step: i32) -> String {
    let cents = mul_cents(step);
    let semis = (cents / 100.0).round() as i32;
    let dev = (cents - semis as f32 * 100.0).round() as i32;
    let f_txt = if step <= 0 { "0.5".to_string() } else { format!("{}", step) };
    if dev == 0 {
        format!("x{f_txt} {semis:+}st")
    } else {
        format!("x{f_txt} {semis:+}st {dev:+}c")
    }
    .replace("+0st", "0st")
}

/// Short form for the slider's value box: `"x0.5"`, `"x1"` … `"x15"` (≤ 4
/// chars, so the box never widens the row). The long form stays in
/// `mul_label()` for the "sent MUL" status line.
pub fn mul_short(step: i32) -> String {
    if step <= 0 {
        "x0.5".to_string()
    } else {
        format!("x{}", step.min(15))
    }
}

pub fn mul_parse(s: &str) -> Option<i32> {
    let s = s.trim().trim_start_matches('x');
    let num: String = s.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    let f: f32 = num.parse().ok()?;
    if f < 0.75 {
        Some(0)
    } else {
        Some((f.round() as i32).clamp(1, 15))
    }
}

// ── absolute pitch (measured, not derived) ───────────────────────────────

/// Where an operator sounds relative to the MIDI note played, in cents, with
/// MUL x1, Fine Tune 0 and Octave Offset 0. Measured 2026-12-10 on a MKII
/// running the 5.3 echo-fix build (pitch code unchanged since 5.0), MIDI 81
/// (880 Hz) held, one carrier, read with fmscope: x1/fine 128 = 104.9 Hz,
/// x8/fine 128 = 839.7 Hz, x7/fine 207 = 886.1 Hz. The three agree within
/// 1 cent on a ratio of 0.07939, i.e. 3 octaves and 786 cents down.
pub const PITCH_BASE_CENTS: f32 = -4386.0;

/// Fine Tune 0..=255 multiplies the frequency by 1..=2 (`updateFine()`:
/// `finey = 1 + fine / 255`): a whole octave, not a few cents.
pub fn fine_factor(fine: i32) -> f32 {
    1.0 + fine.clamp(0, 255) as f32 / 255.0
}

/// Cents between an operator's pitch and the MIDI note played. Each Octave
/// Offset step is two octaves (the firmware adds it twice). Detune is left out.
pub fn pitch_vs_midi_cents(mul_step: i32, fine: i32, octave_offset: i32) -> f32 {
    PITCH_BASE_CENTS
        + mul_cents(mul_step)
        + 1200.0 * fine_factor(fine).log2()
        + 2400.0 * octave_offset.clamp(0, 3) as f32
}

/// How far from the MIDI note, in the units a player counts in: whole
/// octaves, then semitones in the same direction (0..=11, so a fifth up is
/// `+7 st`, never "an octave minus five"), and the cents left over (-50..=+50).
pub fn pitch_vs_midi_parts(cents: f32) -> (i32, i32, i32) {
    let semis_total = (cents / 100.0).round() as i32;
    let left = (cents - semis_total as f32 * 100.0).round() as i32;
    // Integer division truncates towards zero: both parts keep the sign.
    (semis_total / 12, semis_total % 12, left)
}

/// Leftover cents below this are not worth a place in the label.
pub const IN_TUNE_CENTS: i32 = 5;

/// `"same note"`, `"-3 oct"`, `"+4 st"`, `"+1 oct +1 st"`; leftover cents of
/// 5 or more are appended (`"+0 oct +12c"` reads `"same note +12c"`).
pub fn pitch_vs_midi_label(cents: f32) -> String {
    let (oct, st, left) = pitch_vs_midi_parts(cents);
    let mut text = match (oct, st) {
        (0, 0) => "same note".to_string(),
        (o, 0) => format!("{o:+} oct"),
        (0, s) => format!("{s:+} st"),
        (o, s) => format!("{o:+} oct {s:+} st"),
    };
    if left.abs() >= IN_TUNE_CENTS {
        text.push_str(&format!(" {left:+}c"));
    }
    text
}

/// On an octave of the MIDI note (any number of octaves away), within a few cents.
pub fn pitch_on_octave(cents: f32) -> bool {
    let (_, st, left) = pitch_vs_midi_parts(cents);
    st == 0 && left.abs() < IN_TUNE_CENTS
}

/// The Fine Tune value that puts `mul_step` exactly on an octave of the MIDI
/// note, if there is one in range.
pub fn fine_for_octave(mul_step: i32, octave_offset: i32) -> Option<i32> {
    let at_zero = pitch_vs_midi_cents(mul_step, 0, octave_offset);
    // Fine adds 0..=1200 cents; aim for the next octave boundary at or above.
    let need = (-at_zero).rem_euclid(1200.0);
    let fine = ((2f32.powf(need / 1200.0) - 1.0) * 255.0).round() as i32;
    (0..=255).contains(&fine).then_some(fine)
}

// ── chords from the harmonic series ──────────────────────────────────────

/// A chord spelled as operator multipliers: with every operator heard
/// (algorithm 8) the MULs are harmonics of one fundamental, so 8:10:12 is a
/// major triad in just intonation. `root` is the MUL that carries the chord's
/// root and `fine` the Fine Tune that puts that MUL on an octave of the MIDI
/// note (`fine_for_octave`).
pub struct Chord {
    pub name: &'static str,
    pub what: &'static str,
    /// MUL steps for operators 1..=4. Three-note chords double the root.
    pub mul: [i32; 4],
    pub root: i32,
    pub fine: i32,
}

/// Chords reachable with MUL 1..=15, avoiding 11 and 13 (a quarter tone off
/// any key). No minor seventh, augmented or sixth chord: they need 16 and up.
pub static CHORDS: [Chord; 10] = [
    Chord { name: "maj", what: "major triad, root doubled an octave down", mul: [4, 8, 10, 12], root: 8, fine: 147 },
    Chord { name: "maj7", what: "major seventh", mul: [8, 10, 12, 15], root: 8, fine: 147 },
    Chord { name: "7", what: "dominant seventh (the seventh is the natural one, 31 cents flat)", mul: [8, 10, 12, 14], root: 8, fine: 147 },
    Chord { name: "add9", what: "major triad with the ninth", mul: [8, 9, 10, 12], root: 8, fine: 147 },
    Chord { name: "sus2", what: "suspended second, root doubled an octave down", mul: [4, 8, 9, 12], root: 8, fine: 147 },
    Chord { name: "5", what: "power chord over three octaves", mul: [2, 4, 8, 12], root: 8, fine: 147 },
    Chord { name: "min", what: "minor triad, root doubled an octave down", mul: [5, 10, 12, 15], root: 10, fine: 66 },
    Chord { name: "min-", what: "darker minor triad (6:7:9), root doubled; sounds an octave below the key", mul: [3, 6, 7, 9], root: 6, fine: 13 },
    Chord { name: "sus4", what: "suspended fourth, root doubled; sounds an octave below the key", mul: [3, 6, 8, 9], root: 6, fine: 13 },
    Chord { name: "dim", what: "diminished triad (5:6:7), root doubled an octave up", mul: [5, 6, 7, 10], root: 5, fine: 66 },
];

/// Detune pot steps map through the firmware's `detuneFix[]` to DT
/// registers 7,6,5,4,0,1,2,3 = −3 −2 −1 −0 +0 +1 +2 +3.
pub const DETUNE_LABELS: [&str; 8] = ["-3", "-2", "-1", "-0", "+0", "+1", "+2", "+3"];

pub fn detune_parse(s: &str) -> Option<i32> {
    let s = s.trim();
    DETUNE_LABELS
        .iter()
        .position(|l| *l == s)
        .map(|p| p as i32)
        .or_else(|| s.parse::<i32>().ok().map(|v| (v + 4).clamp(0, 7)))
}

pub const ENV_MODE_NAMES: [&str; 3] = ["Off", "Forward", "Ping Pong"];
pub const LFO_SHAPE_NAMES: [&str; 9] = [
    "Square", "Inv Square", "Triangle", "Saw", "Inv Saw", "Random 2", "Random 3", "Random 4", "Random 5",
];
pub const NOTE_PRIORITY_NAMES: [&str; 3] = ["Lowest", "Highest", "Last"];
pub const VOICE_MODE_NAMES: [&str; 6] = ["Poly 12", "Wide 6", "Dual Ch3", "Unison", "Wide 4", "Wide 3"];
pub const ARP_MODE_NAMES: [&str; 8] = [
    "Off", "Up", "Down", "Up/Down", "Random 1", "Random 2", "Sequence 1", "Sequence 2",
];

#[cfg(test)]
mod tests {
    #[test]
    fn chords_are_playable_and_rooted_on_the_key() {
        for c in super::CHORDS.iter() {
            assert!(c.mul.contains(&c.root), "{}: root x{} is not one of its notes", c.name, c.root);
            for m in c.mul {
                assert!((1..=15).contains(&m) && m != 11 && m != 13, "{}: x{m}", c.name);
            }
            // The root lands on an octave of the MIDI note with the stated Fine Tune.
            let cents = super::pitch_vs_midi_cents(c.root, c.fine, 0);
            assert!(super::pitch_on_octave(cents), "{}: root is {} off", c.name, super::pitch_vs_midi_label(cents));
            assert_eq!(super::fine_for_octave(c.root, 0), Some(c.fine), "{}", c.name);
        }
        // Spot checks against equal temperament: semitones above the root.
        let st = |c: &super::Chord| -> Vec<i32> {
            let mut v: Vec<i32> = c.mul.iter().map(|m| ((1200.0 * (*m as f32 / c.root as f32).log2()) / 100.0).round() as i32).map(|s| s.rem_euclid(12)).collect();
            v.sort();
            v.dedup();
            v
        };
        let by = |n: &str| super::CHORDS.iter().find(|c| c.name == n).unwrap();
        assert_eq!(st(by("maj")), [0, 4, 7]);
        assert_eq!(st(by("maj7")), [0, 4, 7, 11]);
        assert_eq!(st(by("7")), [0, 4, 7, 10]);
        assert_eq!(st(by("add9")), [0, 2, 4, 7]);
        assert_eq!(st(by("sus2")), [0, 2, 7]);
        assert_eq!(st(by("5")), [0, 7]);
        assert_eq!(st(by("min")), [0, 3, 7]);
        assert_eq!(st(by("min-")), [0, 3, 7]);
        assert_eq!(st(by("sus4")), [0, 5, 7]);
        assert_eq!(st(by("dim")), [0, 3, 6]);
    }

    #[test]
    fn pitch_matches_the_three_measurements() {
        // MIDI 81 = 880 Hz held; fmscope readings from 2026-12-10.
        for (mul, fine, hz) in [(1, 128, 104.9_f32), (8, 128, 839.7), (7, 207, 886.1)] {
            let measured = 1200.0 * (hz / 880.0).log2();
            let model = super::pitch_vs_midi_cents(mul, fine, 0);
            assert!((measured - model).abs() < 2.0, "x{mul} fine {fine}: {measured} vs {model}");
        }
        assert_eq!(super::pitch_vs_midi_label(super::pitch_vs_midi_cents(7, 207, 0)), "same note +12c");
        assert_eq!(super::pitch_vs_midi_label(super::pitch_vs_midi_cents(1, 128, 0)), "-3 oct -1 st +18c");
        // One octave-offset step is two octaves.
        assert_eq!(super::pitch_vs_midi_label(super::pitch_vs_midi_cents(1, 128, 1)), "-1 oct -1 st +18c");
        // Plain cases read without numbers to decode.
        assert_eq!(super::pitch_vs_midi_label(0.0), "same note");
        assert_eq!(super::pitch_vs_midi_label(-3600.0), "-3 oct");
        assert_eq!(super::pitch_vs_midi_label(401.0), "+4 st");
        assert_eq!(super::pitch_vs_midi_label(1103.0), "+11 st");
        assert_eq!(super::pitch_vs_midi_label(700.0), "+7 st");
        assert_eq!(super::pitch_vs_midi_label(1300.0), "+1 oct +1 st");
        assert_eq!(super::pitch_vs_midi_label(-1300.0), "-1 oct -1 st");
        assert!(super::pitch_on_octave(-2398.0) && !super::pitch_on_octave(401.0) && !super::pitch_on_octave(12.0));
    }

    #[test]
    fn fine_that_lands_on_an_octave() {
        // Powers of two share one value; x7 needs its own.
        let f8 = super::fine_for_octave(8, 0).unwrap();
        assert_eq!(super::fine_for_octave(1, 0), Some(f8));
        assert_eq!(super::fine_for_octave(4, 0), Some(f8));
        assert!((146..=148).contains(&f8), "{f8}");
        let f7 = super::fine_for_octave(7, 0).unwrap();
        assert!((203..=205).contains(&f7), "{f7}");
        for mul in 0..16 {
            let fine = super::fine_for_octave(mul, 0).unwrap();
            let c = super::pitch_vs_midi_cents(mul, fine, 0);
            let off = c - (c / 1200.0).round() * 1200.0;
            assert!(off.abs() < 4.0, "x{mul} fine {fine}: {off}");
        }
    }

    #[test]
    fn lfo_link_pots_name_real_slots_and_cover_the_dump() {
        use super::*;
        let mut seen = std::collections::HashSet::new();
        for (pot, id) in LFO_LINK_POTS.iter() {
            assert!(*pot <= 50, "{id}: pot {pot}");
            assert!(seen.insert(*pot), "pot {pot} listed twice");
            assert!(patch().iter().any(|d| d.id == *id), "{id} is not a patch slot");
        }
        // 45 rows per LFO in every dump measured (2026-09-09), 45 targets here.
        assert_eq!(LFO_LINK_POTS.len(), 45);
        assert_eq!(lfo_link_target(10), Some("op_mul_3"));
        assert_eq!(lfo_link_pot("fat"), Some(50));
        for id in ["volume", "fine_tune", "glide"] {
            assert_eq!(lfo_link_pot(id), None, "{id} is not linkable");
        }
    }

    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn table_is_consistent() {
        let p = patch();
        assert_eq!(p.len(), PATCH_LEN);
        let ids: BTreeSet<_> = p.iter().map(|d| d.id).collect();
        assert_eq!(ids.len(), p.len(), "duplicate ids");
        let nrpns: BTreeSet<_> = p.iter().map(|d| d.nrpn).collect();
        assert_eq!(nrpns.len(), p.len(), "duplicate NRPN numbers");
        let ccs: Vec<u8> = p.iter().filter_map(|d| d.legacy_cc).collect();
        let cc_set: BTreeSet<_> = ccs.iter().collect();
        assert_eq!(ccs.len(), cc_set.len(), "duplicate legacy CCs");
        // Excluded entries must not collide with patch NRPNs either.
        for e in EXCLUDED.iter() {
            assert!(!nrpns.contains(&e.nrpn), "{} in both tables", e.nrpn);
        }
        for d in p {
            assert!(
                (d.default as i32) <= d.max_plain(),
                "{}: default {} > max {}",
                d.id,
                d.default,
                d.max_plain()
            );
            // Stepped raw values must stay within 8 bits.
            assert!(d.to_raw(d.max_plain()) as i32 >= d.max_plain());
            assert_eq!(d.from_raw(d.to_raw(d.max_plain())), d.max_plain());
        }
    }

    #[test]
    fn firmware_facts() {
        // NRPN.md: OP2 Attack = 3003; MUL of OP1 = 2001 (P0 fixture).
        assert_eq!(def("op_attack_2").nrpn, 3003);
        assert_eq!(def("op_mul_1").nrpn, 2001);
        // P0 Q9: raw 16 → MUL 1, raw 31 → MUL 1, raw 32 → MUL 2.
        let m = def("op_mul_1");
        assert_eq!(m.from_raw(16), 1);
        assert_eq!(m.from_raw(31), 1);
        assert_eq!(m.from_raw(32), 2);
        assert_eq!(m.to_raw(1), 16);
        // Legacy CC 27 carries raw >> 1.
        assert_eq!(m.legacy_cc_value(2), Some((27, 16)));
        // Algorithm 8 steps, feedback 8 steps, level 128 steps.
        assert_eq!(def("algorithm").max_plain(), 7);
        assert_eq!(def("op_level_3").to_raw(127), 254);
        assert_eq!(def("op_level_3").legacy_cc, Some(16));
    }

    #[test]
    fn labels() {
        assert_eq!(mul_label(0), "x0.5 -12st");
        assert_eq!(mul_label(1), "x1 0st");
        assert_eq!(mul_label(2), "x2 +12st");
        assert_eq!(mul_label(3), "x3 +19st +2c");
        assert_eq!(mul_parse("x3 +19st +2c"), Some(3));
        assert_eq!(mul_short(0), "x0.5");
        assert_eq!(mul_short(1), "x1");
        assert_eq!(mul_short(15), "x15");
        for step in 0..16 {
            assert_eq!(mul_parse(&mul_short(step)), Some(step), "short form round-trips");
            assert!(mul_short(step).len() <= 4);
        }
        assert_eq!(mul_parse("0.5"), Some(0));
        assert_eq!(mul_parse("15"), Some(15));
        assert_eq!(detune_parse("-3"), Some(0));
        assert_eq!(detune_parse("+0"), Some(4));
        assert_eq!(detune_parse("+3"), Some(7));
    }
}

#[cfg(test)]
mod dump {
    use super::*;
    #[test]
    #[ignore]
    fn dump_default_patch() {
        for d in patch() {
            println!(
                "{:>22}  nrpn {:>4}  plain {:>3}  raw {:>3}",
                d.id,
                d.nrpn,
                d.default,
                d.to_raw(d.default as i32)
            );
        }
    }
}
