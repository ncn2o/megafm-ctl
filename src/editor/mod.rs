//! egui editor (SPEC §11, P1 subset): operators as the unit's panel (vertical faders, 1 2 above 3 4), MUL matrix and algorithm wiring between them, globals, LFOs,
//! arp/vibrato, and a status/connection area. All parameter edits go through
//! nih-plug's `ParamSlider` → `ParamSetter`, so Base values and host
//! automation share one path. Glyphs are ASCII only (egui's bundled fonts).

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use nih_plug::prelude::*;
use nih_plug_egui::resizable_window::ResizableWindow;
use nih_plug_egui::{create_egui_editor, egui, widgets, EguiState};

use crate::midi_in::{Counters, PortStatus};
use crate::params::{LfoLinks, MegafmParams, MidiInPref, Profile};
use crate::{MegafmCtl, Task};
use crate::registry;
use crate::scene::{self, SCENES};
use crate::shared::Shared;

const MIN_WIDTH: f32 = 760.0;
const MIN_HEIGHT: f32 = 520.0;
const REFRESH: Duration = Duration::from_millis(100);
/// How long a slot counts as modulated after the last frame that saw
/// Effective differ from Base — long enough to bridge an LFO's zero
/// crossings at any musical rate.
/// One parameter row: `[label LABEL_W][slider][value VALUE_W]`, pinned to the
/// column width so no value text can push the layout around.
const ROW_H: f32 = 20.0;
const LABEL_W: f32 = 52.0;
/// Past this slider width a row widens its label instead, up to LABEL_MAX_W.
const LABEL_ROOMY_SLIDER: f32 = 64.0;
const LABEL_MAX_W: f32 = 84.0;
/// Widest value texts are 10 chars ("Inv Square", "Sequence 1") in the Button
/// style; 78 px holds them on one line so the row height is constant too.
const VALUE_W: f32 = 78.0;
/// The bar yields to the value box, not the other way round: at MIN_WIDTH a
/// column is 180 px, so the bar has to fall to 34 px for VALUE_W to survive
/// (`slider_min_leaves_the_value_box_intact` pins this).
const SLIDER_MIN: f32 = 34.0;
const SLIDER_MAX: f32 = 140.0;

mod palette {
    use nih_plug_egui::egui::Color32;
    pub const BG: Color32 = Color32::from_rgb(0x16, 0x18, 0x1c);
    pub const TEXT: Color32 = Color32::from_rgb(0xd6, 0xd9, 0xde);
    pub const DIM: Color32 = Color32::from_rgb(0x7c, 0x83, 0x8e);
    pub const WARN: Color32 = Color32::from_rgb(0xe0, 0xb0, 0x5a);
    pub const OK: Color32 = Color32::from_rgb(0x6f, 0xc2, 0x8a);
    /// Bitwig modulation dot.
    pub const MOD: Color32 = Color32::from_rgb(0x6a, 0xb4, 0xf0);
    /// A scene holds this value (decision 25).
    pub const SCENE: Color32 = Color32::from_rgb(0xe8, 0xd0, 0x6a);
    /// Unquantized position on a stepped slider (mouse or panel knob).
    /// An unlit cell of the MUL matrix.
    pub const CELL: Color32 = Color32::from_rgb(0x24, 0x27, 0x2d);
    pub const GHOST: Color32 = Color32::from_rgba_premultiplied(0xb0, 0xb3, 0xb8, 0xb0);
    /// Operators 1..=4: fader fills, matrix rows and the algorithm drawing
    /// share these, so a box in the drawing is found on the panel by colour.
    pub const OP: [Color32; 4] = [
        Color32::from_rgb(0x4f, 0x8f, 0xdc),
        Color32::from_rgb(0xd9, 0x6a, 0x6a),
        Color32::from_rgb(0x7f, 0xb8, 0x6a),
        Color32::from_rgb(0xa8, 0x8c, 0xe0),
    ];
    /// Hardware LFO 1/2/3 link marks and matrix toggles.
    pub const LFO: [Color32; 3] = [
        Color32::from_rgb(0xf0, 0x8c, 0x4a),
        Color32::from_rgb(0x4a, 0xd0, 0xc8),
        Color32::from_rgb(0xd0, 0x6a, 0xe0),
    ];
}

/// What a parameter row shows besides its slider. Both are painted over the
/// row, never allocated, so they cannot move the layout.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Marks {
    /// Bitwig is modulating it (Effective ≠ Base within `MODULATED_HOLD_SECS`).
    modulated: bool,
    /// Hardware LFOs linked to it, bit 0 = LFO1 (the plugin's link table).
    lfos: u8,
    /// A scene holds it at this plain value (`scene::NONE` = no).
    scene: i32,
    /// Stepped row the panel knob just moved: where the knob is, 0..=1 on
    /// the slider's scale, before the firmware quantizes it.
    panel: Option<f32>,
}

/// Stepped rows with fewer steps than this get the ghost marker; finer
/// ones (Level, 128) already move smoothly.
const GHOST_MAX_STEPS: usize = 64;
/// How long the panel knob's ghost stays after its last report.
const GHOST_PANEL_MS: u64 = 700;

/// Slider position (0..=1) of a raw 8-bit value on a stepped parameter of
/// `steps` steps: the middle of each step's raw range lands on that step.
fn ghost_pos(raw: u8, steps: u16, shift: u8) -> f32 {
    let x = raw as f32 / (1u32 << shift) as f32 - 0.5;
    (x / (steps.max(2) - 1) as f32).clamp(0.0, 1.0)
}

impl Default for Marks {
    fn default() -> Self {
        Self { modulated: false, lfos: 0, scene: scene::NONE, panel: None }
    }
}

fn marks(shared: &Shared, links: &LfoLinks, id: &str) -> Marks {
    let slot = registry::slot_of(id);
    let modulated = slot.is_some_and(|s| shared.is_modulated(s));
    // Under modulation Follow leaves Base alone, so a ghost would point at
    // a value the slider is not going to take.
    let panel = slot.filter(|_| !modulated).and_then(|s| {
        let registry::Kind::Stepped { steps, shift } = registry::patch()[s].kind else { return None };
        if steps as usize >= GHOST_MAX_STEPS || shared.panel_age_ms(s)? > GHOST_PANEL_MS {
            return None;
        }
        let raw = shared.hw_patch[s].load(Ordering::Relaxed);
        (raw >= 0).then(|| ghost_pos(raw as u8, steps as u16, shift))
    });
    Marks {
        modulated,
        panel,
        lfos: links.lfos_for(id),
        scene: slot.map_or(scene::NONE, |s| shared.scene_held[s].load(Ordering::Relaxed)),
    }
}

/// Heartbeat lines per quiet second, so a session where nothing is sent is
/// still positive evidence rather than an absent log.
const QUIET_HEARTBEAT: u32 = 10;
/// After Apply: wait for the queue to drain plus this, then read back.
const APPLY_VERIFY_DELAY: Duration = Duration::from_millis(400);

pub struct EditorState {
    /// Registry slot → host parameter, for the hardware diff and "Load".
    ptrs: Vec<ParamPtr>,
    /// Per slot: modulation was seen (Effective ≠ Base) until this time. A
    /// single-frame comparison misses an LFO at its zero crossings, and on
    /// the unit that showed as Follow writing the panel value into a
    /// modulated parameter (2026-09-10); a modulated slot stays "modulated"

    /// Background task executor (port connect on selection); `None` in
    /// the headless layout tests.
    executor: Option<AsyncExecutor<MegafmCtl>>,

    /// (time, tx_total) one second ago, for the tx/s readout.
    rate_anchor: (Instant, u64),
    tx_per_s: f32,
    /// `tx_total` as of the last line written to the log.
    logged_total: u64,
    /// Seconds since the last line, for the quiet heartbeat.
    quiet_secs: u32,
    /// Apply was clicked at this time; once the queue has drained a dump is
    /// requested so the "differ" line verifies the Apply (A09).
    verify_after_apply: std::sync::Mutex<Option<Instant>>,
}


impl EditorState {
    fn new(params: &MegafmParams, executor: Option<AsyncExecutor<MegafmCtl>>) -> Self {
        let map: std::collections::HashMap<String, ParamPtr> = params
            .param_map()
            .into_iter()
            .map(|(id, ptr, _)| (id, ptr))
            .collect();
        let ptrs = registry::patch().iter().map(|d| map[d.id]).collect();
        Self {
            ptrs,
            executor,
            rate_anchor: (Instant::now(), 0),
            tx_per_s: 0.0,
            logged_total: u64::MAX,
            quiet_secs: 0,
            verify_after_apply: std::sync::Mutex::new(None),
        }
    }

    /// Called every GUI frame; the body runs once a second. `tx_total` counts
    /// from instance creation, so the first line after a project is opened
    /// says whether anything was sent on load (A08) without the editor having
    /// to have been open at the time.
    /// Follow mode (SPEC §8.1, decision 18): every value the unit reported
    /// since the last frame goes into Base through the host's edit gesture,
    /// then the slot is released so the scheduler treats it as sent. Slots
    /// under modulation keep their Base (the spec says not to infer Base
    /// from an Effective value); the report is dropped, not deferred.
    fn follow(&mut self, shared: &Shared, setter: &ParamSetter) {
        for slot in 0..registry::PATCH_LEN {
            if shared.hw_dirty[slot].swap(false, Ordering::AcqRel) {
                shared.apply_report(slot, setter.raw_context);
            }
        }
        // Decision 26: the gestures stay open while the knob moves.
        let n = shared.close_gestures(setter.raw_context, false);
        if n > 0 {
            crate::ctl_log!("gui: follow gesture ended ({n} params)");
        }
    }

    fn tick(&mut self, shared: &Shared) {
        let now = Instant::now();
        let armed = self.verify_after_apply.lock().map(|g| *g).unwrap_or(None);
        if let Some(t) = armed {
            if shared.queue_depth.load(Ordering::Relaxed) == 0 && t.elapsed() > APPLY_VERIFY_DELAY {
                if let Ok(mut g) = self.verify_after_apply.lock() {
                    *g = None;
                }
                crate::ctl_log!("gui: apply done, requesting a dump to verify (A09)");
                // A check: with follow on, a loud dump would write the unit's
                // old value of every refused slot back into Base.
                shared.quiet_read.store(true, Ordering::Release);
                shared.read_requested.store(true, Ordering::Release);
            }
        }
        let total = shared.tx_total.load(Ordering::Relaxed);
        let dt = now.duration_since(self.rate_anchor.0).as_secs_f32();
        if dt >= 1.0 {
            self.tx_per_s = (total - self.rate_anchor.1) as f32 / dt;
            self.rate_anchor = (now, total);

            self.quiet_secs += 1;
            if total != self.logged_total || self.quiet_secs >= QUIET_HEARTBEAT {
                crate::ctl_log!(
                    "gui: tx_total={total} tx/s={:.0} queue={} apply_pending={} cc_fallback={} refused_lsb={}",
                    self.tx_per_s,
                    shared.queue_depth.load(Ordering::Relaxed),
                    shared.apply_requested.load(Ordering::Relaxed),
                    shared.tx_cc_fallback.load(Ordering::Relaxed),
                    shared.refused_lsb.load(Ordering::Relaxed),
                );
                self.logged_total = total;
                self.quiet_secs = 0;
            }
        }
    }
}

pub fn create(
    params: Arc<MegafmParams>,
    shared: Arc<Shared>,
    rx: Arc<Counters>,
    executor: AsyncExecutor<MegafmCtl>,
) -> Option<Box<dyn Editor>> {
    let egui_state: Arc<EguiState> = params.editor_state.clone();
    let open_flag = shared.clone();
    let inner = create_egui_editor(
        egui_state.clone(),
        EditorState::new(&params, Some(executor)),
        |ctx, _state| {
            let mut visuals = egui::Visuals::dark();
            visuals.panel_fill = palette::BG;
            visuals.window_fill = palette::BG;
            visuals.override_text_color = Some(palette::TEXT);
            ctx.set_visuals(visuals);
        },
        move |ctx, setter, state| {
            state.tick(&shared);
            if params.conn.follow.value() {
                state.follow(&shared, setter);
            }
            ResizableWindow::new("megafm-ctl")
                .min_size(egui::Vec2::new(MIN_WIDTH, MIN_HEIGHT))
                .show(ctx, egui_state.as_ref(), |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        draw(ui, &params, setter, &shared, &rx, state);
                    });
                });
            ctx.request_repaint_after(REFRESH);
        },
    )?;
    Some(Box::new(OpenFlagEditor { inner, shared: open_flag }))
}

/// Wraps the egui editor to keep `Shared::editor_open` true while a window
/// exists: with the window open the frame loop applies panel reports (with
/// its pacing); without it the midir thread does (decision 14).
struct OpenFlagEditor {
    inner: Box<dyn Editor>,
    shared: Arc<Shared>,
}

struct OpenFlagHandle {
    _inner: Box<dyn std::any::Any + Send>,
    shared: Arc<Shared>,
}

impl Drop for OpenFlagHandle {
    fn drop(&mut self) {
        self.shared.editor_open.store(false, Ordering::Release);
        crate::ctl_log!("gui: window closed");
    }
}

impl Editor for OpenFlagEditor {
    fn spawn(&self, parent: ParentWindowHandle, context: Arc<dyn GuiContext>) -> Box<dyn std::any::Any + Send> {
        let inner = self.inner.spawn(parent, context);
        self.shared.editor_open.store(true, Ordering::Release);
        crate::ctl_log!("gui: window opened");
        Box::new(OpenFlagHandle { _inner: inner, shared: self.shared.clone() })
    }
    fn size(&self) -> (u32, u32) {
        self.inner.size()
    }
    fn set_scale_factor(&self, factor: f32) -> bool {
        self.inner.set_scale_factor(factor)
    }
    fn param_value_changed(&self, id: &str, normalized_value: f32) {
        self.inner.param_value_changed(id, normalized_value)
    }
    fn param_modulation_changed(&self, id: &str, modulation_offset: f32) {
        self.inner.param_modulation_changed(id, modulation_offset)
    }
    fn param_values_changed(&self) {
        self.inner.param_values_changed()
    }
}

fn dim(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text).color(palette::DIM)
}

fn heading(text: &str) -> egui::RichText {
    egui::RichText::new(text).strong().size(14.0)
}

