//! Scenes (ARCHITECTURE decision 25): up to [`SCENES`] stored sets of patch
//! values, recalled by the automatable `scene` parameter.
//!
//! A scene is a layer over the host parameters, not a write into them: on a
//! scene change every slot the scene holds takes the scene's value, and the
//! scheduler sends whatever differs from what it last sent. No host gesture,
//! so Bitwig records no undo entry and nothing is recorded as automation.
//!
//! "Last touched wins": a slot stays on its scene value until its host
//! parameter's Base changes (automation, a GUI edit, Follow writing a panel
//! move), until the panel reports it (Follow on), until Take from MEGAfm,
//! or until the scene goes back to Off (0). Bitwig modulation is not a
//! touch: the caller passes Base as `host` and adds the modulation offset
//! to the held value itself (`lib.rs` `scene_with_modulation`).
//!
//! Pure: no nih-plug types, no allocation after construction. `step()` runs
//! on the audio thread.

use crate::registry::PATCH_LEN;

/// Number of scene slots (the `scene` parameter is 0 = Off, 1..=SCENES).
pub const SCENES: usize = 8;

/// No override on this slot.
pub const NONE: i32 = -1;

pub struct SceneLayer {
    /// Per slot: the plain value a scene holds it at, or [`NONE`].
    held: [i32; PATCH_LEN],
    /// Host plain value per slot as of the previous block.
    prev_host: [i32; PATCH_LEN],
    /// Scene parameter value as of the previous block.
    prev_scene: i32,
}

/// What changed this block, from outside the layer.
#[derive(Clone, Copy, Debug, Default)]
pub struct StepIn {
    /// Value of the `scene` parameter now.
    pub scene: i32,
    /// Apply the current scene again even though the parameter did not
    /// move (the user clicked the scene that is already selected).
    pub reapply: bool,
    /// Drop every override (Take from MEGAfm).
    pub drop_all: bool,
}

impl SceneLayer {
    pub fn new() -> Self {
        Self { held: [NONE; PATCH_LEN], prev_host: [0; PATCH_LEN], prev_scene: 0 }
    }

    /// State was (re)loaded: take the current scene as already applied, with
    /// no host change pending. Called from `initialize()`, before the
    /// scheduler is seeded from [`SceneLayer::plain`] (SPEC §10: nothing is
    /// sent on load).
    pub fn seed(&mut self, host: impl Fn(usize) -> i32, scene: i32, stored: impl Fn(usize, usize) -> Option<i32>) {
        self.held = [NONE; PATCH_LEN];
        for (slot, prev) in self.prev_host.iter_mut().enumerate() {
            *prev = host(slot);
        }
        self.prev_scene = scene;
        self.apply(scene, &stored);
    }

    /// The panel reported `slot` (Follow on): the hardware now holds the
    /// panel's value, so the scene must not send its own back.
    pub fn drop_slot(&mut self, slot: usize) {
        self.held[slot] = NONE;
    }

    /// One block. `host(slot)` is the host's Base (unmodulated) plain value,
    /// `stored(scene, slot)` the stored plain value (scene 1-based).
    pub fn step(&mut self, host: impl Fn(usize) -> i32, input: StepIn, stored: impl Fn(usize, usize) -> Option<i32>) {
        if input.drop_all {
            self.held = [NONE; PATCH_LEN];
        }
        for slot in 0..PATCH_LEN {
            let v = host(slot);
            if v != self.prev_host[slot] {
                self.prev_host[slot] = v;
                self.held[slot] = NONE;
            }
        }
        if input.scene != self.prev_scene || input.reapply {
            self.prev_scene = input.scene;
            self.apply(input.scene, &stored);
        }
    }

    /// Will [`SceneLayer::step`] with `input` apply a scene (or Off)?
    pub fn applies(&self, input: &StepIn) -> bool {
        input.scene != self.prev_scene || input.reapply
    }

    fn apply(&mut self, scene: i32, stored: &impl Fn(usize, usize) -> Option<i32>) {
        if scene <= 0 {
            self.held = [NONE; PATCH_LEN];
            return;
        }
        let n = scene as usize;
        if n > SCENES {
            return;
        }
        // An empty scene (or an empty slot in it) leaves things as they are,
        // so selecting an empty scene and pressing Store copies the current
        // sound into it.
        for (slot, held) in self.held.iter_mut().enumerate() {
            if let Some(v) = stored(n, slot) {
                *held = v;
            }
        }
    }

