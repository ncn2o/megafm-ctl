//! Music-layer conversions: MUL ↔ cents, pitch classes, note names.
//!
//! Ported verbatim from fmscope `src/analysis/music.rs` (ncn2o/fmscope @
//! `6f9ce36`, 2026-09-09) so both plugins compute from the same source;
//! fmscope switches to this module at the workspace merge (Controller SPEC
//! §0). Everything is computed, nothing is table-driven.

/// Deviations beyond this many cents from the nearest equal-tempered pitch
/// are flagged in the UI.
pub const OFF_GRID_CENTS: f32 = 25.0;

// ASCII accidentals on purpose: egui's bundled fonts have no glyphs for
// U+266D/U+266F (♭/♯), they would render as boxes.
const NOTE_NAMES: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];

/// Interval label of a pitch class relative to the root (root = 0).
pub const INTERVAL_NAMES: [&str; 12] = [
    "R", "b2", "2", "b3", "3", "4", "#4", "5", "b6", "6", "b7", "7",
];

/// Operator multiplier represented by grid point `k` (1-based, half units:
/// `k = 1` is MUL 0.5, `k = 2` is MUL 1 … `k = 30` is MUL 15).
#[inline]
pub fn mul_of_k(k: usize) -> f32 {
    k as f32 * 0.5
}

/// Cents above the root for a given multiplier.
#[inline]
pub fn cents_of_mul(mul: f32) -> f32 {
    1200.0 * mul.log2()
}

/// Nearest equal-tempered semitone offset (may be negative for MUL 0.5).
#[inline]
pub fn semitones_of_cents(cents: f32) -> i32 {
    (cents / 100.0).round() as i32
}

/// Deviation from the nearest equal-tempered pitch, in cents.
#[inline]
pub fn deviation_cents(cents: f32) -> f32 {
    cents - semitones_of_cents(cents) as f32 * 100.0
}

#[inline]
pub fn is_off_grid(deviation: f32) -> bool {
    deviation.abs() > OFF_GRID_CENTS
}

/// Pitch class (0..12) relative to the root.
#[inline]
pub fn pitch_class_of_cents(cents: f32) -> usize {
    semitones_of_cents(cents).rem_euclid(12) as usize
}

/// `f0 = 440 * 2^((note - 69) / 12)`.
#[inline]
pub fn freq_of_midi(note: i32) -> f32 {
    440.0 * 2f32.powf((note - 69) as f32 / 12.0)
}

/// Fractional MIDI note of a frequency.
#[inline]
pub fn midi_of_freq(f: f32) -> f32 {
    69.0 + 12.0 * (f / 440.0).log2()
}

/// `(nearest note, cents offset)` of a frequency.
pub fn nearest_note(f: f32) -> (i32, f32) {
    let m = midi_of_freq(f);
    let n = m.round();
    (n as i32, (m - n) * 100.0)
}

/// Scientific pitch name, e.g. `48 → "C3"`, `69 → "A4"`.
pub fn note_name(midi: i32) -> String {
    let pc = midi.rem_euclid(12) as usize;
    let octave = midi.div_euclid(12) - 1;
    format!("{}{}", NOTE_NAMES[pc], octave)
}

/// Aggregate grid energies into 12 pitch-class bins relative to the root.
/// `mags` are linear amplitudes indexed by `k - 1`; energy is `mag²`.
pub fn aggregate_pitch_classes(mags: &[f32], valid: &[bool], out: &mut [f32; 12]) {
    out.fill(0.0);
    for (i, (&m, &v)) in mags.iter().zip(valid).enumerate() {
        if !v {
            continue;
        }
        let cents = cents_of_mul(mul_of_k(i + 1));
        out[pitch_class_of_cents(cents)] += m * m;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32, tol: f32) -> bool {
        (a - b).abs() <= tol
    }

    #[test]
    fn mul_table_matches_spec() {
        // (mul, cents, deviation) rows from fmscope SPEC §6.1
        let rows = [
            (0.5, -1200.0, 0.0),
            (1.0, 0.0, 0.0),
            (2.0, 1200.0, 0.0),
            (3.0, 1902.0, 2.0),
            (5.0, 2786.0, -14.0),
            (7.0, 3369.0, -31.0),
            (9.0, 3804.0, 4.0),
            // MUL 11 sits mid-way between P4 and #4; the §6.2 rounding rule
            // gives #4, −49¢.
            (11.0, 4151.0, -49.0),
            (13.0, 4441.0, 41.0),
            (15.0, 4688.0, -12.0),
        ];
        for (mul, cents, dev) in rows {
            let c = cents_of_mul(mul);
            assert!(close(c, cents, 0.6), "mul {mul}: cents {c} vs {cents}");
            assert!(close(deviation_cents(c), dev, 0.6), "mul {mul}: dev");
        }
        assert!(is_off_grid(deviation_cents(cents_of_mul(7.0))));
        assert!(is_off_grid(deviation_cents(cents_of_mul(11.0))));
        assert!(is_off_grid(deviation_cents(cents_of_mul(13.0))));
        assert!(!is_off_grid(deviation_cents(cents_of_mul(5.0))));
    }

    #[test]
    fn pitch_classes() {
        assert_eq!(pitch_class_of_cents(cents_of_mul(0.5)), 0);
        assert_eq!(pitch_class_of_cents(cents_of_mul(3.0)), 7); // P5
        assert_eq!(pitch_class_of_cents(cents_of_mul(5.0)), 4); // M3
        assert_eq!(pitch_class_of_cents(cents_of_mul(7.0)), 10); // m7
        assert_eq!(pitch_class_of_cents(cents_of_mul(11.0)), 6); // #4
    }

    #[test]
    fn names_and_frequencies() {
        assert_eq!(note_name(48), "C3");
        assert_eq!(note_name(69), "A4");
        assert_eq!(note_name(70), "A#4");
        assert_eq!(note_name(0), "C-1");
        assert!(close(freq_of_midi(48), 130.81, 0.01));
        assert!(close(freq_of_midi(69), 440.0, 1e-3));
        let (n, c) = nearest_note(freq_of_midi(48) * 1.02);
        assert_eq!(n, 48);
        assert!(c > 30.0 && c < 40.0, "cents {c}");
    }

    #[test]
    fn aggregation_sums_energy_by_pitch_class() {
        let mut mags = [0.0f32; 8];
        let valid = [true; 8];
        mags[1] = 1.0; // k=2, MUL 1 → R
        mags[3] = 0.5; // k=4, MUL 2 → R
        mags[5] = 0.25; // k=6, MUL 3 → 5
        let mut out = [0.0; 12];
        aggregate_pitch_classes(&mags, &valid, &mut out);
        assert!(close(out[0], 1.25, 1e-6));
        assert!(close(out[7], 0.0625, 1e-6));
        assert_eq!(out.iter().filter(|&&e| e > 0.0).count(), 2);
    }

    #[test]
    fn registry_mul_helpers_agree_with_music() {
        // registry::mul_cents(step) and cents_of_mul(mul) are the same
        // function on different inputs; pin it so nobody drifts.
        for step in 0..=15 {
            let mul = if step == 0 { 0.5 } else { step as f32 };
            assert!(close(crate::registry::mul_cents(step), cents_of_mul(mul), 1e-3));
        }
    }
}