/// A parameter row of exactly the column's width. `ParamSlider` sizes its
/// value box from the text (`with_width` only sets the bar), so the row is
/// allocated up front with `set_min_size`/`set_max_width`: the parent always
/// advances by the same rectangle, and the value text wraps inside VALUE_W
/// instead of widening the row.
fn slider<P: Param>(ui: &mut egui::Ui, label: &str, param: &P, setter: &ParamSetter) {
    slider_marked(ui, label, param, setter, Marks::default());
}

/// `slider()` plus the row's marks: a dot at the right end while Bitwig
/// modulates the parameter, and a short coloured tick under the label for
/// each hardware LFO linked to it.
/// The scene's value for this parameter as text, if a scene holds it at a
/// value other than the slider's (the Base: Bitwig modulation goes on top of
/// either, so comparing without it keeps the mark still under an LFO).
fn scene_differs<P: Param>(param: &P, held: i32) -> Option<String> {
    if held == scene::NONE {
        return None;
    }
    let ptr = param.as_ptr();
    // SAFETY: `param` is alive for this call.
    unsafe {
        if ptr.unmodulated_plain_value().round() as i32 == held {
            return None;
        }
        Some(ptr.normalized_value_to_string(ptr.preview_normalized(held as f32), false))
    }
}

/// Hover text for a row's marks (scene hold, Bitwig modulation, linked
/// hardware LFOs), or `None` when it has none.
fn marks_tip<P: Param>(param: &P, m: Marks) -> Option<String> {
    if !(m.modulated || m.lfos != 0 || m.scene != scene::NONE) {
        return None;
    }
    let mut tip = Vec::new();
    if m.scene != scene::NONE {
        tip.push(format!(
            "Scene holds this at {} (the slider shows the host parameter underneath; \
             moving it or automating it takes the parameter back; host modulators \
             are added on top of the scene value)",
            {
                let ptr = param.as_ptr();
                // SAFETY: `param` is alive for this call.
                unsafe { ptr.normalized_value_to_string(ptr.preview_normalized(m.scene as f32), true) }
            }
        ));
    }
    if m.modulated {
        tip.push("Modulated by the host".to_string());
    }
    let lfos: Vec<String> = (0..3).filter(|l| m.lfos >> l & 1 == 1).map(|l| format!("LFO{}", l + 1)).collect();
    if !lfos.is_empty() {
        tip.push(format!(
            "Hardware {} linked (table as of the MEGAfm's last report or an edit here; the unit's LFO moves are not visible here)",
            lfos.join(", ")
        ));
    }
    Some(tip.join("\n"))
}

// ── vertical faders (the unit's operator panel) ──────────────────────────

const VF_LABEL_H: f32 = 14.0;
const VF_TRACK_H: f32 = 96.0;
const VF_TRACK_W: f32 = 14.0;
const VF_VALUE_H: f32 = 16.0;
/// Row of three hardware-LFO link toggles under the value.
const VF_LINK_H: f32 = 14.0;
/// Fader pitch: packed like the unit's, never further apart than this.
const VF_MAX_W: f32 = 40.0;
/// Gap between the eight panel faders and the two settings without one.
const VF_EXTRA_GAP: f32 = 10.0;

/// Fader position (0..=1, bottom = 0) for pointer y on a track.
fn vfader_t(y: f32, top: f32, height: f32) -> f32 {
    (1.0 - (y - top) / height.max(1.0)).clamp(0.0, 1.0)
}

/// How one fader is drawn besides its parameter: its width, short forms for
/// value names too long for it, the operator's colour, and the hardware LFO
/// link squares (`None` for settings no LFO can drive).
#[derive(Clone, Copy)]
struct Vf<'a> {
    width: f32,
    short: &'a [(&'a str, &'a str)],
    fill_color: egui::Color32,
    link: Option<(&'a Shared, u8)>,
}

/// One vertical fader: label, track, value. Same marks as `slider_marked`
/// (modulation dot, scene value, ghost, LFO ticks), same host gestures.
/// Drag or click sets the value, shift-drag moves finely, double-click
/// resets to the default.
fn vfader<P: Param>(
    ui: &mut egui::Ui,
    label: &str,
    param: &P,
    setter: &ParamSetter,
    m: Marks,
    look: Vf,
) {
    let Vf { width, short, fill_color, link } = look;
    let total = egui::vec2(width, VF_LABEL_H + VF_TRACK_H + VF_VALUE_H + VF_LINK_H + 6.0);
    let (rect, _) = ui.allocate_exact_size(total, egui::Sense::hover());
    let label_rect = egui::Rect::from_min_size(rect.min, egui::vec2(width, VF_LABEL_H));
    let area = egui::Rect::from_min_size(egui::pos2(rect.left(), rect.top() + VF_LABEL_H + 3.0), egui::vec2(width, VF_TRACK_H));
    let track = egui::Rect::from_center_size(area.center(), egui::vec2(VF_TRACK_W.min(width - 4.0), VF_TRACK_H));
    let value_rect = egui::Rect::from_min_size(egui::pos2(rect.left(), area.bottom() + 2.0), egui::vec2(width, VF_VALUE_H));
    let id = ui.id().with("vfader").with(param.as_ptr());

    let label_resp = ui.interact(label_rect, id.with("label"), egui::Sense::hover());
    let resp = ui.interact(area, id, egui::Sense::click_and_drag());
    let cur = param.unmodulated_normalized_value();
    let set = |t: f32| {
        if param.preview_plain(t) != param.unmodulated_plain_value() {
            setter.set_parameter_normalized(param, t);
        }
    };
    let shift = ui.input(|i| i.modifiers.shift);
    if resp.drag_started() {
        setter.begin_set_parameter(param);
        // Shift-drag is relative: remember where the value was.
        ui.data_mut(|d| d.insert_temp(id.with("fine"), cur));
    }
    let mut drag_t = None;
    if resp.dragged() {
        if shift {
            let base: f32 = ui.data(|d| d.get_temp(id.with("fine"))).unwrap_or(cur);
            let fine = (base - resp.drag_delta().y / VF_TRACK_H * 0.1).clamp(0.0, 1.0);
            ui.data_mut(|d| d.insert_temp(id.with("fine"), fine));
            set(fine);
        } else if let Some(p) = resp.interact_pointer_pos() {
            let t = vfader_t(p.y, track.top(), track.height());
            ui.data_mut(|d| d.insert_temp(id.with("fine"), t));
            set(t);
            drag_t = Some(t);
        }
    }
    if resp.drag_stopped() {
        setter.end_set_parameter(param);
    }
    if resp.double_clicked() {
        setter.begin_set_parameter(param);
        setter.set_parameter_normalized(param, param.default_normalized_value());
        setter.end_set_parameter(param);
    } else if resp.clicked() {
        if let Some(p) = resp.interact_pointer_pos() {
            setter.begin_set_parameter(param);
            set(vfader_t(p.y, track.top(), track.height()));
            setter.end_set_parameter(param);
        }
    }

    let painter = ui.painter_at(rect);
    let scene_text = scene_differs(param, m.scene);
    painter.text(
        label_rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(10.5),
        if scene_text.is_some() { palette::SCENE } else { palette::DIM },
    );
    if let Some(tip) = marks_tip(param, m) {
        label_resp.on_hover_text(tip);
    }
    let y_of = |t: f32| track.bottom() - t.clamp(0.0, 1.0) * track.height();
    let visuals = ui.visuals();
    painter.rect_filled(track, 2.0, visuals.widgets.inactive.bg_fill);
    let fill = egui::Rect::from_min_max(egui::pos2(track.left(), y_of(cur)), track.max);
    painter.rect_filled(fill, 2.0, fill_color);
    let line = |t: f32, color: egui::Color32, thick: f32, over: f32| {
        painter.rect_filled(
            egui::Rect::from_center_size(egui::pos2(track.center().x, y_of(t)), egui::vec2(track.width() + over, thick)),
            0.0,
            color,
        );
    };
    if m.modulated {
        line(param.modulated_normalized_value(), palette::MOD, 2.0, 0.0);
        painter.circle_filled(egui::pos2(track.right() + 6.0, track.top() + 3.0), 2.5, palette::MOD);
    }
    if scene_text.is_some() {
        let ptr = param.as_ptr();
        // SAFETY: `param` is alive for this call.
        let t = unsafe { ptr.preview_normalized(m.scene as f32) };
        line(t, palette::SCENE, 3.0, 4.0);
    }
    // The hand on a stepped fader, or the unit's own knob (see `slider_marked`).
    let stepped = param.step_count().is_some_and(|n| n < GHOST_MAX_STEPS);
    if let Some(t) = drag_t.filter(|_| stepped).or(m.panel) {
        line(t, palette::GHOST, 2.0, 2.0);
        if drag_t.is_none() {
            ui.ctx().request_repaint_after(Duration::from_millis(30));
        }
    }

    // Click the value to type one, as on the horizontal rows: Enter applies,
    // Escape or clicking elsewhere cancels.
    let edit_id = id.with("edit");
    let editing: Option<String> = ui.data(|d| d.get_temp(edit_id));
    if let Some(mut text) = editing {
        let r = ui.put(
            value_rect,
            egui::TextEdit::singleline(&mut text).font(egui::FontId::proportional(11.5)).horizontal_align(egui::Align::Center),
        );
        if !r.has_focus() && !r.lost_focus() {
            r.request_focus();
        }
        if r.lost_focus() {
            if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                if let Some(t) = param.string_to_normalized_value(&text) {
                    setter.begin_set_parameter(param);
                    setter.set_parameter_normalized(param, t);
                    setter.end_set_parameter(param);
                }
            }
            ui.data_mut(|d| d.remove::<String>(edit_id));
        } else {
            ui.data_mut(|d| d.insert_temp(edit_id, text));
        }
    } else {
        let value = match scene_text {
            Some(v) => v,
            None => param.normalized_value_to_string(param.modulated_normalized_value(), false),
        };
        // Names too long for a fader's width ("Ping Pong") get the short form.
        let value = short.iter().find(|(long, _)| *long == value).map_or(value, |(_, s)| s.to_string());
        painter.text(
            value_rect.center(),
            egui::Align2::CENTER_CENTER,
            value,
            egui::FontId::proportional(11.5),
            if scene_differs(param, m.scene).is_some() { palette::SCENE } else { palette::TEXT },
        );
        let vr = ui.interact(value_rect, id.with("value"), egui::Sense::click());
        if vr.clicked() {
            let now = param.normalized_value_to_string(cur, false);
            ui.data_mut(|d| d.insert_temp(edit_id, now));
        }
        vr.on_hover_text("Click to type a value");
    }
    resp.on_hover_text(format!("{}: {}", param.name(), param.normalized_value_to_string(cur, true)));

    // Which of the unit's own LFOs drive this fader: click to link or unlink.
    if let Some((shared, pot)) = link {
        let y = value_rect.bottom() + 2.0;
        let (sq, gap) = (9.0_f32.min((width - 6.0) / 3.0), 2.0);
        let left = rect.center().x - (3.0 * sq + 2.0 * gap) / 2.0;
        for lfo in 0..3 {
            let r = egui::Rect::from_min_size(egui::pos2(left + lfo as f32 * (sq + gap), y), egui::vec2(sq, sq));
            let on = m.lfos >> lfo & 1 == 1;
            if on {
                painter.rect_filled(r, 1.5, palette::LFO[lfo]);
            } else {
                painter.rect_stroke(r, 1.5, egui::Stroke::new(1.0_f32, palette::CELL.gamma_multiply(2.2)), egui::StrokeKind::Inside);
            }
            let tr = ui.interact(r.expand(1.0), id.with(("link", lfo)), egui::Sense::click());
            if tr.clicked() {
                crate::ctl_log!("gui: LFO{} {} {} (pot {pot})", lfo + 1, if on { "unlink" } else { "link" }, param.name());
                shared.set_link(lfo, pot, !on);
            }
            tr.on_hover_text(format!(
                "{} the MEGAfm's LFO{} {} {}",
                if on { "Unlink" } else { "Link" },
                lfo + 1,
                if on { "from" } else { "to" },
                param.name()
            ));
        }
    }
}

/// One operator as the unit lays it out: eight faders in panel order, then
/// the two settings that have no fader of their own.
fn op_block(
    ui: &mut egui::Ui,
    params: &MegafmParams,
    setter: &ParamSetter,
    shared: &Shared,
    mk: &dyn Fn(&str) -> Marks,
    i: usize,
) {
    let op = &params.ops[i];
    let n = i + 1;
    let opm = |field: &str| mk(&format!("op_{field}_{n}"));
    // Heading and the "sent MUL" status share one line. Fixed-size,
    // monospace: the text length changes with the value (`x3 +19st +2c` vs
    // `x15 +47st -49c`) and a free-floating label would reflow the panel at
    // the LFO rate.
    let sent = registry::slot_of(&format!("op_mul_{n}"))
        .and_then(|s| shared.last_sent_plain(s))
        .map(|v| format!("sent MUL {:<9}", registry::mul_short(v)))
        .unwrap_or_else(|| format!("{:<18}", "MUL not sent yet"));
    let color = palette::OP[i];
    ui.horizontal(|ui| {
        ui.label(heading(&format!("OP {n}")).color(color));
        status_line(ui, dim(sent).monospace().small());
    });
    // Eight faders in panel order, then Rate Scaling and Env Mode, which the
    // unit has no fader for, set apart by a gap.
    let w = ((ui.available_width() - VF_EXTRA_GAP) / 10.0).floor().min(VF_MAX_W);
    let link = |field: &str| registry::lfo_link_pot(&format!("op_{field}_{n}")).map(|pot| (shared, pot));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        vfader(ui, "detune", &op.detune, setter, opm("detune"), Vf { width: w, short: &[], fill_color: color, link: link("detune") });
        vfader(ui, "mult.", &op.mul, setter, opm("mul"), Vf { width: w, short: &[], fill_color: color, link: link("mul") });
        vfader(ui, "level", &op.level, setter, opm("level"), Vf { width: w, short: &[], fill_color: color, link: link("level") });
        vfader(ui, "ar", &op.attack, setter, opm("attack"), Vf { width: w, short: &[], fill_color: color, link: link("attack") });
        vfader(ui, "dr", &op.decay, setter, opm("decay"), Vf { width: w, short: &[], fill_color: color, link: link("decay") });
        vfader(ui, "sl", &op.sustain_level, setter, opm("sustain_level"), Vf { width: w, short: &[], fill_color: color, link: link("sustain_level") });
        vfader(ui, "sr", &op.sustain_rate, setter, opm("sustain_rate"), Vf { width: w, short: &[], fill_color: color, link: link("sustain_rate") });
        vfader(ui, "rr", &op.release, setter, opm("release"), Vf { width: w, short: &[], fill_color: color, link: link("release") });
        ui.add_space(VF_EXTRA_GAP);
        let dim_color = color.gamma_multiply(0.6);
        vfader(ui, "rate sc", &op.rate_scaling, setter, opm("rate_scaling"), Vf { width: w, short: &[], fill_color: dim_color, link: None });
        vfader(ui, "env", &op.env_mode, setter, opm("env_mode"), Vf { width: w, short: &[("Forward", "Fwd"), ("Ping Pong", "P.Pong")], fill_color: dim_color, link: None });
    });
}