    /// Plain value the scheduler should send for `slot`.
    #[inline]
    pub fn plain(&self, slot: usize, host: impl Fn(usize) -> i32) -> i32 {
        match self.held[slot] {
            NONE => host(slot),
            v => v,
        }
    }

    /// The override on `slot`, or [`NONE`].
    pub fn held(&self, slot: usize) -> i32 {
        self.held[slot]
    }
}

/// Hardware LFO links on a scene switch from `from` to `to` (0 = Off).
/// Links are not host parameters (decision 22), so there is no layer: the
/// plugin's table itself is set. Returns the table to move to (`None` =
/// leave it) and the new base, the table Off returns to: taken when a scene
/// is entered from Off, so edits made on Off survive a trip through scenes.
pub fn links_for_switch(
    from: i32,
    to: i32,
    current: [u64; 3],
    stored: Option<[u64; 3]>,
    base: Option<[u64; 3]>,
) -> (Option<[u64; 3]>, Option<[u64; 3]>) {
    match (from > 0, to > 0) {
        (false, true) => (stored, Some(current)),
        (true, true) => (stored, base),
        (true, false) => (base, base),
        // Off again (clicked Off while on Off): keep the edits made there.
        (false, false) => (None, base),
    }
}

impl Default for SceneLayer {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Scene 1 holds slot 0 at 50 and slot 1 at 7; scene 2 holds slot 0 at 9;
    /// scene 3 is empty.
    fn stored(n: usize, slot: usize) -> Option<i32> {
        match (n, slot) {
            (1, 0) => Some(50),
            (1, 1) => Some(7),
            (2, 0) => Some(9),
            _ => None,
        }
    }

    fn host(_: usize) -> i32 {
        30
    }

    fn at(scene: i32) -> StepIn {
        StepIn { scene, ..Default::default() }
    }

    #[test]
    fn a_scene_change_overrides_only_the_slots_it_holds() {
        let mut l = SceneLayer::new();
        l.seed(host, 0, stored);
        assert_eq!(l.plain(0, host), 30);
        l.step(host, at(1), stored);
        assert_eq!((l.plain(0, host), l.plain(1, host), l.plain(2, host)), (50, 7, 30));
        l.step(host, at(2), stored);
        assert_eq!((l.plain(0, host), l.plain(1, host)), (9, 7), "scene 2 does not hold slot 1: it stays");
    }

    #[test]
    fn off_returns_every_slot_to_the_host_value() {
        let mut l = SceneLayer::new();
        l.seed(host, 0, stored);
        l.step(host, at(1), stored);
        l.step(host, at(0), stored);
        assert_eq!((l.plain(0, host), l.plain(1, host)), (30, 30));
    }

    #[test]
    fn an_empty_scene_changes_nothing() {
        let mut l = SceneLayer::new();
        l.seed(host, 0, stored);
        l.step(host, at(1), stored);
        l.step(host, at(3), stored);
        assert_eq!(l.plain(0, host), 50);
    }

    #[test]
    fn the_last_touched_wins() {
        let mut l = SceneLayer::new();
        l.seed(host, 0, stored);
        l.step(host, at(1), stored);
        // Automation moves slot 0 afterwards: the host wins on that slot only.
        let moved = |s: usize| if s == 0 { 31 } else { 30 };
        l.step(moved, at(1), stored);
        assert_eq!((l.plain(0, moved), l.plain(1, moved)), (31, 7));
        // A scene change after that wins again.
        l.step(moved, at(2), stored);
        assert_eq!(l.plain(0, moved), 9);
    }

    #[test]
    fn a_host_move_and_a_scene_change_in_one_block_go_to_the_scene() {
        let mut l = SceneLayer::new();
        l.seed(host, 0, stored);
        let moved = |s: usize| if s == 0 { 31 } else { 30 };
        l.step(moved, at(1), stored);
        assert_eq!(l.plain(0, moved), 50);
    }