// ── algorithm diagram ────────────────────────────────────────────────────

/// One algorithm drawn the way the unit's panel prints it: where each
/// operator box sits (column from the left, row from the top; signal flows
/// downwards to the output arrow), who modulates whom, and who is heard.
/// Operator 1 always carries the feedback loop.
struct Algo {
    pos: [(f32, f32); 4],
    edges: &'static [(usize, usize)],
    carriers: [bool; 4],
}

/// Algorithms 1..=8 as printed on the MEGAfm (checked against a photo of
/// the panel, 2026-12-10); the numbering is the YM2612's.
const ALGOS: [Algo; 8] = [
    Algo { pos: [(1.0, 0.0), (1.0, 1.0), (0.0, 1.0), (0.0, 2.0)], edges: &[(0, 1), (1, 2), (2, 3)], carriers: [false, false, false, true] },
    Algo { pos: [(1.0, 0.0), (0.0, 0.0), (1.0, 1.0), (1.0, 2.0)], edges: &[(0, 2), (1, 2), (2, 3)], carriers: [false, false, false, true] },
    Algo { pos: [(1.0, 1.0), (0.0, 0.0), (0.0, 1.0), (0.0, 2.0)], edges: &[(0, 3), (1, 2), (2, 3)], carriers: [false, false, false, true] },
    Algo { pos: [(1.0, 0.0), (1.0, 1.0), (0.0, 1.0), (0.0, 2.0)], edges: &[(0, 1), (1, 3), (2, 3)], carriers: [false, false, false, true] },
    Algo { pos: [(1.0, 0.0), (1.0, 1.0), (0.0, 0.0), (0.0, 1.0)], edges: &[(0, 1), (2, 3)], carriers: [false, true, false, true] },
    Algo { pos: [(1.0, 0.0), (2.0, 1.0), (1.0, 1.0), (0.0, 1.0)], edges: &[(0, 1), (0, 2), (0, 3)], carriers: [false, true, true, true] },
    Algo { pos: [(2.0, 0.0), (2.0, 1.0), (1.0, 1.0), (0.0, 1.0)], edges: &[(0, 1)], carriers: [false, true, true, true] },
    Algo { pos: [(3.0, 0.0), (2.0, 0.0), (1.0, 0.0), (0.0, 0.0)], edges: &[], carriers: [true, true, true, true] },
];

/// The current algorithm's wiring: modulators outlined, carriers filled and
/// joined to the output arrow, feedback loop on operator 1.
fn algo_diagram(ui: &mut egui::Ui, index: usize, feedback: i32, size: egui::Vec2) {
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::hover());
    let algo = &ALGOS[index.min(7)];
    let painter = ui.painter_at(rect);
    let body = egui::Rect::from_min_max(egui::pos2(rect.left() + 4.0, rect.top() + 12.0), rect.max - egui::vec2(14.0, 16.0));
    let cols = algo.pos.iter().map(|p| p.0).fold(0.0_f32, f32::max) + 1.0;
    let rows = algo.pos.iter().map(|p| p.1).fold(0.0_f32, f32::max) + 1.0;
    // Sized for the largest drawing (4 wide, 3 high) so the boxes keep one
    // size whichever algorithm is shown; the drawing is centred in the space.
    let unit = (body.width() / 4.0).min(body.height() / 3.0).clamp(20.0, 64.0);
    let cell = egui::vec2(unit, unit);
    let boxsz = egui::vec2(unit * 0.68, unit * 0.56);
    let number = egui::FontId::proportional((unit * 0.34).clamp(11.0, 20.0));
    let origin = egui::pos2(body.center().x - cols * unit / 2.0, body.center().y - rows * unit / 2.0);
    let center = |i: usize| egui::pos2(origin.x + (algo.pos[i].0 + 0.5) * cell.x, origin.y + (algo.pos[i].1 + 0.5) * cell.y);
    let wire = egui::Stroke::new((unit / 22.0).clamp(1.5_f32, 2.5), palette::DIM);

    // Wires first, boxes over their ends.
    for &(from, to) in algo.edges {
        painter.line_segment([center(from), center(to)], wire);
    }
    let out_y = origin.y + rows * cell.y;
    let (mut out_l, mut out_r) = (f32::MAX, f32::MIN);
    for i in 0..4 {
        if algo.carriers[i] {
            let c = center(i);
            painter.line_segment([c, egui::pos2(c.x, out_y)], wire);
            out_l = out_l.min(c.x);
            out_r = out_r.max(c.x);
        }
    }
    painter.line_segment([egui::pos2(out_l, out_y), egui::pos2(out_r, out_y)], wire);
    let tip = egui::pos2((out_l + out_r) / 2.0, out_y + 9.0);
    painter.add(egui::Shape::convex_polygon(
        vec![egui::pos2(tip.x - 6.0, out_y), egui::pos2(tip.x + 6.0, out_y), tip],
        palette::TEXT,
        egui::Stroke::NONE,
    ));

    // Feedback: the loop the panel prints around operator 1's corner,
    // brighter when it is on.
    let r1 = egui::Rect::from_center_size(center(0), boxsz);
    let fb = egui::Stroke::new(wire.width, if feedback > 0 { palette::WARN } else { palette::DIM });
    let (up, out) = (r1.top() - unit * 0.14, r1.right() + unit * 0.14);
    painter.line_segment([egui::pos2(r1.center().x, r1.top()), egui::pos2(r1.center().x, up)], fb);
    painter.line_segment([egui::pos2(r1.center().x, up), egui::pos2(out, up)], fb);
    painter.line_segment([egui::pos2(out, up), egui::pos2(out, r1.center().y)], fb);
    painter.line_segment([egui::pos2(out, r1.center().y), egui::pos2(r1.right(), r1.center().y)], fb);

    for i in 0..4 {
        let r = egui::Rect::from_center_size(center(i), boxsz);
        if algo.carriers[i] {
            painter.rect_filled(r, 2.0, palette::OP[i]);
        } else {
            painter.rect_filled(r, 2.0, palette::BG);
            painter.rect_stroke(r, 2.0, egui::Stroke::new(2.0_f32, palette::OP[i]), egui::StrokeKind::Inside);
        }
        painter.text(
            r.center(),
            egui::Align2::CENTER_CENTER,
            format!("{}", i + 1),
            number.clone(),
            if algo.carriers[i] { palette::BG } else { palette::OP[i] },
        );
    }
    resp.on_hover_text(format!(
        "Drawn as on the MEGAfm's panel, in the operators' colours: signal flows down to the arrow. Filled boxes \
         are heard (carriers); outlined ones modulate the box below or beside them. The loop on 1 is feedback (now {feedback})."
    ));
}

/// The YM2612's envelope generator, far enough to say when a held note fades.
/// Its clock is the chip clock / 144 / 3: about 18 kHz for the 7.67-8 MHz these
/// chips run at (the MEGAfm's own is not measured; on a log axis 5% is
/// nothing). Attenuation is counted in 1023 steps of 96 dB.
const EG_HZ: f32 = 18_000.0;
const EG_MAX: f32 = 1023.0;
const EG_DB: f32 = 96.0 / 1023.0;
/// The drawing's time axis (log) and how far down it shows.
const ENV_T0: f32 = 0.003;
const ENV_T1: f32 = 30.0;
const ENV_FLOOR_DB: f32 = 60.0;
const ENV_SAMPLES: usize = 48;

/// Attenuation steps per second at a chip rate register value (0..=31, or
/// 0..=15 doubled for release), key scaling left out. 0 never moves.
fn eg_speed(reg: i32) -> f32 {
    if reg <= 0 {
        return 0.0;
    }
    let rate = (2 * reg).min(63);
    EG_HZ * (4 + rate % 4) as f32 / 8.0 * 2f32.powi(rate / 4 - 11)
}

/// What the panel's faders mean to the chip (firmware `FM.cpp`): every rate is
/// `31 - value` (release `15 - value`), sustain level `15 - value`, total
/// level `127 - value`. So a higher fader is slower, or louder.
#[derive(Clone, Copy)]
struct Env {
    ar: i32,
    dr: i32,
    sl: i32,
    sr: i32,
    rr: i32,
    level: i32,
}

impl Env {
    fn level_db(&self) -> f32 {
        (127 - self.level.clamp(0, 127)) as f32 * 0.75
    }

    /// dB below full output `t` seconds into a held note.
    fn held_db(&self, t: f32) -> f32 {
        // Attack closes the gap by a fraction each step. Register 0 (the
        // fader at 31) never opens: checked on the unit 2026-12-12, silent
        // after 20 s with the key down. Register 31 is instant.
        let reg = 31 - self.ar.clamp(0, 31);
        if reg == 0 {
            return self.level_db() + EG_MAX * EG_DB;
        }
        let attack = eg_speed(reg);
        let t_attack = if reg >= 31 { 0.0 } else { 16.0 * EG_MAX.ln() / attack };
        if t < t_attack {
            return self.level_db() + EG_MAX * (-attack * t / 16.0).exp() * EG_DB;
        }
        // Decay falls to the sustain level (3 dB a step, the last step is silence).
        let sl_reg = 15 - self.sl.clamp(0, 15);
        let sustain_at = if sl_reg >= 15 { EG_MAX } else { sl_reg as f32 * 32.0 };
        let decay = eg_speed(31 - self.dr);
        let after = t - t_attack;
        let t_decay = if sustain_at <= 0.0 {
            0.0
        } else if decay <= 0.0 {
            return self.level_db();
        } else {
            sustain_at / decay
        };
        if after < t_decay {
            return self.level_db() + decay * after * EG_DB;
        }
        let steps = sustain_at + eg_speed(31 - self.sr) * (after - t_decay);
        self.level_db() + steps.min(EG_MAX) * EG_DB
    }

    /// dB below full output `t` seconds after the key is released, had the
    /// note been at its peak: how long the release itself takes.
    fn released_db(&self, t: f32) -> f32 {
        // The chip's release rate is the 4-bit register doubled, plus one.
        let reg = 15 - self.rr.clamp(0, 15);
        let rate = (4 * reg + 2).min(63);
        let speed = EG_HZ * (4 + rate % 4) as f32 / 8.0 * 2f32.powi(rate / 4 - 11);
        self.level_db() + (speed * t).min(EG_MAX) * EG_DB
    }
}

/// Time on the drawing's axis for x in 0..=1, and height for a level in dB.
fn env_time(x: f32) -> f32 {
    ENV_T0 * (ENV_T1 / ENV_T0).powf(x)
}
fn env_height(db: f32) -> f32 {
    (1.0 - db / ENV_FLOOR_DB).clamp(0.0, 1.0)
}

/// One pane of the envelope drawing: where, its title, its time ticks, and
/// whether it shows the held note (else the release).
type EnvPane<'a> = (egui::Rect, &'a str, &'a [(f32, &'a str)], bool);

/// The four envelopes in real time, under the algorithm drawing and in its
/// language: carriers filled (their shape is the volume), modulators as lines
/// (their height is the brightness). Left: a note held down, on a log time
/// axis, so "when does it fade" reads off directly. Right: the release alone,
/// because when the key is let go is not the drawing's to know.
fn env_overlay(ui: &mut egui::Ui, params: &MegafmParams, algo_index: usize, size: egui::Vec2) {
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::hover());
    let painter = ui.painter_at(rect);
    let algo = &ALGOS[algo_index.min(7)];
    let env = |i: usize| {
        let op = &params.ops[i];
        let v = |p: &IntParam| p.unmodulated_plain_value();
        Env { ar: v(&op.attack), dr: v(&op.decay), sl: v(&op.sustain_level), sr: v(&op.sustain_rate), rr: v(&op.release), level: v(&op.level) }
    };
    let small = egui::FontId::proportional(8.5);
    let gap = 6.0;
    let held_w = ((rect.width() - gap) * 0.7).floor();
    let held = egui::Rect::from_min_size(rect.min, egui::vec2(held_w, rect.height()));
    let released = egui::Rect::from_min_max(egui::pos2(held.right() + gap, rect.top()), rect.max);
    let panes: [EnvPane; 2] = [
        (held, "held", &[(0.01, "10ms"), (0.1, "100ms"), (1.0, "1s"), (10.0, "10s")], true),
        (released, "released", &[(0.01, "10ms"), (1.0, "1s")], false),
    ];
    for (pane, title, ticks, is_held) in panes {
        painter.rect_filled(pane, 3.0, palette::CELL);
        let body = egui::Rect::from_min_max(pane.min + egui::vec2(4.0, 12.0), pane.max - egui::vec2(4.0, 11.0));
        painter.text(pane.min + egui::vec2(4.0, 1.0), egui::Align2::LEFT_TOP, title, small.clone(), palette::DIM);
        for &(t, label) in ticks {
            let x = body.left() + (t / ENV_T0).ln() / (ENV_T1 / ENV_T0).ln() * body.width();
            painter.line_segment([egui::pos2(x, body.top()), egui::pos2(x, body.bottom())], egui::Stroke::new(1.0_f32, palette::BG));
            painter.text(egui::pos2(x, pane.bottom() - 1.0), egui::Align2::CENTER_BOTTOM, label, small.clone(), palette::DIM);
        }
        let curve = |i: usize| -> Vec<egui::Pos2> {
            let e = env(i);
            (0..=ENV_SAMPLES)
                .map(|k| {
                    let x = k as f32 / ENV_SAMPLES as f32;
                    // The first sample stands for "the instant the key goes down".
                    let t = if k == 0 { 0.0 } else { env_time(x) };
                    let db = if is_held { e.held_db(t) } else { e.released_db(t) };
                    egui::pos2(body.left() + x * body.width(), body.bottom() - env_height(db) * body.height())
                })
                .collect()
        };
        // Fills first so no line hides under another operator's fill.
        for i in (0..4).filter(|i| algo.carriers[*i]) {
            let fill = palette::OP[i].gamma_multiply(0.4);
            for w in curve(i).windows(2) {
                let quad = vec![w[0], w[1], egui::pos2(w[1].x, body.bottom()), egui::pos2(w[0].x, body.bottom())];
                painter.add(egui::Shape::convex_polygon(quad, fill, egui::Stroke::NONE));
            }
        }
        for i in 0..4 {
            let width = if algo.carriers[i] { 2.0_f32 } else { 1.5 };
            painter.add(egui::Shape::line(curve(i), egui::Stroke::new(width, palette::OP[i])));
        }
    }
    resp.on_hover_text(
        "The four operators' envelopes in real time (log scale), from ar, dr, sl, sr, rr and level.\n\
         Held: a note kept down - where a curve reaches the floor, that operator has faded out.\n\
         Released: how long the release takes once the key is let go.\n\
         Filled: heard (its shape is the volume). Line only: modulates (its height is the brightness).\n\
         Computed from the YM2612's envelope rates for a low note with rate scaling off; higher notes \
         and rate scaling run faster. The floor is 60 dB down.",
    );
}

fn slider_marked<P: Param>(ui: &mut egui::Ui, label: &str, param: &P, setter: &ParamSetter, m: Marks) {
    let width = ui.available_width();
    let spacing = ui.spacing().item_spacing.x;
    // A roomy column gives its spare width to the label first, so "Algorithm"
    // and "Fine Tune" are not cut short; a tight one keeps LABEL_W.
    let label_w = (width - VALUE_W - spacing * 2.0 - LABEL_ROOMY_SLIDER).clamp(LABEL_W, LABEL_MAX_W);
    let slider_w = (width - label_w - VALUE_W - spacing * 2.0).clamp(SLIDER_MIN, SLIDER_MAX);
    let row = ui.allocate_ui_with_layout(
        egui::vec2(width, ROW_H),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_size(egui::vec2(width, ROW_H));
            ui.set_max_width(width);
            ui.allocate_ui_with_layout(
                egui::vec2(label_w, ROW_H),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_min_width(label_w);
                    ui.set_max_width(label_w);
                    // A scene holding this slot at another value than the
                    // slider: name the value the unit has (the slider shows
                    // the Bitwig parameter, which a scene never writes).
                    let r = match scene_differs(param, m.scene) {
                        Some(v) => ui.add(
                            egui::Label::new(egui::RichText::new(format!("{label} = {v}")).color(palette::SCENE)).truncate(),
                        ),
                        None => ui.add(egui::Label::new(dim(label)).truncate()),
                    };
                    if let Some(tip) = marks_tip(param, m) {
                        r.on_hover_text(tip);
                    }
                },
            );
            // `ParamSlider` draws its value box after the bar and sizes it
            // from the text: `value_ui` builds the galley with `wrap_mode:
            // None`, which a horizontal layout resolves to `Extend`, then
            // `allocate_response`s the full text width. That overflows the row
            // no matter what `set_max_width` says. Forcing `Truncate` on this
            // scope makes the galley honour the width that is actually left
            // (VALUE_W), so the row can never grow.
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
            let r = ui.add(widgets::ParamSlider::for_param(param, setter).with_width(slider_w));
            // The mouse while dragging a stepped slider: the fill jumps step
            // by step, the ghost follows the hand. Not on shift (granular
            // drag moves by delta, the pointer is not the value).
            let stepped = param.step_count().is_some_and(|n| n < GHOST_MAX_STEPS);
            let drag = (stepped && r.dragged() && !ui.input(|i| i.modifiers.shift))
                .then(|| r.interact_pointer_pos())
                .flatten()
                .map(|p| ((p.x - r.rect.left()) / r.rect.width().max(1.0)).clamp(0.0, 1.0));
            (r.rect, drag)
        },
    );
    let (bar, drag) = row.inner;
    let rect = row.response.rect;
    let painter = ui.painter();
    if m.modulated {
        painter.circle_filled(egui::pos2(rect.right() - 3.0, rect.center().y), 2.5, palette::MOD);
    }
    // Only where the scene changes something: a stored scene holds every
    // slot, so marking each held row lit up the whole panel (user,
    // 2026-11-10).
    if scene_differs(param, m.scene).is_some() {
        let edge = egui::Rect::from_min_size(egui::pos2(rect.left(), rect.top() + 2.0), egui::vec2(2.0, rect.height() - 6.0));
        painter.rect_filled(edge, 0.0, palette::SCENE);
        // Where the unit is, on the slider's own scale.
        let ptr = param.as_ptr();
        // SAFETY: `param` is alive for this call.
        let t = unsafe { ptr.preview_normalized(m.scene as f32) }.clamp(0.0, 1.0);
        let x = bar.left() + t * bar.width();
        painter.rect_filled(
            egui::Rect::from_center_size(egui::pos2(x, bar.center().y), egui::vec2(3.0, bar.height() + 4.0)),
            0.0,
            palette::SCENE,
        );
    }
    if let Some(t) = drag.or(m.panel) {
        let x = bar.left() + t * bar.width();
        painter.rect_filled(
            egui::Rect::from_center_size(egui::pos2(x, bar.center().y), egui::vec2(2.0, bar.height() + 2.0)),
            0.0,
            palette::GHOST,
        );
        if drag.is_none() {
            // The usual 100 ms refresh makes a moving knob stutter.
            ui.ctx().request_repaint_after(Duration::from_millis(30));
        }
    }
    for l in 0..3 {
        if m.lfos >> l & 1 == 1 {
            let x = rect.left() + l as f32 * 7.0;
            let tick = egui::Rect::from_min_size(egui::pos2(x, rect.bottom() - 2.0), egui::vec2(5.0, 2.0));
            painter.rect_filled(tick, 0.0, palette::LFO[l]);
        }
    }
}

/// Write every value Apply is about to send to the log, in slot order.
///
/// `process()` may not log (SPEC 9), so without this there is no record of
/// what a given Apply put on the wire — which left a "silent after Apply,
/// then not" session on 2026-09-09 with nothing to diff. The GUI thread may
/// allocate, and this runs once per click.
fn log_patch(params: &MegafmParams) {
    if !crate::log::enabled() {
        return;
    }
    use std::fmt::Write;
    let map: std::collections::HashMap<String, ParamPtr> = params
        .param_map()
        .into_iter()
        .map(|(id, ptr, _)| (id, ptr))
        .collect();
    let mut line = String::with_capacity(2048);
    for d in registry::patch() {
        // SAFETY: the pointers target `params`, which outlives this call.
        let plain = unsafe { map[d.id].modulated_plain_value() }.round() as i32;
        let _ = write!(line, "{}={} ", d.id, d.to_raw(plain));
    }
    crate::ctl_log!("gui: apply patch {}", line.trim_end());
}

/// A single-line status text pinned to the column width.
fn status_line(ui: &mut egui::Ui, text: egui::RichText) -> egui::Response {
    let width = ui.available_width();
    ui.add_sized([width, 14.0], egui::Label::new(text).truncate())
}

/// Names of the values the unit refused (firmware 5.0 echo filter,
/// BACKLOG「協定硬限制」), patch slots and LFO links.
fn stuck_names(shared: &Shared) -> Vec<String> {
    let mut stuck: Vec<String> = registry::patch()
        .iter()
        .enumerate()
        .filter(|(slot, _)| shared.undelivered[*slot].load(Ordering::Relaxed))
        .map(|(_, d)| d.name.to_string())
        .collect();
    for lfo in 0..3 {
        let bits = shared.link_undelivered[lfo].load(Ordering::Relaxed);
        for (pot, id) in registry::LFO_LINK_POTS.iter() {
            if bits >> pot & 1 == 1 {
                stuck.push(format!("LFO{} link {}", lfo + 1, registry::def(id).name));
            }
        }
    }
    stuck
}

/// What this device wants on the unit for `slot`: the scene's value where
/// a scene holds it, Base otherwise.
fn target_plain(state: &EditorState, shared: &Shared, slot: usize) -> i32 {
    match shared.scene_held[slot].load(Ordering::Relaxed) {
        // SAFETY: `state.ptrs` point into `params`, alive for the editor's life.
        scene::NONE => unsafe { state.ptrs[slot].unmodulated_plain_value() }.round() as i32,
        v => v,
    }
}

/// Slots where the unit's last reported value differs from the target.
/// Slots under Bitwig modulation are left out: the unit holds Effective
/// there, so they would always differ.
fn differ_count(state: &EditorState, shared: &Shared) -> usize {
    (0..registry::PATCH_LEN)
        .filter(|&slot| !shared.is_modulated(slot))
        .filter(|&slot| shared.hw_plain(slot).is_some_and(|hw| hw != target_plain(state, shared, slot)))
        .count()
}

/// Store the current target (what the unit should hold now) as scene `n`.
fn store_scene(params: &MegafmParams, state: &EditorState, shared: &Shared, n: usize) -> usize {
    let values: std::collections::BTreeMap<String, i32> = registry::patch()
        .iter()
        .enumerate()
        .map(|(slot, def)| (def.id.to_string(), target_plain(state, shared, slot)))
        .collect();
    let len = values.len();
    if let Ok(mut scenes) = params.scenes.write() {
        scenes.set(n, Some(values));
        scenes.set_links(n, Some(shared.link_table().mask));
        shared.load_scenes(&scenes);
    }
    len
}

fn clear_scene(params: &MegafmParams, shared: &Shared, n: usize) {
    if let Ok(mut scenes) = params.scenes.write() {
        scenes.set(n, None);
        scenes.set_links(n, None);
        shared.load_scenes(&scenes);
    }
}

/// `Scene: [Off] [1] … [8]  [Store in n] [Clear n]  status`.
fn scene_row(ui: &mut egui::Ui, params: &MegafmParams, setter: &ParamSetter, shared: &Shared, state: &EditorState) {
    let current = params.scene.value();
    let held = (0..registry::PATCH_LEN)
        .filter(|&s| shared.scene_held[s].load(Ordering::Relaxed) != scene::NONE)
        .count();
    let set_scene = |n: i32| {
        if n == current {
            shared.scene_reapply.store(true, Ordering::Release);
        } else {
            setter.begin_set_parameter(&params.scene);
            setter.set_parameter(&params.scene, n);
            setter.end_set_parameter(&params.scene);
        }
        crate::ctl_log!("gui: scene {n}{}", if n == current { " (again)" } else { "" });
    };
    ui.horizontal(|ui| {
        ui.label(dim("Scene"));
        if ui
            .selectable_label(current == 0, "Off")
            .on_hover_text("No scene: every value is the host's own parameter.")
            .clicked()
        {
            set_scene(0);
        }
        for n in 1..=SCENES as i32 {
            let stored = shared.scene_is_stored(n as usize);
            let text = egui::RichText::new(n.to_string());
            let text = if stored { text } else { text.color(palette::DIM) };
            let tip = if stored {
                format!("Scene {n}: click to send it to the MEGAfm (only the values that differ).\nDraw the Scene parameter in a clip to switch scenes while playing.")
            } else {
                format!("Scene {n} is empty: selecting it changes nothing. Press \"Store in {n}\" to save the current sound here.")
            };
            if ui.selectable_label(current == n, text).on_hover_text(tip).clicked() {
                set_scene(n);
            }
        }
        ui.separator();
        let n = current.max(0) as usize;
        if ui
            .add_enabled(n >= 1, egui::Button::new(if n >= 1 { format!("Store in {n}") } else { "Store".into() }))
            .on_hover_text("Save what the MEGAfm should hold now (scene values plus your edits) as this scene. Save the project afterwards.")
            .on_disabled_hover_text("Select a scene number first.")
            .clicked()
        {
            let len = store_scene(params, state, shared, n);
            crate::ctl_log!("gui: stored {len} values in scene {n}");
        }
        if ui
            .add_enabled(n >= 1 && shared.scene_is_stored(n), egui::Button::new(if n >= 1 { format!("Clear {n}") } else { "Clear".into() }))
            .on_hover_text("Empty this scene. What the MEGAfm holds now does not change.")
            .clicked()
        {
            clear_scene(params, shared, n);
            crate::ctl_log!("gui: cleared scene {n}");
        }
        let status = match (current, held) {
            (0, _) => "no scene: host parameters".to_string(),
            (_, 0) => format!("scene {current}: nothing held"),
            (_, 1) => format!("scene {current} holds 1 value"),
            (_, h) => format!("scene {current} holds {h} values"),
        };
        ui.label(dim(status)).on_hover_text(
            "Rows with a yellow bar are held by the scene. Moving that parameter (by hand, automation, \
             or on the MEGAfm panel with Follow on) takes it back from the scene.",
        );
    });
}

struct HeadlineIn<'a> {
    port: PortStatus,
    port_open: bool,
    port_name: &'a str,
    rx: u64,
    rx_nrpn: u64,
    stuck: &'a [String],
    /// SysEx resend of the stuck values under way / last one failed (decision 27).
    sx_busy: bool,
    sx_failed: bool,
    sending: bool,
    dumps: u32,
    differ: usize,
}

struct Headline {
    color: egui::Color32,
    text: String,
    /// Tooltip: why, and what to do.
    detail: String,
}