    #[test]
    fn reapply_restores_the_scene_after_edits() {
        let mut l = SceneLayer::new();
        l.seed(host, 0, stored);
        l.step(host, at(1), stored);
        let moved = |s: usize| if s == 0 { 31 } else { 30 };
        l.step(moved, at(1), stored);
        assert_eq!(l.plain(0, moved), 31);
        l.step(moved, StepIn { scene: 1, reapply: true, ..Default::default() }, stored);
        assert_eq!(l.plain(0, moved), 50);
    }

    #[test]
    fn a_panel_report_or_take_drops_the_override() {
        let mut l = SceneLayer::new();
        l.seed(host, 0, stored);
        l.step(host, at(1), stored);
        l.drop_slot(0);
        assert_eq!((l.plain(0, host), l.plain(1, host)), (30, 7));
        l.step(host, StepIn { scene: 1, drop_all: true, ..Default::default() }, stored);
        assert_eq!(l.plain(1, host), 30);
    }

    #[test]
    fn a_project_saved_on_a_scene_reopens_on_it_without_a_change() {
        let mut l = SceneLayer::new();
        l.seed(host, 1, stored);
        assert_eq!(l.plain(0, host), 50, "the scene is in force after load");
        l.step(host, at(1), stored);
        assert_eq!(l.plain(0, host), 50);
    }

    #[test]
    fn the_scheduler_sends_only_the_values_a_scene_changes() {
        use crate::registry;
        use crate::sched::{Config, Scheduler, Tx};
        let defaults: Vec<i32> = registry::patch().iter().map(|d| d.default as i32).collect();
        let host = |s: usize| defaults[s];
        // Scene 1: two slots differ from the defaults, one equals its default.
        let level = registry::slot_of("op_level_1").unwrap();
        let algo = registry::slot_of("algorithm").unwrap();
        let mul = registry::slot_of("op_mul_2").unwrap();
        let stored = |n: usize, slot: usize| match n {
            1 if slot == level => Some(defaults[level] / 2),
            1 if slot == algo => Some(7),
            1 if slot == mul => Some(defaults[mul]),
            _ => None,
        };
        let mut l = SceneLayer::new();
        l.seed(host, 0, stored);
        let mut sched = Scheduler::new();
        let src = |l: &SceneLayer| -> Vec<i32> { (0..PATCH_LEN).map(|s| l.plain(s, host)).collect() };
        sched.seed(src(&l).as_slice());
        l.step(host, StepIn { scene: 1, ..Default::default() }, stored);
        let mut sent = Vec::new();
        for _ in 0..20 {
            sched.tick(480, 48_000.0, &Config::default(), src(&l).as_slice(), |tx| {
                if let Tx::Param(p) = tx {
                    sent.push(p.slot)
                }
            });
        }
        sent.sort();
        let mut want = vec![level, algo];
        want.sort();
        assert_eq!(sent, want);
    }

    #[test]
    fn links_follow_scenes_and_off_returns_to_the_table_before_them() {
        let off_table = [1, 0, 0];
        let (t1, t2) = ([2, 0, 0], [4, 4, 0]);
        let (s1, s2) = (Some(t1), Some(t2));
        // Off → 1: scene 1's table; the Off table becomes the base.
        let (t, base) = links_for_switch(0, 1, off_table, s1, None);
        assert_eq!((t, base), (s1, Some(off_table)));
        // 1 → 2 keeps the base; 2 → Off restores it.
        let (t, base) = links_for_switch(1, 2, t1, s2, base);
        assert_eq!((t, base), (s2, Some(off_table)));
        assert_eq!(links_for_switch(2, 0, t2, None, base).0, Some(off_table));
        // A scene stored without links leaves the table alone.
        assert_eq!(links_for_switch(1, 3, t1, None, base).0, None);
        // Off clicked again on Off: edits made on Off stay.
        assert_eq!(links_for_switch(0, 0, [9, 9, 9], None, base).0, None);
    }

    #[test]
    fn applies_says_when_step_will_switch() {
        let mut l = SceneLayer::new();
        l.seed(host, 1, stored);
        assert!(!l.applies(&at(1)));
        assert!(l.applies(&at(2)));
        assert!(l.applies(&StepIn { scene: 1, reapply: true, ..Default::default() }));
    }
}