/// The one sentence at the top. First match wins: what needs the user
/// most comes first.
fn headline(i: &HeadlineIn) -> Headline {
    let h = |color, text: String, detail: &str| Headline { color, text, detail: detail.to_string() };
    let listening = i.port == PortStatus::Open && i.port_open;
    if !i.stuck.is_empty() && listening && i.sx_busy && !i.sx_failed {
        return h(
            palette::WARN,
            format!("Sending {} as SysEx", i.stuck.join(", ")),
            "The MEGAfm ignored these values (firmware 5.0 echo filter). The Controller is sending them \
             again as one SysEx message, which the filter does not check, and reads the unit back to confirm.",
        );
    }
    if !i.stuck.is_empty() {
        let how = if listening { "turn any knob on the MEGAfm" } else { "turn any knob on the MEGAfm, then Send to MEGAfm" };
        let detail = if i.sx_failed {
            "The MEGAfm ignores a value that looks like its own last message (firmware 5.0). \
             The SysEx resend did not get through either (does the host pass SysEx to the MEGAfm?). \
             Turning any knob changes that message; then the value goes through."
        } else {
            "The MEGAfm ignores a value that looks like its own last message (firmware 5.0). \
             Turning any knob changes that message; then the value goes through."
        };
        return h(palette::WARN, format!("Waiting to send {} - {how}", i.stuck.join(", ")), detail);
    }
    match i.port {
        PortStatus::None => {
            return h(
                palette::DIM,
                "Not listening to the MEGAfm - choose its MIDI In port under Connection".into(),
                "Sending works without it. Listening lets this device see the MEGAfm: \
                 knob moves, whether both sides match, values it refused.",
            )
        }
        PortStatus::Missing => {
            return h(
                palette::WARN,
                format!("MIDI In {:?} is unplugged - waiting for it", i.port_name),
                "It reconnects by itself when the interface comes back.",
            )
        }
        PortStatus::Failed => {
            return h(
                palette::WARN,
                format!("Couldn't open MIDI In {:?}", i.port_name),
                "Another program may hold the port. Close it, or choose the port again.",
            )
        }
        PortStatus::InUse => {
            return h(
                palette::DIM,
                "Another MEGAfm Controller is listening on this MIDI In".into(),
                "Only one device can listen per port. Sending from this one still works.",
            )
        }
        PortStatus::Open if !i.port_open => return h(palette::DIM, "Connecting...".into(), ""),
        PortStatus::Open => {}
    }
    if i.sending {
        return h(palette::DIM, "Sending to the MEGAfm...".into(), "It checks the result when done.");
    }
    if i.dumps == 0 {
        if i.rx > 0 && i.rx_nrpn == 0 {
            return h(
                palette::WARN,
                "The MEGAfm's knobs aren't coming through - turn MIDI Thru off on the MEGAfm".into(),
                "MIDI arrives from the MEGAfm but no knob data. With MIDI Thru on, the MEGAfm sends none.",
            );
        }
        return h(
            palette::DIM,
            "No answer from the MEGAfm yet".into(),
            "Is the MEGAfm on, and is this device in the Note FX slot of the HW Instrument that \
             plays it? \"Check again\" under Connection asks once more.",
        );
    }
    if i.differ > 0 {
        return h(
            palette::WARN,
            if i.differ == 1 {
                "1 value differs from the MEGAfm".to_string()
            } else {
                format!("{} values differ from the MEGAfm", i.differ)
            },
            "Send to MEGAfm: make the MEGAfm match this device.\n\
             Take from MEGAfm: make this device match the MEGAfm.",
        );
    }
    h(palette::OK, "In sync with the MEGAfm".into(), "Both sides hold the same values.")
}

/// Blank strip left and right of the content once the window is wide enough
/// to afford it, and the widest the content grows: beyond that the window
/// only adds margin, the panel stays one compact block.
const SIDE_MARGIN: f32 = 24.0;
const SIDE_MARGIN_NARROW: f32 = 6.0;
const CONTENT_MAX_W: f32 = 1180.0;
/// From this content width on, Global and the algorithm drawing stand left of
/// the operators (as on the unit) instead of below them.
const WIDE_W: f32 = 1000.0;
const GLOBAL_W: f32 = 236.0;

fn draw(
    ui: &mut egui::Ui,
    params: &MegafmParams,
    setter: &ParamSetter,
    shared: &Shared,
    rx: &Counters,
    state: &EditorState,
) {
    let avail = ui.available_width();
    let margin = if avail >= 900.0 { SIDE_MARGIN } else { SIDE_MARGIN_NARROW };
    let content = (avail - 2.0 * margin).clamp(100.0, CONTENT_MAX_W.max(100.0));
    let side = ((avail - content) / 2.0).floor();
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(side);
        ui.allocate_ui_with_layout(egui::vec2(content, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_width(content);
            draw_body(ui, params, setter, shared, rx, state);
        });
    });
}

fn draw_body(
    ui: &mut egui::Ui,
    params: &MegafmParams,
    setter: &ParamSetter,
    shared: &Shared,
    rx: &Counters,
    state: &EditorState,
) {
    ui.spacing_mut().item_spacing = egui::vec2(8.0, 4.0);

    // ── headline: one sentence that says what state we are in ─────────
    let stuck = stuck_names(shared);
    let differ = differ_count(state, shared);
    let gen = shared.hw_dump_gen.load(Ordering::Acquire);
    let sending = state.verify_after_apply.lock().map(|g| g.is_some()).unwrap_or(false);
    let pref_name = params.midi_in.read().map(|p| p.name.clone()).unwrap_or_default();
    let h = headline(&HeadlineIn {
        port: PortStatus::from_i32(rx.port_status.load(Ordering::Relaxed)),
        port_open: rx.port_open.load(Ordering::Relaxed) != 0,
        port_name: &pref_name,
        rx: rx.rx.load(Ordering::Relaxed),
        rx_nrpn: rx.rx_nrpn.load(Ordering::Relaxed),
        stuck: &stuck,
        sx_busy: shared.sx_busy.load(Ordering::Relaxed),
        sx_failed: shared.sx_failed.load(Ordering::Relaxed),
        sending,
        dumps: gen,
        differ,
    });
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("MEGAfm Controller").strong().size(16.0));
        ui.label(dim(concat!("v", env!("CARGO_PKG_VERSION"))).small());
        ui.separator();
        // Fixed size, so the row never reflows when the sentence changes.
        let buttons_w = 250.0;
        let w = (ui.available_width() - buttons_w).max(120.0);
        let (rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 18.0), egui::Sense::hover());
        ui.painter().circle_filled(rect.center(), 5.0, h.color);
        ui.add_sized([w - 20.0, 18.0], egui::Label::new(egui::RichText::new(h.text.as_str()).color(h.color)).truncate())
            .on_hover_text(h.detail.as_str());
        if ui
            .add_enabled(!sending, egui::Button::new("Send to MEGAfm"))
            .on_hover_text("Make the MEGAfm match this device: send every value once (about a second, notes are not delayed).")
            .clicked()
        {
            let total = shared.tx_total.load(Ordering::Relaxed);
            crate::ctl_log!("gui: apply requested at tx_total={total}");
            log_patch(params);
            shared.apply_requested.store(true, Ordering::Release);
            if rx.port_open.load(Ordering::Relaxed) != 0 {
                if let Ok(mut g) = state.verify_after_apply.lock() {
                    *g = Some(Instant::now());
                }
            }
        }
        if ui
            .add_enabled(gen > 0 && differ > 0, egui::Button::new("Take from MEGAfm"))
            .on_hover_text("Make this device match the MEGAfm: copy the values the MEGAfm reported. Nothing is sent.")
            .on_disabled_hover_text("Nothing to take: no difference from the MEGAfm is known.")
            .clicked()
        {
            let n = load_hardware_into_params(state, shared, setter);
            crate::ctl_log!("gui: took {n} parameters from the unit (dump #{gen})");
        }
    });
    ui.add_space(2.0);
    scene_row(ui, params, setter, shared, state);
    ui.add_space(4.0);

    let links = shared.link_table();
    let mk = |id: &str| marks(shared, &links, id);

    let mk: &dyn Fn(&str) -> Marks = &mk;
    let global = |ui: &mut egui::Ui, diagram_h: f32| {
        let g = &params.global;
        ui.label(heading("Global"));
        let w = ui.available_width();
        let index = g.algorithm.unmodulated_plain_value().clamp(0, 7) as usize;
        algo_diagram(ui, index, g.feedback.unmodulated_plain_value(), egui::vec2(w, diagram_h));
        env_overlay(ui, params, index, egui::vec2(w, if diagram_h >= 150.0 { 92.0 } else { 60.0 }));
        ui.add_space(4.0);
        slider_marked(ui, "Algorithm", &g.algorithm, setter, mk("algorithm"));
        slider_marked(ui, "Feedback", &g.feedback, setter, mk("feedback"));
        slider_marked(ui, "Fat", &g.fat, setter, mk("fat"));
        slider_marked(ui, "Volume", &g.volume, setter, mk("volume"));
        slider_marked(ui, "Fine Tune", &g.fine_tune, setter, mk("fine_tune"));
        slider_marked(ui, "Glide", &g.glide, setter, mk("glide"));
        slider_marked(ui, "Note Prio", &g.note_priority, setter, mk("note_priority"));
        slider_marked(ui, "Voices", &g.voice_mode, setter, mk("voice_mode"));
        slider_marked(ui, "Octave", &g.octave_offset, setter, mk("octave_offset"));
    };
    // Operators as on the unit: 1 2 above, 3 4 below, the MUL matrix between.
    let operators = |ui: &mut egui::Ui| {
        ui.columns(2, |cols| {
            op_block(&mut cols[0], params, setter, shared, mk, 0);
            op_block(&mut cols[1], params, setter, shared, mk, 1);
        });
        ui.add_space(2.0);
        mul_matrix(ui, params, setter, mk);
        ui.add_space(2.0);
        ui.columns(2, |cols| {
            op_block(&mut cols[0], params, setter, shared, mk, 2);
            op_block(&mut cols[1], params, setter, shared, mk, 3);
        });
    };
    let lfo = |ui: &mut egui::Ui, n: usize| {
        let lfo = &params.lfos[n];
        let lm = |field: &str| mk(&format!("lfo_{field}_{}", n + 1));
        // Same colour as this LFO's link squares.
        ui.label(heading(&format!("LFO {}", n + 1)).color(palette::LFO[n]));
        slider_marked(ui, "Shape", &lfo.shape, setter, lm("shape"));
        slider_marked(ui, "Rate", &lfo.rate, setter, lm("rate"));
        slider_marked(ui, "Depth", &lfo.depth, setter, lm("depth"));
        slider_marked(ui, "Looping", &lfo.looping, setter, lm("looping"));
        slider_marked(ui, "Retrig", &lfo.retrigger, setter, lm("retrigger"));
        slider_marked(ui, "Clock", &lfo.clock_sync, setter, lm("clock_sync"));
    };
    let vibrato = |ui: &mut egui::Ui| {
        let v = &params.vibrato;
        ui.label(heading("Vibrato"));
        slider_marked(ui, "Rate", &v.rate, setter, mk("vibrato_rate"));
        slider_marked(ui, "Depth", &v.depth, setter, mk("vibrato_depth"));
        slider_marked(ui, "Clock", &v.clock_sync, setter, mk("vibrato_clock_sync"));
    };
    let arp = |ui: &mut egui::Ui| {
        let a = &params.arp;
        ui.label(heading("Arp"));
        slider_marked(ui, "Mode", &a.mode, setter, mk("arp_mode"));
        slider_marked(ui, "Rate", &a.rate, setter, mk("arp_rate"));
        slider_marked(ui, "Range", &a.range, setter, mk("arp_range"));
        slider_marked(ui, "Clock", &a.clock_sync, setter, mk("arp_clock_sync"));
    };

    let width = ui.available_width();
    if width >= WIDE_W {
        // Global with the algorithm drawing on the left, as on the unit.
        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(egui::vec2(GLOBAL_W, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(GLOBAL_W);
                global(ui, 190.0);
            });
            ui.add_space(16.0);
            let rest = ui.available_width();
            ui.allocate_ui_with_layout(egui::vec2(rest, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(rest);
                operators(ui);
            });
        });
        ui.add_space(4.0);
        ui.separator();
        ui.columns(5, |cols| {
            for (n, col) in cols.iter_mut().take(3).enumerate() {
                lfo(col, n);
            }
            vibrato(&mut cols[3]);
            arp(&mut cols[4]);
        });
    } else {
        operators(ui);
        ui.add_space(4.0);
        ui.separator();
        ui.columns(4, |cols| {
            global(&mut cols[0], 120.0);
            for n in 0..3 {
                lfo(&mut cols[n + 1], n);
            }
            cols[1].add_space(8.0);
            vibrato(&mut cols[1]);
            cols[2].add_space(8.0);
            arp(&mut cols[2]);
        });
    }
    ui.add_space(6.0);
    ui.separator();
    link_matrix(ui, params, shared, &links);
    ui.add_space(6.0);
    ui.separator();

    // ── connection: set once, then closed; the headline carries the state ──
    egui::CollapsingHeader::new(heading("Connection")).id_salt("connection").default_open(false).show(ui, |ui| {
    ui.columns(3, |cols| {
        let c = &params.conn;
        slider(&mut cols[0], "Out Ch", &c.channel, setter);
        slider(&mut cols[0], "Firmware", &c.profile, setter);
        slider(&mut cols[0], "Rate Lim", &c.rate_limit, setter);
        slider(&mut cols[0], "Interval", &c.min_interval_ms, setter);
        midi_in_picker(&mut cols[1], params, shared, state);
        midi_out_picker(&mut cols[1], params, shared, state);
        let mut on = c.follow.value();
        if cols[2]
            .checkbox(&mut on, "Follow panel")
            .on_hover_text(format!(
                "On: turning a knob on the MEGAfm moves it here too, and the host can record it.\n\
                 Needs the MIDI In port. Moves copied so far: {}.",
                shared.follow_applied.load(Ordering::Relaxed)
            ))
            .changed()
        {
            setter.begin_set_parameter(&c.follow);
            setter.set_parameter(&c.follow, on);
            setter.end_set_parameter(&c.follow);
            crate::ctl_log!("gui: follow panel = {on}");
        }
        // Numbers for diagnosis only; the headline is what to read.
        let rx_n = rx.rx.load(Ordering::Relaxed);
        let nrpn_n = rx.rx_nrpn.load(Ordering::Relaxed);
        let port = rx.port_open.load(Ordering::Relaxed);
        let total = shared.tx_total.load(Ordering::Relaxed);
        let depth = shared.queue_depth.load(Ordering::Relaxed);
        let diag = format!(
            "sent {:>6} ({:>3.0}/s, queue {:>3})  received {:>6} ({nrpn_n} knob)",
            total.min(999_999),
            state.tx_per_s.min(999.0),
            depth.min(999),
            rx_n.min(999_999),
        );
        status_line(&mut cols[2], dim(diag).monospace().small()).on_hover_text(
            "Diagnostics. sent: values sent to the MEGAfm since load. received: MIDI from the MEGAfm; \
             knob = knob moves among them.",
        );
        cols[2].horizontal(|ui| {
            if ui
                .add_enabled(port != 0, egui::Button::new("Check again"))
                .on_hover_text("Ask the MEGAfm what it holds and compare. Changes nothing.")
                .on_disabled_hover_text("Choose the MIDI In port first.")
                .clicked()
            {
                crate::ctl_log!("gui: check requested (dump gen {gen})");
                shared.quiet_read.store(true, Ordering::Release);
                shared.read_requested.store(true, Ordering::Release);
            }
        });
    });
    });
}

/// MUL steps in the matrix (registry: 16 steps, step 0 = x0.5).
const MUL_STEPS: usize = 16;
const MUL_OPS: usize = 4;
/// Height of the factor header above the matrix rows.
const MUL_HEAD_H: f32 = 14.0;
/// Matrix rows are taller than a slider row and the cells are capped in
/// width, so the grid stays a compact block instead of stretching thin
/// across a wide window.
const MUL_ROW_H: f32 = 26.0;
const MUL_CELL_MAX_W: f32 = 40.0;
/// Right-hand column of the matrix: each operator's pitch against the MIDI
/// note ("+0 oct +12c"), from Fine Tune, Octave and its MUL.
const MUL_PITCH_W: f32 = 132.0;

/// MUL step under pointer x, for a row whose cells span `left..left + width`
/// in 16 equal cells. Outside the row it clamps to the end cells.
fn mul_step_at(x: f32, left: f32, width: f32) -> i32 {
    let t = (x - left) / width.max(1.0);
    ((t * MUL_STEPS as f32).floor() as i32).clamp(0, MUL_STEPS as i32 - 1)
}

/// Centre x of a step's cell (the inverse of `mul_step_at`).
fn mul_cell_center(step: i32, left: f32, width: f32) -> f32 {
    let step = step.clamp(0, MUL_STEPS as i32 - 1);
    left + (step as f32 + 0.5) * width / MUL_STEPS as f32
}

/// Operator row (0..=3) under pointer y, clamped.
fn mul_row_at(y: f32, top: f32) -> usize {
    (((y - top) / MUL_ROW_H).floor() as i32).clamp(0, MUL_OPS as i32 - 1) as usize
}

/// Factor header text for a column: "0.5", "1" ... "15".
fn mul_header(step: i32) -> String {
    registry::mul_short(step).trim_start_matches('x').to_string()
}

/// 4 x 16 view of the four `op_mul` parameters: one lit cell per operator.
/// Clicking or dragging along a row writes through the same `ParamSetter`
/// gesture as the sliders. The row is fixed at press, so a sloppy vertical
/// move while dragging does not jump operators.
fn mul_matrix(ui: &mut egui::Ui, params: &MegafmParams, setter: &ParamSetter, mk: &dyn Fn(&str) -> Marks) {
    // One click spells a chord across the four operators (harmonics of one
    // fundamental) and tunes its root to the key with Fine Tune.
    ui.horizontal(|ui| {
        ui.label(heading("MUL matrix"));
        ui.add_space(10.0);
        ui.label(dim("chord").small());
        ui.spacing_mut().item_spacing.x = 3.0;
        for chord in registry::CHORDS.iter() {
            let notes: Vec<String> = chord.mul.iter().map(|m| registry::mul_short(*m)).collect();
            let r = ui.add(egui::Button::new(egui::RichText::new(chord.name).small()).min_size(egui::vec2(0.0, 16.0))).on_hover_text(format!(
                "{}: {}.\nSets OP1-4 MUL to {}, Fine Tune to {} (x{} lands on the key) and Algorithm 8, \
                 where every operator sounds.",
                chord.name,
                chord.what,
                notes.join(" "),
                chord.fine,
                chord.root,
            ));
            if r.clicked() {
                for (op, step) in params.ops.iter().zip(chord.mul) {
                    setter.begin_set_parameter(&op.mul);
                    setter.set_parameter(&op.mul, step);
                    setter.end_set_parameter(&op.mul);
                }
                let fine = &params.global.fine_tune;
                setter.begin_set_parameter(fine);
                setter.set_parameter(fine, chord.fine);
                setter.end_set_parameter(fine);
                // A chord needs every operator heard: algorithm 8 (plain value 7).
                let algorithm = &params.global.algorithm;
                if algorithm.unmodulated_plain_value() != 7 {
                    setter.begin_set_parameter(algorithm);
                    setter.set_parameter(algorithm, 7);
                    setter.end_set_parameter(algorithm);
                }
                crate::ctl_log!("gui: chord {} -> mul {:?}, fine {}, algorithm 8", chord.name, chord.mul, chord.fine);
            }
        }
    });
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(width, MUL_HEAD_H + MUL_OPS as f32 * MUL_ROW_H),
        egui::Sense::click_and_drag(),
    );
    let left = rect.left() + LABEL_W;
    let cells_w = (rect.right() - MUL_PITCH_W - left).clamp(1.0, MUL_CELL_MAX_W * MUL_STEPS as f32);
    let cells_right = left + cells_w;
    let top = rect.top() + MUL_HEAD_H;
    let fine = params.global.fine_tune.unmodulated_plain_value();
    let octave = params.global.octave_offset.unmodulated_plain_value();
    let ops: [&IntParam; MUL_OPS] = [
        &params.ops[0].mul,
        &params.ops[1].mul,
        &params.ops[2].mul,
        &params.ops[3].mul,
    ];

    // Gesture: the row is chosen at press and kept until release.
    let active_id = resp.id.with("row");
    let mut active: Option<usize> = ui.data(|d| d.get_temp(active_id));
    let down = resp.is_pointer_button_down_on();
    if down && active.is_none() {
        // A press on the header or on the OP labels is not a cell.
        if let Some(o) = ui.input(|i| i.pointer.press_origin()).filter(|o| o.x >= left && o.x <= cells_right && o.y >= top) {
            let row = mul_row_at(o.y, top);
            setter.begin_set_parameter(ops[row]);
            active = Some(row);
        }
    }
    if let Some(row) = active {
        if let Some(p) = ui.input(|i| i.pointer.latest_pos()) {
            let step = mul_step_at(p.x, left, cells_w);
            if down && step != ops[row].unmodulated_plain_value() {
                setter.set_parameter(ops[row], step);
            }
        }
        if !down {
            setter.end_set_parameter(ops[row]);
            active = None;
        }
    } else if resp.clicked() {
        // Press and release inside one frame: no frame saw the button down.
        if let Some(p) = resp.interact_pointer_pos().filter(|p| p.x >= left && p.x <= cells_right && p.y >= top) {
            let row = mul_row_at(p.y, top);
            let step = mul_step_at(p.x, left, cells_w);
            setter.begin_set_parameter(ops[row]);
            setter.set_parameter(ops[row], step);
            setter.end_set_parameter(ops[row]);
        }
    }
    ui.data_mut(|d| match active {
        Some(r) => d.insert_temp(active_id, r),
        None => d.remove::<usize>(active_id),
    });

    let painter = ui.painter_at(rect);
    let font = egui::FontId::monospace(10.0);
    for step in 0..MUL_STEPS as i32 {
        painter.text(
            egui::pos2(mul_cell_center(step, left, cells_w), rect.top() + MUL_HEAD_H / 2.0),
            egui::Align2::CENTER_CENTER,
            mul_header(step),
            font.clone(),
            palette::DIM,
        );
    }
    painter.text(
        egui::pos2(cells_right + 12.0, rect.top() + MUL_HEAD_H / 2.0),
        egui::Align2::LEFT_CENTER,
        "vs MIDI note",
        egui::FontId::proportional(11.0),
        palette::TEXT,
    );
    let cell_w = cells_w / MUL_STEPS as f32;
    for (row, op) in ops.iter().enumerate() {
        let y = top + row as f32 * MUL_ROW_H;
        painter.text(
            egui::pos2(rect.left(), y + MUL_ROW_H / 2.0),
            egui::Align2::LEFT_CENTER,
            format!("OP{}", row + 1),
            egui::FontId::proportional(12.0),
            palette::OP[row],
        );
        let m = mk(&format!("op_mul_{}", row + 1));
        let lit = op.unmodulated_plain_value().clamp(0, MUL_STEPS as i32 - 1);
        // Same convention as the sliders' ghost: the panel knob's raw
        // position, shown only while it is fresh and not under modulation.
        let hw = m.panel.map(|t| (t * (MUL_STEPS - 1) as f32).round() as i32);
        for step in 0..MUL_STEPS as i32 {
            let cell = egui::Rect::from_min_size(egui::pos2(left + step as f32 * cell_w, y), egui::vec2(cell_w, MUL_ROW_H))
                .shrink2(egui::vec2(1.0, 1.0));
            painter.rect_filled(cell, 2.0, if step == lit { palette::OP[row] } else { palette::CELL });
            if hw == Some(step) {
                painter.rect_stroke(cell, 2.0, egui::Stroke::new(1.5_f32, palette::GHOST), egui::StrokeKind::Inside);
            }
        }
        if m.modulated {
            painter.circle_filled(egui::pos2(cells_right + 5.0, y + MUL_ROW_H / 2.0), 2.5, palette::MOD);
        }
        painter.text(
            egui::pos2(cells_right + 12.0, y + MUL_ROW_H / 2.0),
            egui::Align2::LEFT_CENTER,
            registry::pitch_vs_midi_label(registry::pitch_vs_midi_cents(lit, fine, octave)),
            egui::FontId::proportional(13.0),
            // On an octave of the note played: green. Anything else: plain bright.
            if registry::pitch_on_octave(registry::pitch_vs_midi_cents(lit, fine, octave)) { palette::OK } else { palette::TEXT },
        );
        if hw.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(30));
        }
    }
    if let Some(p) = resp.hover_pos().filter(|p| p.x >= left && p.y >= top) {
        let row = mul_row_at(p.y, top);
        if p.x <= cells_right {
            let step = mul_step_at(p.x, left, cells_w);
            resp.on_hover_text(format!("OP{} MUL {}", row + 1, registry::mul_short(step)));
        } else {
            // Which Fine Tune would put this operator on an octave of the note.
            let step = ops[row].unmodulated_plain_value();
            let tip = match registry::fine_for_octave(step, octave) {
                Some(f) => format!(
                    "OP{} against the MIDI note played: octaves, then semitones (st), then leftover cents (c, 100 to a semitone). \
                     Green = on an octave of the note. Detune is not counted.\nFine Tune {f} puts {} on an octave of it.",
                    row + 1,
                    registry::mul_short(step)
                ),
                None => format!("OP{} against the MIDI note played (detune not counted).", row + 1),
            };
            resp.on_hover_text(tip);
        }
    }
}

/// Rows of the link matrix: (column heading, [(label, registry id)]). The
/// 45 firmware targets (`registry::LFO_LINK_POTS`), laid out like the panel
/// above rather than in the firmware's pot order.
fn link_columns() -> [(String, Vec<(&'static str, String)>); 5] {
    let op = |n: usize| {
        let rows = [
            ("Detune", "detune"),
            ("MUL", "mul"),
            ("Level", "level"),
            ("Attack", "attack"),
            ("Decay", "decay"),
            ("Sus Lvl", "sustain_level"),
            ("Sus Rate", "sustain_rate"),
            ("Release", "release"),
        ];
        (format!("OP {n}"), rows.iter().map(|(l, f)| (*l, format!("op_{f}_{n}"))).collect())
    };
    let other = [
        ("Algorithm", "algorithm"),
        ("Feedback", "feedback"),
        ("Fat", "fat"),
        ("LFO1 Rate", "lfo_rate_1"),
        ("LFO1 Dep", "lfo_depth_1"),
        ("LFO2 Rate", "lfo_rate_2"),
        ("LFO2 Dep", "lfo_depth_2"),
        ("LFO3 Rate", "lfo_rate_3"),
        ("LFO3 Dep", "lfo_depth_3"),
        ("Arp Rate", "arp_rate"),
        ("Arp Range", "arp_range"),
        ("Vib Rate", "vibrato_rate"),
        ("Vib Depth", "vibrato_depth"),
    ];
    [
        op(1),
        op(2),
        op(3),
        op(4),
        ("Other".to_string(), other.iter().map(|(l, i)| (*l, i.to_string())).collect()),
    ]
}

/// The hardware's own three LFOs: which targets each one drives. A toggle
/// writes `NRPN 1000+lfo` through the scheduler (decision 7: not a plugin
/// parameter, not automatable); the table is replaced by every dump.
fn link_matrix(ui: &mut egui::Ui, params: &MegafmParams, shared: &Shared, links: &LfoLinks) {
    let known = if shared.hw_links_known.load(Ordering::Acquire) {
        "Table from the MEGAfm's last report, plus edits made here."
    } else {
        "Not heard from the MEGAfm yet: until then this is the project's saved table."
    };
    let fw41 = params.conn.profile.value() == Profile::Fw41Cc;
    ui.horizontal(|ui| {
        ui.label(heading("LFO links"));
        for lfo in 0..3 {
            ui.label(egui::RichText::new(format!("LFO{}", lfo + 1)).small().strong().color(palette::LFO[lfo]));
        }
        status_line(
            ui,
            dim(format!(
                "the MEGAfm's own LFOs. Operator faders: the three squares under each fader.{}",
                if fw41 { " Links need the 5.0 NRPN profile." } else { "" }
            ))
            .small(),
        )
        .on_hover_text(known);
    });
    // Everything linkable that is not an operator fader, as one wrapped row.
    let other = link_columns().into_iter().last().map(|(_, rows)| rows).unwrap_or_default();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(2.0, 4.0);
        for (label, id) in other {
            let Some(pot) = registry::lfo_link_pot(&id) else { continue };
            ui.allocate_ui_with_layout(egui::vec2(140.0, 18.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.set_min_width(140.0);
                ui.add_sized([72.0, 16.0], egui::Label::new(dim(label)).truncate());
                for lfo in 0..3 {
                    let on = links.get(lfo, pot);
                    let text = egui::RichText::new(format!("{}", lfo + 1)).small().monospace();
                    let text = if on { text.color(palette::BG) } else { text.color(palette::DIM) };
                    let button = egui::Button::new(text)
                        .fill(if on { palette::LFO[lfo] } else { egui::Color32::TRANSPARENT })
                        .min_size(egui::vec2(16.0, 16.0));
                    let value = pot * 2 + !on as u8;
                    let r = ui.add(button).on_hover_text(format!(
                        "{} LFO{} -> {} (NRPN {} = {value})",
                        if on { "Unlink" } else { "Link" },
                        lfo + 1,
                        registry::def(&id).name,
                        1000 + lfo,
                    ));
                    if r.clicked() {
                        crate::ctl_log!("gui: LFO{} {} {id} (pot {pot})", lfo + 1, if on { "unlink" } else { "link" });
                        shared.set_link(lfo, pot, !on);
                    }
                }
            });
        }
    });
}

/// MIDI In port combo box (decision 19): the choice is persisted as midir
/// id + name, never as a list index, and connecting is a background task.
fn midi_in_picker(ui: &mut egui::Ui, params: &MegafmParams, shared: &Shared, state: &EditorState) {
    // Listed by the background poll every 2 s; nothing is opened here.
    let ports = shared.ports.lock().map(|p| p.clone()).unwrap_or_default();
    port_picker(ui, "MIDI In", "midi_in_port", &params.midi_in, &ports, state, Task::Connect, None);
}

/// MIDI Out port for SysEx only (decision 28).
fn midi_out_picker(ui: &mut egui::Ui, params: &MegafmParams, shared: &Shared, state: &EditorState) {
    let ports = shared.out_ports.lock().map(|p| p.clone()).unwrap_or_default();
    let status = match PortStatus::from_i32(shared.out_status.load(Ordering::Relaxed)) {
        PortStatus::Open => "open",
        PortStatus::Missing => "not present",
        PortStatus::Failed => "could not open",
        _ => "none",
    };
    let tip = format!(
        "Only for SysEx, and only needed with official firmware (5.0 NRPN, 5.2+ NRPN): values the \
         MEGAfm refused are sent again on this port, because Bitwig does not pass a plugin's SysEx \
         on. With \"5.3 echo fix\" nothing is refused: leave this at none.\n\
         Choose the same interface port the MEGAfm's MIDI IN is cabled to (the HW Instrument's \
         output). Notes and CCs still go through the host.\nNow: {status}. \
         SysEx sent: {}, confirmed: {}.",
        shared.tx_sysex.load(Ordering::Relaxed),
        shared.tx_sysex_ok.load(Ordering::Relaxed)
    );
    port_picker(ui, "MIDI Out", "midi_out_port", &params.midi_out, &ports, state, Task::ConnectOut, Some(&tip));
    // Decision 28: ALSA will not open a port Bitwig already holds, so say it
    // where the choice is made instead of letting it fail silently.
    if cfg!(target_os = "linux") {
        ui.label(dim("MIDI Out: on Linux it usually cannot open while the host uses the same port. Rarely needed.").small())
            .on_hover_text(tip.as_str());
    }
}

#[allow(clippy::too_many_arguments)]
fn port_picker(
    ui: &mut egui::Ui,
    label: &str,
    salt: &str,
    pref_lock: &std::sync::RwLock<MidiInPref>,
    ports: &[(String, String)],
    state: &EditorState,
    connect: Task,
    tip: Option<&str>,
) {
    let current = pref_lock.read().map(|p| p.clone()).unwrap_or_default();
    let shown = if current.is_set() { current.name.clone() } else { "(none)".to_string() };
    let width = ui.available_width();
    ui.allocate_ui_with_layout(
        egui::vec2(width, ROW_H),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_min_size(egui::vec2(width, ROW_H));
            ui.set_max_width(width);
            ui.allocate_ui_with_layout(
                egui::vec2(LABEL_W, ROW_H),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.set_min_width(LABEL_W);
                    ui.set_max_width(LABEL_W);
                    let r = ui.add(egui::Label::new(dim(label)).truncate());
                    if let Some(t) = tip {
                        r.on_hover_text(t);
                    }
                },
            );
            let mut chosen: Option<MidiInPref> = None;
            egui::ComboBox::from_id_salt(salt)
                .width(width - LABEL_W - ui.spacing().item_spacing.x)
                .selected_text(egui::RichText::new(shown).small())
                .show_ui(ui, |ui| {
                    if ui.selectable_label(!current.is_set(), "(none)").clicked() {
                        chosen = Some(MidiInPref::default());
                    }
                    let current_at = crate::midi_in::match_port(ports, &current.id, &current.name);
                    for (i, (id, name)) in ports.iter().enumerate() {
                        let selected = current.is_set() && current_at == Some(i);
                        if ui.selectable_label(selected, name).clicked() {
                            chosen = Some(MidiInPref { id: id.clone(), name: name.clone() });
                        }
                    }
                });
            if let Some(pref) = chosen {
                if pref != current {
                    crate::ctl_log!("gui: {label} → {:?} (id {:?})", pref.name, pref.id);
                    if let Ok(mut p) = pref_lock.write() {
                        *p = pref;
                    }
                    if let Some(ex) = &state.executor {
                        ex.execute_background(connect);
                    }
                }
            }
        },
    );
}

/// Write the unit's last dump into the host parameters (GUI thread, so the
/// `ParamSetter` path is allowed). Returns how many slots were set.
fn load_hardware_into_params(state: &EditorState, shared: &Shared, setter: &ParamSetter) -> usize {
    // The device now matches the unit: no scene value may override that.
    shared.scene_drop_all.store(true, Ordering::Release);
    // Any Follow gesture still open must end first, or its slot would get a
    // second begin.
    shared.close_gestures(setter.raw_context, true);
    let mut n = 0;
    let mut set = [false; registry::PATCH_LEN];
    // All gestures begin before any ends (decision 26), so the host sees one
    // edit of many parameters rather than PATCH_LEN separate ones.
    for (slot, was_set) in set.iter_mut().enumerate() {
        let Some(plain) = shared.hw_plain(slot) else { continue };
        let ptr = state.ptrs[slot];
        // SAFETY: as above; the raw setter calls are the ones `ParamSetter`
        // makes for a typed parameter, with a pointer bound at editor start.
        unsafe {
            let normalized = ptr.preview_normalized(plain as f32);
            setter.raw_context.raw_begin_set_parameter(ptr);
            setter.raw_context.raw_set_parameter_normalized(ptr, normalized);
        }
        *was_set = true;
        // Base now equals the unit: no need to send it back.
        shared.hw_release[slot].store(true, Ordering::Release);
        shared.undelivered[slot].store(false, Ordering::Relaxed);
        shared.hw_dirty[slot].store(false, Ordering::Release);
        n += 1;
    }
    for (slot, _) in set.iter().enumerate().filter(|(_, s)| **s) {
        // SAFETY: as above.
        unsafe { setter.raw_context.raw_end_set_parameter(state.ptrs[slot]) };
    }
    n
}

#[cfg(test)]
mod tests {
    //! Headless layout regression for the LFO-rate panel jitter (BACKLOG).
    //!
    //! Mechanism: `ParamSlider::with_width()` only sizes the bar; the value box
    //! is drawn afterwards and is as wide as its text. `egui::Ui::columns`
    //! advances the parent by `max(column.min_rect().width()) * n`, so one row
    //! made wide by a long value string widens the whole panel — and a
    //! modulated parameter did that at the LFO rate. The invariant these tests
    //! pin: **the panel's size may not depend on any value text.**
    //!
    //! nih-plug keeps its parameter setters crate-private, so a test cannot
    //! move a parameter. It varies the value *string* instead, which is the
    //! causal variable anyway.

    use super::*;
    use nih_plug_egui::egui;

    #[test]
    fn ghost_sits_on_the_step_the_firmware_hears() {
        // Detune: 8 steps, raw >> 5.
        for step in 0..8u8 {
            let mid = step * 32 + 16;
            assert!((ghost_pos(mid, 8, 5) - step as f32 / 7.0).abs() < 1e-6, "step {step}");
        }
        assert_eq!(ghost_pos(0, 8, 5), 0.0);
        assert_eq!(ghost_pos(255, 8, 5), 1.0);
        // Between two steps the ghost is between their slider positions.
        let p = ghost_pos(32, 8, 5); // first raw of step 1
        assert!(p > 0.0 && p < 1.0 / 7.0);
    }

    /// Longest and shortest MUL texts: `mul_label` (the pre-fix value string,
    /// still used on the "sent MUL" line) vs `mul_short` (what the value box
    /// shows now).
    const LONG: &str = "x15 +47st -49c";
    const SHORT: &str = "x15";

    /// A `GuiContext` that drops every edit; `draw()` only reads.
    struct NullGui;

    impl GuiContext for NullGui {
        fn plugin_api(&self) -> PluginApi {
            PluginApi::Clap
        }
        fn request_resize(&self) -> bool {
            true
        }
        unsafe fn raw_begin_set_parameter(&self, _param: ParamPtr) {}
        unsafe fn raw_set_parameter_normalized(&self, _param: ParamPtr, _normalized: f32) {}
        unsafe fn raw_end_set_parameter(&self, _param: ParamPtr) {}
        fn get_state(&self) -> PluginState {
            unimplemented!("draw() does not serialize state")
        }
        fn set_state(&self, _state: PluginState) {
            unimplemented!("draw() does not restore state")
        }
    }

    /// Lay `body` out headless at `width` x 700 and return the size the parent
    /// would have to reserve for it. Two frames: egui sizes some widgets from
    /// the previous frame's galleys.
    fn layout(width: f32, body: impl Fn(&mut egui::Ui)) -> egui::Vec2 {
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(width, 700.0),
            )),
            ..Default::default()
        };
        let mut size = egui::Vec2::ZERO;
        for _ in 0..2 {
            let _ = ctx.run(input.clone(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(8.0, 4.0);
                    body(ui);
                    size = ui.min_rect().size();
                });
            });
        }
        size
    }

    /// Four columns of `slider()` rows whose value box always reads `text`.
    fn four_columns_of_rows(width: f32, text: &'static str) -> egui::Vec2 {
        let param = IntParam::new("MUL", 1, IntRange::Linear { min: 0, max: 15 })
            .with_value_to_string(Arc::new(move |_| text.to_string()));
        let gui = NullGui;
        let setter = ParamSetter::new(&gui);
        layout(width, |ui| {
            ui.columns(4, |cols| {
                for col in cols.iter_mut() {
                    slider(col, "MUL", &param, &setter);
                }
            });
        })
    }

    /// The regression itself: a long value string must not widen the panel.
    #[test]
    fn row_size_does_not_follow_the_value_text() {
        for width in [MIN_WIDTH, 900.0, 1200.0] {
            let short = four_columns_of_rows(width, SHORT);
            let long = four_columns_of_rows(width, LONG);
            assert_eq!(
                short, long,
                "at {width} px the value text moved the layout: {short:?} vs {long:?}"
            );
        }
    }

    /// The same invariant through the real `draw()`, over the one value text in
    /// it that changes at the LFO rate: the "sent MUL" status line.
    #[test]
    fn panel_size_does_not_follow_the_sent_mul_line() {
        let sizes: Vec<egui::Vec2> = [None, Some(0), Some(15)]
            .iter()
            .map(|sent| {
                let params = MegafmParams::default();
                let shared = Shared::new();
                if let Some(step) = *sent {
                    let slot = registry::slot_of("op_mul_1").expect("op_mul_1 is a patch slot");
                    let raw = registry::patch()[slot].to_raw(step);
                    shared.last_sent[slot].store(raw as i32, Ordering::Relaxed);
                }
                let gui = NullGui;
                let setter = ParamSetter::new(&gui);
                let rx = Counters::default();
                let state = EditorState::new(&params, None);
                layout(MIN_WIDTH, |ui| {
                    draw(ui, &params, &setter, &shared, &rx, &state);
                })
            })
            .collect();
        assert!(
            sizes.windows(2).all(|w| w[0] == w[1]),
            "panel size followed the sent-MUL text: {sizes:?}"
        );
    }

    /// Modulation dots and LFO link ticks are painted, not allocated: the
    /// panel is the same size with and without them.
    #[test]
    fn marks_do_not_move_the_layout() {
        let sizes: Vec<egui::Vec2> = [false, true]
            .iter()
            .map(|marked| {
                let params = MegafmParams::default();
                let shared = Shared::new();
                let _ = shared.links.set(params.lfo_links.clone());
                if *marked {
                    for lfo in 0..3 {
                        for (pot, _) in registry::LFO_LINK_POTS.iter() {
                            shared.set_link(lfo, *pot, true);
                        }
                    }
                    shared.clock.store(1000, Ordering::Relaxed);
                    for m in &shared.modulated_at {
                        m.store(999, Ordering::Relaxed);
                    }
                }
                let gui = NullGui;
                let setter = ParamSetter::new(&gui);
                let rx = Counters::default();
                let state = EditorState::new(&params, None);
                layout(MIN_WIDTH, |ui| draw(ui, &params, &setter, &shared, &rx, &state))
            })
            .collect();
        assert_eq!(sizes[0], sizes[1]);
    }

    fn hl(port: PortStatus, stuck: &[String], dumps: u32, differ: usize) -> String {
        headline(&HeadlineIn {
            port,
            port_open: port == PortStatus::Open,
            port_name: "Fireface Port 1",
            rx: 10,
            rx_nrpn: 4,
            stuck,
            sx_busy: false,
            sx_failed: false,
            sending: false,
            dumps,
            differ,
        })
        .text
    }

    #[test]
    fn headline_puts_what_needs_the_user_first() {
        let arp = vec!["Arp Mode".to_string()];
        assert_eq!(hl(PortStatus::Open, &arp, 1, 3), "Waiting to send Arp Mode - turn any knob on the MEGAfm");
        assert!(hl(PortStatus::None, &arp, 0, 0).ends_with("then Send to MEGAfm"));
        assert!(hl(PortStatus::None, &[], 0, 0).starts_with("Not listening"));
        assert!(hl(PortStatus::Missing, &[], 1, 3).contains("unplugged"));
        assert_eq!(hl(PortStatus::Open, &[], 0, 0), "No answer from the MEGAfm yet");
        assert_eq!(hl(PortStatus::Open, &[], 1, 1), "1 value differs from the MEGAfm");
        assert_eq!(hl(PortStatus::Open, &[], 2, 3), "3 values differ from the MEGAfm");
        assert_eq!(hl(PortStatus::Open, &[], 2, 0), "In sync with the MEGAfm");
    }

    #[test]
    fn headline_says_when_a_sysex_resend_is_under_way_or_failed() {
        let oct = vec!["Octave Offset".to_string()];
        let mk = |busy, failed| {
            headline(&HeadlineIn {
                port: PortStatus::Open,
                port_open: true,
                port_name: "Fireface Port 1",
                rx: 10,
                rx_nrpn: 4,
                stuck: &oct,
                sx_busy: busy,
                sx_failed: failed,
                sending: false,
                dumps: 1,
                differ: 0,
            })
        };
        assert_eq!(mk(true, false).text, "Sending Octave Offset as SysEx");
        assert!(mk(false, false).text.starts_with("Waiting to send"));
        let f = mk(true, true);
        assert!(f.text.starts_with("Waiting to send"), "failed: back to the knob hint");
        assert!(f.detail.contains("SysEx"));
    }

    #[test]
    fn headline_suspects_midi_thru_only_without_knob_data() {
        let mut i = HeadlineIn {
            port: PortStatus::Open,
            port_open: true,
            port_name: "",
            rx: 50,
            rx_nrpn: 0,
            stuck: &[],
            sx_busy: false,
            sx_failed: false,
            sending: false,
            dumps: 0,
            differ: 0,
        };
        assert!(headline(&i).text.contains("MIDI Thru"));
        i.rx_nrpn = 1;
        assert!(!headline(&i).text.contains("MIDI Thru"));
    }

    #[test]
    fn link_matrix_covers_every_firmware_target_once() {
        let mut ids: Vec<String> = link_columns().into_iter().flat_map(|(_, r)| r.into_iter().map(|(_, id)| id)).collect();
        ids.sort();
        let mut want: Vec<String> = registry::LFO_LINK_POTS.iter().map(|(_, id)| id.to_string()).collect();
        want.sort();
        assert_eq!(ids, want);
    }

    /// The row arithmetic must leave the value box its full `VALUE_W` even in
    /// the narrowest window, or `Truncate` would clip "Sequence 1" (72 px in
    /// the Button style) down to "Sequence...".
    #[test]
    fn slider_min_leaves_the_value_box_intact() {
        let gui = NullGui;
        let setter = ParamSetter::new(&gui);
        let param = IntParam::new("MUL", 1, IntRange::Linear { min: 0, max: 15 });
        let budget = std::cell::Cell::new(f32::INFINITY);
        layout(MIN_WIDTH, |ui| {
            ui.columns(4, |cols| {
                for col in cols.iter_mut() {
                    let width = col.available_width();
                    let sp = col.spacing().item_spacing.x;
                    let slider_w =
                        (width - LABEL_W - VALUE_W - sp * 2.0).clamp(SLIDER_MIN, SLIDER_MAX);
                    budget.set(budget.get().min(width - LABEL_W - sp - slider_w - sp));
                    slider(col, "MUL", &param, &setter);
                }
            });
        });
        assert!(
            budget.get() >= VALUE_W,
            "at MIN_WIDTH the value box gets {} px, less than VALUE_W = {VALUE_W}",
            budget.get()
        );
    }

    /// The value box has `VALUE_W` to itself; a longer string would wrap and
    /// make the row taller, which jitters vertically instead of horizontally.
    /// Not a test: writes every shape of one editor frame to the file named
    /// by `MEGAFM_DUMP` (`MEGAFM_DUMP_W` = window width), one primitive per
    /// line, so the layout can be rasterized and looked at without a host.
    /// `cargo test dump_layout -- --ignored`
    #[test]
    #[ignore]
    fn dump_layout() {
        use std::fmt::Write as _;
        let Ok(path) = std::env::var("MEGAFM_DUMP") else { return };
        let width: f32 = std::env::var("MEGAFM_DUMP_W").ok().and_then(|w| w.parse().ok()).unwrap_or(1240.0);
        let all_algos = std::env::var("MEGAFM_DUMP_ALGOS").is_ok();
        let params = MegafmParams::default();
        let gui = NullGui;
        let setter = ParamSetter::new(&gui);
        let shared = Shared::new();
        let rx = Counters::default();
        let state = EditorState::new(&params, None);
        let ctx = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(width, 940.0))),
            ..Default::default()
        };
        let mut shapes = Vec::new();
        for _ in 0..3 {
            let out = ctx.run(input.clone(), |ctx| {
                let mut visuals = egui::Visuals::dark();
                visuals.panel_fill = palette::BG;
                visuals.override_text_color = Some(palette::TEXT);
                ctx.set_visuals(visuals);
                egui::CentralPanel::default().show(ctx, |ui| {
                    if all_algos {
                        // The eight drawings side by side, feedback on for odd ones.
                        ui.horizontal_wrapped(|ui| {
                            for n in 0..8 {
                                algo_diagram(ui, n, (n % 2) as i32, egui::vec2(GLOBAL_W, 190.0));
                            }
                        });
                    } else {
                        draw(ui, &params, &setter, &shared, &rx, &state);
                    }
                });
            });
            shapes = out.shapes;
        }
        fn rgba(c: egui::Color32) -> String {
            format!("{},{},{},{}", c.r(), c.g(), c.b(), c.a())
        }
        fn walk(shape: &egui::Shape, out: &mut String) {
            match shape {
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                egui::Shape::Rect(r) => {
                    let _ = writeln!(out, "R {} {} {} {} {} {} {}", r.rect.left(), r.rect.top(), r.rect.width(), r.rect.height(), rgba(r.fill), r.stroke.width, rgba(r.stroke.color));
                }
                egui::Shape::LineSegment { points, stroke } => {
                    let _ = writeln!(out, "L {} {} {} {} {} {}", points[0].x, points[0].y, points[1].x, points[1].y, stroke.width, rgba(stroke.color));
                }
                egui::Shape::Circle(c) => {
                    let _ = writeln!(out, "C {} {} {} {}", c.center.x, c.center.y, c.radius, rgba(c.fill));
                }
                egui::Shape::Path(p) => {
                    let pts: Vec<String> = p.points.iter().map(|q| format!("{} {}", q.x, q.y)).collect();
                    let _ = writeln!(out, "P {} {}", rgba(p.fill), pts.join(" "));
                    // An open stroked path (the envelope curves) as segments.
                    if let (egui::epaint::ColorMode::Solid(c), true) = (&p.stroke.color, p.stroke.width > 0.0 && !p.closed) {
                        for w in p.points.windows(2) {
                            let _ = writeln!(out, "L {} {} {} {} {} {}", w[0].x, w[0].y, w[1].x, w[1].y, p.stroke.width, rgba(*c));
                        }
                    }
                }
                egui::Shape::Text(t) => {
                    let Some(sec) = t.galley.job.sections.first() else { return };
                    let color = t.override_text_color.unwrap_or(if sec.format.color == egui::Color32::PLACEHOLDER { t.fallback_color } else { sec.format.color });
                    let _ = writeln!(out, "T {} {} {} {} {}", t.pos.x, t.pos.y, sec.format.font_id.size, rgba(color), t.galley.text().replace('\n', " "));
                }
                _ => {}
            }
        }
        let mut out = format!("S {width} 940\n");
        for clipped in &shapes {
            walk(&clipped.shape, &mut out);
        }
        std::fs::write(path, out).unwrap();
    }

    #[test]
    fn envelope_times_follow_the_chip() {
        let base = Env { ar: 0, dr: 10, sl: 15, sr: 31, rr: 8, level: 127 };
        // Full sustain with sr 31 never fades; the level fader sets the height.
        assert_eq!(base.held_db(0.0), 0.0);
        assert_eq!(base.held_db(25.0), 0.0);
        assert!((Env { level: 87, ..base }.held_db(1.0) - 30.0).abs() < 0.01);
        // sr 16 (chip rate 30) is gone in about a second, whatever the key does.
        let fading = Env { sr: 16, ..base };
        assert!(fading.held_db(0.3) < ENV_FLOOR_DB && fading.held_db(1.5) >= ENV_FLOOR_DB, "{}", fading.held_db(1.0));
        // A higher fader is slower, for every rate.
        assert!(Env { ar: 25, ..base }.held_db(0.05) > Env { ar: 5, ..base }.held_db(0.05));
        // The top of the attack fader never opens; one step below it does.
        assert!(Env { ar: 31, ..base }.held_db(25.0) >= ENV_FLOOR_DB);
        assert!(Env { ar: 30, ..base }.held_db(25.0) < 1.0);
        assert!(Env { sr: 20, ..base }.held_db(1.0) < Env { sr: 10, ..base }.held_db(1.0));
        assert!(Env { rr: 15, ..base }.released_db(0.1) < Env { rr: 2, ..base }.released_db(0.1));
        let (slow, fast) = (Env { dr: 25, sl: 0, ..base }, Env { dr: 5, sl: 0, ..base });
        assert!(slow.held_db(0.05) < fast.held_db(0.05));
        // Never louder over time once the attack is done, and one step of
        // sustain level never jumps (it did between 14 and 15 once).
        for sl in 0..=15 {
            let e = Env { ar: 18, dr: 27, sl, sr: 22, rr: 15, level: 126 };
            let mut last = e.held_db(1.0);
            for k in 1..200 {
                let db = e.held_db(1.0 + k as f32 * 0.1);
                assert!(db >= last - 1e-3, "sl {sl}");
                last = db;
            }
            // With a decay faster than the sustain rate, one step of sustain
            // level moves the curve by about its own 3 dB. (A decay slower
            // than the sustain rate really does jump at 15: the chip skips
            // the slow decay altogether.)
            if (1..14).contains(&sl) {
                let (quick, next) = (Env { dr: 8, ..e }, Env { dr: 8, sl: sl + 1, ..e });
                assert!((quick.held_db(2.0) - next.held_db(2.0)).abs() < 6.0, "sl {sl}");
            }
        }
        assert!(env_time(0.0) == ENV_T0 && (env_time(1.0) - ENV_T1).abs() < 1e-3);
        assert_eq!((env_height(0.0), env_height(ENV_FLOOR_DB + 5.0)), (1.0, 0.0));
    }

    #[test]
    fn algorithm_table_is_wired_sanely() {
        for (n, a) in ALGOS.iter().enumerate() {
            assert!(a.carriers.iter().any(|c| *c), "algorithm {n} has no carrier");
            for i in 0..4 {
                let feeds = a.edges.iter().any(|&(from, _)| from == i);
                // Heard or modulating something, never both dropped.
                assert!(a.carriers[i] || feeds, "algorithm {n}: operator {} goes nowhere", i + 1);
                assert!((0.0..=2.0).contains(&a.pos[i].1) && (0.0..=3.0).contains(&a.pos[i].0));
                for j in 0..i {
                    assert_ne!(a.pos[i], a.pos[j], "algorithm {n}: boxes overlap");
                }
            }
            for &(from, to) in a.edges {
                assert!(from < to && to < 4, "algorithm {n}: edge {from}->{to}");
                assert!(a.pos[from].1 <= a.pos[to].1, "algorithm {n}: edge {from}->{to} flows upwards");
            }
        }
        // Carrier counts per YM2612 algorithm.
        let counts: Vec<usize> = ALGOS.iter().map(|a| a.carriers.iter().filter(|c| **c).count()).collect();
        assert_eq!(counts, [1, 1, 1, 1, 2, 3, 3, 4]);
    }

    #[test]
    fn vfader_pointer_maps_bottom_to_zero() {
        assert_eq!(vfader_t(100.0 + VF_TRACK_H, 100.0, VF_TRACK_H), 0.0);
        assert_eq!(vfader_t(100.0, 100.0, VF_TRACK_H), 1.0);
        assert_eq!(vfader_t(100.0 + VF_TRACK_H / 2.0, 100.0, VF_TRACK_H), 0.5);
        assert_eq!(vfader_t(-500.0, 100.0, VF_TRACK_H), 1.0);
        assert_eq!(vfader_t(5000.0, 100.0, VF_TRACK_H), 0.0);
    }

    #[test]
    fn mul_hit_test_edges() {
        let (left, w) = (100.0, 640.0);
        assert_eq!(mul_step_at(left, left, w), 0);
        assert_eq!(mul_step_at(left + w - 0.01, left, w), 15);
        assert_eq!(mul_step_at(left - 500.0, left, w), 0, "left of the row clamps");
        assert_eq!(mul_step_at(left + w + 500.0, left, w), 15, "right of the row clamps");
        assert_eq!(mul_step_at(left + w, left, w), 15);
        for step in 0..16 {
            assert_eq!(mul_step_at(mul_cell_center(step, left, w), left, w), step, "round trip");
        }
        assert_eq!(mul_cell_center(-3, left, w), mul_cell_center(0, left, w));
        assert_eq!(mul_cell_center(99, left, w), mul_cell_center(15, left, w));
        assert_eq!(mul_row_at(-10.0, 50.0), 0);
        assert_eq!(mul_row_at(50.0 + MUL_ROW_H * 2.5, 50.0), 2);
        assert_eq!(mul_row_at(5000.0, 50.0), 3);
        assert_eq!(mul_header(0), "0.5");
        assert_eq!(mul_header(15), "15");
    }

    #[test]
    fn mul_matrix_fits_at_min_width_and_scales() {
        for width in [MIN_WIDTH, 1000.0, 1400.0] {
            let params = MegafmParams::default();
            let gui = NullGui;
            let setter = ParamSetter::new(&gui);
            let size = layout(width, |ui| {
                mul_matrix(ui, &params, &setter, &|_| Marks::default());
            });
            assert!(size.x <= width + 0.5, "matrix {size:?} overflows {width}");
            assert!(size.y >= MUL_HEAD_H + 4.0 * MUL_ROW_H, "matrix height {size:?}");
        }
        // Cells stay usable at the narrowest width.
        assert!((MIN_WIDTH - 16.0 - 2.0 * SIDE_MARGIN_NARROW - LABEL_W - MUL_PITCH_W) / MUL_STEPS as f32 >= 32.0);
    }

    #[test]
    fn mul_value_text_stays_within_the_value_box() {
        for step in 0..=15 {
            let s = registry::mul_short(step);
            assert!(
                s.len() <= 4,
                "mul_short({step}) = {s:?} is longer than the 4-char budget"
            );
        }
    }
}
