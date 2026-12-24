//! "Choose what to transcribe": a preview of the media over a timeline split into sections
//! that are kept or skipped. The media file is never changed; the editor only hands back the
//! time ranges to transcribe, so transcript times keep matching the original.

#[cfg(windows)]
use crate::engine::preview::Player;
use crate::engine::preview::{grab_frame, peaks};
use crate::importer::{decode_audio, probe, ImportError, SAMPLE_RATE};
use crate::timeline::Timeline;
use crate::ui::i18n::Strings;
use crate::ui::icons::{paint_icon, Icon};
use crate::ui::theme::ThemePalette;
use crate::ui::widgets::{
    action_button_styled, chamfer_frame_shape, control_row, dither_progress_bar, ghost_button,
    paint_corner_brackets, paint_hazard_stripes, paint_reticle, row_with_note, CONTROL_H,
};
use egui::{
    pos2, vec2, Align, Align2, Color32, ColorImage, CornerRadius, CursorIcon, FontId, Frame, Image,
    Key, Layout, Margin, Painter, Rect, Response, RichText, Sense, Shape, Stroke, TextureHandle,
    TextureOptions, Ui, Vec2,
};
use egui::epaint::RectShape;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const PEAKS_PER_SEC: usize = 50;
const THUMBS: usize = 24;
const THUMB_W: u32 = 160;
const THUMB_H: u32 = 90;
const FRAME_W: u32 = 640;
const FRAME_H: u32 = 360;
/// The most zoomed-in view shows this many seconds.
const MIN_SPAN: f64 = 2.0;
const RULER_H: f32 = 30.0;
const STRIP_H: f32 = 54.0;
const WAVE_H: f32 = 90.0;
/// Hit radius in points for grabbing a cut line to trim left/right.
const CUT_HIT_PX: f32 = 7.0;
/// Narrowest the footer hint may get beside the buttons (about two lines) before it moves below
/// them.
const MIN_HINT_W: f32 = 300.0;
/// Corner radius of the timeline body (thumbnails and waveform).
const BODY_RADIUS: u8 = 2;

/// Rounds only the corners of `r` that lie on the matching corners of `body`, so shapes
/// painted at the body's edge follow its rounding. `top` and `bottom` say which rows may round.
fn body_corners(r: Rect, body: Rect, radius: u8, top: bool, bottom: bool) -> CornerRadius {
    let left = r.left() <= body.left() + 0.5;
    let right = r.right() >= body.right() - 0.5;
    let on = |yes: bool| if yes { radius } else { 0 };
    CornerRadius {
        nw: on(top && left),
        ne: on(top && right),
        sw: on(bottom && left),
        se: on(bottom && right),
    }
}

/// What the editor works on: a dropped file, or a saved item transcribed again.
#[derive(Debug, Clone)]
pub struct EditorTarget {
    pub path: PathBuf,
    pub replace: Option<String>,
    pub title: String,
}

pub enum EditorAction {
    Cancel,
    /// The ranges to transcribe; `None` when everything is kept.
    Transcribe(Option<Vec<(f64, f64)>>),
}

#[derive(Clone, Copy, PartialEq)]
enum DragMode {
    None,
    /// Dragging the top ruler or playhead handle to scrub.
    Scrub,
    /// Pressed on the Filmora-style playhead scissors cap: click cuts, drag scrubs.
    PlayheadCap { start_x: f32 },
    /// Dragging an existing cut boundary left/right to trim.
    MoveCut(usize),
    /// Dragging across the waveform/track body to select a time range.
    SelectRange { anchor_x: f32, anchor_t: f64, active: bool },
}

struct Media {
    duration: f64,
    has_video: bool,
    peaks: Vec<f32>,
}

#[derive(Default)]
struct Shared {
    progress: f32,
    media: Option<Media>,
    error: Option<String>,
    thumbs: Vec<(usize, Vec<u8>)>,
    frame: Option<Vec<u8>>,
}

#[derive(Default)]
struct FrameRequests {
    latest: Mutex<Option<f64>>,
    wake: Condvar,
}

pub struct Editor {
    pub target: EditorTarget,
    samples: PathBuf,
    shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
    requests: Arc<FrameRequests>,
    workers: Vec<JoinHandle<()>>,

    ready: bool,
    error: Option<String>,
    progress: f32,
    duration: f64,
    has_video: bool,
    peaks: Vec<f32>,
    loudest: f32,
    timeline: Timeline,

    selected: Option<usize>,
    /// Active dragged range `[t0, t1]` on the timeline (unordered until normalized).
    range: Option<(f64, f64)>,
    drag: DragMode,
    playhead: f64,
    view: (f64, f64),
    scrubbing_resume: bool,
    #[cfg(windows)]
    player: Option<Player>,
    thumbs: Vec<Option<TextureHandle>>,
    frame: Option<TextureHandle>,
    requested: Option<(f64, Instant)>,
    notice: Option<String>,
}

impl Editor {
    pub fn open(ctx: &egui::Context, ffmpeg: String, target: EditorTarget) -> Self {
        let dir = crate::paths::data_dir().join("preview");
        // Only one editor at a time: whatever is here was left behind by an earlier one.
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let samples = dir.join(format!("{nanos}.f32"));

        let shared = Arc::new(Mutex::new(Shared::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let requests = Arc::new(FrameRequests::default());

        let loader = {
            let (ctx, ffmpeg, path, samples) = (ctx.clone(), ffmpeg.clone(), target.path.clone(), samples.clone());
            let (shared, stop) = (Arc::clone(&shared), Arc::clone(&stop));
            thread::spawn(move || load(&ctx, &ffmpeg, &path, &samples, &shared, &stop))
        };
        let framer = {
            let (ctx, path) = (ctx.clone(), target.path.clone());
            let (shared, stop, requests) = (Arc::clone(&shared), Arc::clone(&stop), Arc::clone(&requests));
            thread::spawn(move || serve_frames(&ctx, &ffmpeg, &path, &shared, &stop, &requests))
        };

        Self {
            target,
            samples,
            shared,
            stop,
            requests,
            workers: vec![loader, framer],
            ready: false,
            error: None,
            progress: 0.0,
            duration: 0.0,
            has_video: false,
            peaks: Vec::new(),
            loudest: 0.05,
            timeline: Timeline::new(0.0),
            selected: None,
            range: None,
            drag: DragMode::None,
            playhead: 0.0,
            view: (0.0, 0.0),
            scrubbing_resume: false,
            #[cfg(windows)]
            player: None,
            thumbs: Vec::new(),
            frame: None,
            requested: None,
            notice: None,
        }
    }

    /// Picks up background results and keeps playback, the view and the frame in step.
    fn poll(&mut self, ctx: &egui::Context) {
        {
            let mut sh = self.shared.lock().unwrap();
            self.progress = sh.progress;
            if let Some(err) = sh.error.take() {
                self.error = Some(err);
            }
            if let Some(media) = sh.media.take() {
                self.duration = media.duration;
                self.has_video = media.has_video;
                self.loudest = media.peaks.iter().copied().fold(0.05_f32, f32::max);
                self.peaks = media.peaks;
                self.timeline = Timeline::new(media.duration);
                self.view = (0.0, media.duration.max(0.1));
                self.thumbs = vec![None; THUMBS];
                self.ready = true;
            }
            for (i, px) in sh.thumbs.drain(..) {
                let img = ColorImage::from_rgba_unmultiplied([THUMB_W as usize, THUMB_H as usize], &px);
                if let Some(slot) = self.thumbs.get_mut(i) {
                    *slot = Some(ctx.load_texture(format!("editor-thumb-{i}"), img, TextureOptions::LINEAR));
                }
            }
            if let Some(px) = sh.frame.take() {
                let img = ColorImage::from_rgba_unmultiplied([FRAME_W as usize, FRAME_H as usize], &px);
                match &mut self.frame {
                    Some(tex) => tex.set(img, TextureOptions::LINEAR),
                    None => self.frame = Some(ctx.load_texture("editor-frame", img, TextureOptions::LINEAR)),
                }
            }
        }

        #[cfg(windows)]
        if let Some(player) = &self.player {
            self.playhead = player.position().min(self.duration);
            if player.is_finished() {
                self.player = None;
            }
            ctx.request_repaint();
            // Keep the playhead on screen while zoomed in.
            let span = self.view.1 - self.view.0;
            if self.playhead > self.view.1 - span * 0.05 || self.playhead < self.view.0 {
                self.set_view(self.playhead - span * 0.1, span);
            }
        }

        if self.ready && self.has_video {
            let now = Instant::now();
            let due = match self.requested {
                None => true,
                Some((at, when)) => {
                    (at - self.playhead).abs() > 0.04
                        && (!self.is_playing() || now.duration_since(when) > Duration::from_millis(150))
                }
            };
            if due {
                *self.requests.latest.lock().unwrap() = Some(self.playhead);
                self.requests.wake.notify_one();
                self.requested = Some((self.playhead, now));
            }
        }
    }

    fn is_playing(&self) -> bool {
        #[cfg(windows)]
        {
            self.player.is_some()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    fn play(&mut self) {
        #[cfg(windows)]
        {
            let from = if self.playhead >= self.duration - 0.05 { 0.0 } else { self.playhead };
            match Player::start(&self.samples, from, SAMPLE_RATE as u32) {
                Ok(p) => {
                    self.playhead = from;
                    self.player = Some(p);
                }
                Err(err) => self.notice = Some(err),
            }
        }
    }

    fn pause(&mut self) {
        #[cfg(windows)]
        {
            self.player = None;
        }
    }

    fn toggle_play(&mut self) {
        if self.is_playing() {
            self.pause();
        } else {
            self.play();
        }
    }

    fn seek(&mut self, t: f64) {
        let was_playing = self.is_playing();
        self.pause();
        self.playhead = t.clamp(0.0, self.duration);
        if was_playing {
            self.play();
        }
    }

    fn set_view(&mut self, start: f64, span: f64) {
        let span = span.clamp(MIN_SPAN.min(self.duration), self.duration.max(0.1));
        let start = start.clamp(0.0, (self.duration - span).max(0.0));
        self.view = (start, start + span);
    }

    fn normalized_range(&self) -> Option<(f64, f64)> {
        let (a, b) = self.range?;
        let lo = a.min(b).clamp(0.0, self.duration);
        let hi = a.max(b).clamp(0.0, self.duration);
        if hi - lo >= crate::timeline::MIN_SECTION {
            Some((lo, hi))
        } else {
            None
        }
    }

    fn split(&mut self) {
        self.range = None;
        if self.timeline.split_at(self.playhead) {
            self.selected = Some(self.timeline.section_at(self.playhead));
        }
    }

    fn apply_range_keep(&mut self, keep: bool) {
        if let Some((a, b)) = self.normalized_range() {
            if self.timeline.set_range_keep(a, b, keep) {
                self.clamp_selection();
                self.selected = Some(self.timeline.section_at((a + b) * 0.5));
            }
            self.range = None;
        }
    }

    fn apply_keep_only_range(&mut self) {
        if let Some((a, b)) = self.normalized_range() {
            if self.timeline.keep_only_range(a, b) {
                self.clamp_selection();
                self.selected = Some(self.timeline.section_at((a + b) * 0.5));
            }
            self.range = None;
        }
    }

    fn active_section_index(&self) -> usize {
        self.selected
            .filter(|&i| i < self.timeline.sections().len())
            .unwrap_or_else(|| self.timeline.section_at(self.playhead))
    }

    fn paint(&mut self, keep: bool) {
        if self.normalized_range().is_some() {
            self.apply_range_keep(keep);
            return;
        }
        let index = self.active_section_index();
        self.timeline.set_keep(index, keep);
    }

    fn zoom_by(&mut self, factor: f64) {
        let (v0, v1) = self.view;
        let cur_span = (v1 - v0).max(1e-6);
        let new_span = (cur_span / factor).clamp(MIN_SPAN.min(self.duration), self.duration.max(0.1));
        let anchor = self.playhead.clamp(v0, v1);
        let frac = (anchor - v0) / cur_span;
        self.set_view(anchor - frac * new_span, new_span);
    }

    fn clamp_selection(&mut self) {
        if self.selected.is_some_and(|i| i >= self.timeline.sections().len()) {
            self.selected = None;
        }
    }

    fn handle_keys(&mut self, ui: &Ui) {
        if ui.ctx().egui_wants_keyboard_input() {
            return;
        }
        let (space, cut, del, undo, redo, left, right, home, end, esc, shift) = ui.input(|i| {
            let cmd = i.modifiers.command;
            (
                i.key_pressed(Key::Space),
                (i.key_pressed(Key::S) && !cmd) || (cmd && i.key_pressed(Key::B)),
                i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace),
                cmd && i.key_pressed(Key::Z) && !i.modifiers.shift,
                cmd && (i.key_pressed(Key::Y) || (i.key_pressed(Key::Z) && i.modifiers.shift)),
                i.key_pressed(Key::ArrowLeft),
                i.key_pressed(Key::ArrowRight),
                i.key_pressed(Key::Home),
                i.key_pressed(Key::End),
                i.key_pressed(Key::Escape),
                i.modifiers.shift,
            )
        });
        if space {
            self.toggle_play();
        }
        if cut {
            self.split();
        }
        if del {
            self.paint(false);
        }
        if undo && self.timeline.undo() {
            self.range = None;
            self.clamp_selection();
        }
        if redo && self.timeline.redo() {
            self.range = None;
            self.clamp_selection();
        }
        let step = if shift { 5.0 } else { 1.0 };
        if left {
            self.seek(self.playhead - step);
        }
        if right {
            self.seek(self.playhead + step);
        }
        if home {
            self.seek(0.0);
        }
        if end {
            self.seek(self.duration);
        }
        if esc {
            self.range = None;
        }
    }

    /// Draws the editor; returns what the user decided, if anything.
    pub fn ui(&mut self, ui: &mut Ui, p: &ThemePalette, s: &Strings) -> Option<EditorAction> {
        self.poll(ui.ctx());
        let mut action = None;
        let bg_idx = ui.painter().add(Shape::Noop);
        let frame_resp = Frame::new()
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::NONE)
            .inner_margin(Margin::symmetric(24, 20))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                // Top industrial telemetry header strip
                ui.horizontal(|ui| {
                    let (hz_r, _) = ui.allocate_exact_size(vec2(30.0, 8.0), Sense::hover());
                    paint_hazard_stripes(ui.painter(), hz_r, p.accent, 5.0, 1.8);
                    ui.label(
                        RichText::new("TIMELINE // SEGMENT EDITOR")
                            .font(semibold(9.5))
                            .color(p.text3),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (ret_r, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                        paint_reticle(ui.painter(), ret_r.center(), 3.2, p.border_strong);
                    });
                });
                ui.add_space(6.0);

                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new(s.editor_title).font(semibold(17.0)).color(p.text));
                        ui.add(
                            egui::Label::new(RichText::new(&self.target.title).size(12.5).color(p.text2))
                                .truncate(),
                        );
                    });
                });
                ui.add_space(14.0);

                if let Some(err) = &self.error {
                    ui.label(RichText::new(err).size(13.0).color(p.danger));
                    ui.add_space(14.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ghost_button(ui, None, s.cancel, p, false).clicked() {
                            action = Some(EditorAction::Cancel);
                        }
                    });
                    return;
                }
                if !self.ready {
                    ui.label(RichText::new(s.preview_loading).size(13.0).color(p.text2));
                    ui.add_space(8.0);
                    dither_progress_bar(ui, self.progress, 12.0, p);
                    ui.add_space(14.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ghost_button(ui, None, s.cancel, p, false).clicked() {
                            action = Some(EditorAction::Cancel);
                        }
                    });
                    ui.ctx().request_repaint_after(Duration::from_millis(100));
                    return;
                }

                if self.has_video {
                    self.draw_frame(ui, p);
                    ui.add_space(12.0);
                }
                self.draw_tools(ui, p, s);
                ui.add_space(10.0);
                self.draw_timeline(ui, p, s);
                // After the timeline, so a key pressed with a click acts on the new playhead.
                self.handle_keys(ui);
                ui.add_space(12.0);
                action = self.draw_footer(ui, p, s);
            });
        ui.painter().set(
            bg_idx,
            chamfer_frame_shape(
                frame_resp.response.rect,
                12.0,
                p.surface,
                Stroke::new(1.0_f32, p.border_strong),
            ),
        );
        action
    }

    fn draw_frame(&mut self, ui: &mut Ui, p: &ThemePalette) {
        let w = ui.available_width();
        // Leave room for the tools, timeline and footer in short windows.
        let room = (ui.ctx().content_rect().height() - 510.0).clamp(150.0, 300.0);
        let h = (w * 9.0 / 16.0).min(room);
        let (row, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
        let rect = Rect::from_center_size(row.center(), vec2(h * 16.0 / 9.0, h));
        ui.painter().rect_filled(rect, CornerRadius::same(2), Color32::BLACK);
        match &self.frame {
            Some(tex) => {
                ui.put(rect, Image::new((tex.id(), rect.size())).corner_radius(2));
            }
            None => {
                ui.painter().text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    "…",
                    FontId::proportional(20.0),
                    p.text3,
                );
            }
        }
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(2),
            Stroke::new(1.0_f32, p.border_strong),
            egui::StrokeKind::Inside,
        );
        paint_corner_brackets(ui.painter(), rect.shrink(5.0), 9.0, p.accent.gamma_multiply(0.85));
    }

    fn draw_tools(&mut self, ui: &mut Ui, p: &ThemePalette, s: &Strings) {
        control_row(ui, |ui| {
            let playing = self.is_playing();
            let clock_txt = format!("{} / {}", clock(self.playhead), clock(self.duration));
            if tool_button(
                ui,
                if playing { Icon::Pause } else { Icon::Play },
                &clock_txt,
                playing,
                true,
                p,
            )
            .on_hover_text("Space")
            .clicked()
            {
                self.toggle_play();
            }
            ui.add_space(8.0);
            if tool_button(ui, Icon::Scissors, s.split, false, true, p)
                .on_hover_text("S / Ctrl+B")
                .clicked()
            {
                self.split();
            }

            if self.normalized_range().is_some() {
                // Range-selected contextual actions (1-click skip / keep-only / keep)
                if tool_button(ui, Icon::Skip, s.skip_range, true, true, p)
                    .on_hover_text("Supr / Del")
                    .clicked()
                {
                    self.apply_range_keep(false);
                }
                if tool_button(ui, Icon::Check, s.only_range, false, true, p).clicked() {
                    self.apply_keep_only_range();
                }
                if tool_button(ui, Icon::Check, s.keep_range, false, true, p).clicked() {
                    self.apply_range_keep(true);
                }
                if compact_tool_button(ui, "×", true, p)
                    .on_hover_text("Esc")
                    .clicked()
                {
                    self.range = None;
                }
            } else {
                // Single-clip immediate toggle (no confusing sticky brush mode)
                let idx = self.active_section_index();
                let is_kept = self.timeline.sections().get(idx).map(|sec| sec.keep).unwrap_or(true);
                if is_kept {
                    if tool_button(ui, Icon::Skip, s.skip_part, false, true, p)
                        .on_hover_text("Supr / Del")
                        .clicked()
                    {
                        self.timeline.set_keep(idx, false);
                    }
                } else if tool_button(ui, Icon::Check, s.keep, true, true, p).clicked() {
                    self.timeline.set_keep(idx, true);
                }
                if !self.timeline.keeps_everything()
                    && tool_button(ui, Icon::Retry, s.keep_all, false, true, p).clicked()
                {
                    self.timeline.keep_all();
                    self.clamp_selection();
                }
            }

            ui.add_space(8.0);
            let (can_undo, can_redo) = (self.timeline.can_undo(), self.timeline.can_redo());
            if tool_button(ui, Icon::Undo, s.undo, false, can_undo, p)
                .on_hover_text("Ctrl+Z")
                .clicked()
                && self.timeline.undo()
            {
                self.range = None;
                self.clamp_selection();
            }
            if tool_button(ui, Icon::Redo, s.redo, false, can_redo, p)
                .on_hover_text("Ctrl+Y")
                .clicked()
                && self.timeline.redo()
            {
                self.range = None;
                self.clamp_selection();
            }

            // Compact zoom controls (works alongside Ctrl + scroll)
            if self.duration > MIN_SPAN {
                ui.add_space(8.0);
                let span = self.view.1 - self.view.0;
                let zoomed_in = span < self.duration - 0.05;
                let can_zoom_in = span > MIN_SPAN + 0.05;
                if compact_tool_button(ui, "−", zoomed_in, p)
                    .on_hover_text("Zoom -")
                    .clicked()
                {
                    self.zoom_by(0.6);
                }
                if compact_tool_button(ui, "+", can_zoom_in, p)
                    .on_hover_text("Zoom +")
                    .clicked()
                {
                    self.zoom_by(1.65);
                }
                if zoomed_in && compact_tool_button(ui, "100%", true, p).clicked() {
                    self.view = (0.0, self.duration.max(0.1));
                }
            }
        });
    }

    fn draw_timeline(&mut self, ui: &mut Ui, p: &ThemePalette, s: &Strings) {
        let strip_h = if self.has_video { STRIP_H } else { 0.0 };
        let size = vec2(ui.available_width(), RULER_H + strip_h + WAVE_H);
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let body = Rect::from_min_max(pos2(rect.left(), rect.top() + RULER_H), rect.max);
        let wave = Rect::from_min_max(pos2(rect.left(), body.top() + strip_h), rect.max);
        let (v0, v1) = self.view;
        let span = (v1 - v0).max(1e-6);
        let x_of = |t: f64| rect.left() + ((t - v0) / span) as f32 * rect.width();
        let t_of = |x: f32| v0 + ((x - rect.left()) / rect.width()) as f64 * span;

        let playhead_x = x_of(self.playhead);
        let cap_rect = Rect::from_center_size(
            pos2(playhead_x.clamp(rect.left() + 12.0, rect.right() - 12.0), rect.top() + 11.0),
            vec2(24.0, 20.0),
        );

        let hovered_cut = self.timeline_input(ui, &resp, rect, body, cap_rect, x_of, t_of);

        let painter = ui.painter_at(rect);
        painter.rect_filled(body, CornerRadius::same(BODY_RADIUS), p.bg);
        self.paint_ruler(&painter, rect, p, x_of);
        if self.has_video {
            self.paint_thumbs(
                &painter,
                Rect::from_min_size(body.min, vec2(rect.width(), strip_h)),
                p,
                t_of,
            );
        }
        self.paint_wave(&painter, wave, p, t_of);
        self.paint_sections(&painter, body, p, s, x_of, hovered_cut);
        self.paint_range(&painter, body, p, x_of);

        // Subtle hover guide line (not shown while hovering the scissors button)
        let hovering_cap = resp.hover_pos().is_some_and(|pos| cap_rect.contains(pos));
        if let Some(pos) = resp.hover_pos() {
            if !hovering_cap && hovered_cut.is_none() {
                painter.line_segment(
                    [pos2(pos.x, body.top()), pos2(pos.x, body.bottom())],
                    Stroke::new(1.0_f32, p.text3.gamma_multiply(0.45)),
                );
            }
        }

        // Filmora-style red playhead with clickable Scissors cap right on the handle
        let x = x_of(self.playhead);
        if x >= rect.left() - 1.0 && x <= rect.right() + 1.0 {
            let cap = Rect::from_center_size(
                pos2(x.clamp(rect.left() + 12.0, rect.right() - 12.0), rect.top() + 11.0),
                vec2(24.0, 20.0),
            );
            painter.line_segment(
                [pos2(x, cap.bottom()), pos2(x, body.bottom())],
                Stroke::new(2.0_f32, p.rec),
            );
            // Small downward pointer triangle beneath the cap
            painter.add(Shape::convex_polygon(
                vec![
                    pos2(x - 4.5, cap.bottom() - 1.0),
                    pos2(x + 4.5, cap.bottom() - 1.0),
                    pos2(x, cap.bottom() + 5.0),
                ],
                p.rec,
                Stroke::NONE,
            ));
            let cap_fill = if hovering_cap { p.accent } else { p.rec };
            painter.rect_filled(cap, CornerRadius::same(2), cap_fill);
            paint_icon(
                &painter,
                Rect::from_center_size(cap.center(), vec2(12.0, 12.0)),
                Icon::Scissors,
                if hovering_cap { p.on_accent } else { Color32::WHITE },
            );
            if hovering_cap {
                resp.clone().on_hover_text(s.playhead_cut_tip);
            }
        }

        painter.rect_stroke(
            body,
            CornerRadius::same(BODY_RADIUS),
            Stroke::new(1.0_f32, p.border),
            egui::StrokeKind::Inside,
        );
    }

    fn hit_test_cut(&self, pos: egui::Pos2, body: Rect, x_of: &impl Fn(f64) -> f32) -> Option<usize> {
        if !body.contains(pos) {
            return None;
        }
        let sections = self.timeline.sections();
        let mut best: Option<(usize, f32)> = None;
        for (i, sec) in sections.iter().enumerate().skip(1) {
            let cx = x_of(sec.start);
            let dist = (pos.x - cx).abs();
            if dist <= CUT_HIT_PX && best.map(|(_, d)| dist < d).unwrap_or(true) {
                best = Some((i, dist));
            }
        }
        best.map(|(i, _)| i)
    }

    #[allow(clippy::too_many_arguments)]
    fn timeline_input(
        &mut self,
        ui: &Ui,
        resp: &Response,
        rect: Rect,
        body: Rect,
        cap_rect: Rect,
        x_of: impl Fn(f64) -> f32,
        t_of: impl Fn(f32) -> f64,
    ) -> Option<usize> {
        let primary_pressed = ui.input(|i| i.pointer.primary_pressed());
        let primary_down = ui.input(|i| i.pointer.primary_down());
        let primary_released = ui.input(|i| i.pointer.primary_released());

        // Start a gesture on pointer-down inside the timeline
        if primary_pressed {
            if let Some(pos) = resp.interact_pointer_pos().or_else(|| resp.hover_pos()) {
                if rect.contains(pos) {
                    let t = t_of(pos.x).clamp(0.0, self.duration);
                    if cap_rect.expand(2.0).contains(pos) {
                        self.drag = DragMode::PlayheadCap { start_x: pos.x };
                    } else if pos.y < body.top() {
                        // Top ruler: pure playhead scrub
                        self.scrubbing_resume = self.is_playing();
                        self.pause();
                        self.playhead = t;
                        self.drag = DragMode::Scrub;
                    } else if let Some(cut_idx) = self.hit_test_cut(pos, body, &x_of) {
                        // Grabbed a cut handle: trim cut boundary
                        self.range = None;
                        self.timeline.begin_drag_checkpoint();
                        self.drag = DragMode::MoveCut(cut_idx);
                    } else {
                        // Inside waveform/track body: click selects clip, drag selects range
                        self.drag = DragMode::SelectRange {
                            anchor_x: pos.x,
                            anchor_t: t,
                            active: false,
                        };
                    }
                }
            }
        }

        // Update active gesture while pointer is held
        if primary_down {
            if let Some(pos) = resp.interact_pointer_pos().or_else(|| ui.input(|i| i.pointer.latest_pos())) {
                let t = t_of(pos.x).clamp(0.0, self.duration);
                match self.drag {
                    DragMode::None => {}
                    DragMode::PlayheadCap { start_x } => {
                        if (pos.x - start_x).abs() > 4.0 {
                            self.scrubbing_resume = self.is_playing();
                            self.pause();
                            self.playhead = t;
                            self.drag = DragMode::Scrub;
                        }
                    }
                    DragMode::Scrub => {
                        self.playhead = t;
                    }
                    DragMode::MoveCut(cut_idx) => {
                        self.timeline.move_cut(cut_idx, t, false);
                        self.playhead = t;
                    }
                    DragMode::SelectRange { anchor_x, anchor_t, active } => {
                        if active || (pos.x - anchor_x).abs() >= 6.0 {
                            self.drag = DragMode::SelectRange {
                                anchor_x,
                                anchor_t,
                                active: true,
                            };
                            self.range = Some((anchor_t, t));
                            self.selected = None;
                            self.playhead = t;
                        }
                    }
                }
            }
        }

        // Finalize gesture on release
        if primary_released && self.drag != DragMode::None {
            let finished = std::mem::replace(&mut self.drag, DragMode::None);
            match finished {
                DragMode::None => {}
                DragMode::PlayheadCap { .. } => {
                    // Clean click without drag on the Filmora scissors cap -> split right at playhead!
                    self.split();
                }
                DragMode::Scrub => {
                    if self.scrubbing_resume {
                        self.scrubbing_resume = false;
                        self.play();
                    }
                }
                DragMode::MoveCut(_) => {
                    self.timeline.finish_drag_checkpoint();
                }
                DragMode::SelectRange { anchor_t, active, .. } => {
                    if active {
                        // Keep the selected range if wide enough, otherwise treat as simple click
                        if self.normalized_range().is_none() {
                            self.range = None;
                            self.playhead = anchor_t;
                            self.selected = Some(self.timeline.section_at(anchor_t));
                        }
                    } else {
                        // Simple click on track body -> clear range, move playhead, select clip
                        self.range = None;
                        self.playhead = anchor_t;
                        self.selected = Some(self.timeline.section_at(anchor_t));
                    }
                }
            }
        }

        // Double-click on a clip toggles Keep / Skip instantly!
        if resp.double_clicked() {
            if let Some(pos) = resp.interact_pointer_pos() {
                if body.contains(pos) && self.hit_test_cut(pos, body, &x_of).is_none() {
                    let t = t_of(pos.x).clamp(0.0, self.duration);
                    let idx = self.timeline.section_at(t);
                    self.range = None;
                    self.selected = Some(idx);
                    self.timeline.toggle_keep(idx);
                }
            }
        }

        // Cursor feedback + Ctrl-wheel zoom / pan
        let hovered_cut = match self.drag {
            DragMode::MoveCut(i) => Some(i),
            _ => resp.hover_pos().and_then(|pos| self.hit_test_cut(pos, body, &x_of)),
        };

        if resp.hovered() || self.drag != DragMode::None {
            let cursor = if matches!(self.drag, DragMode::MoveCut(_)) || hovered_cut.is_some() {
                CursorIcon::ResizeHorizontal
            } else if resp.hover_pos().is_some_and(|pos| cap_rect.expand(2.0).contains(pos)) {
                CursorIcon::PointingHand
            } else if resp.hover_pos().is_some_and(|pos| pos.y < body.top())
                || matches!(self.drag, DragMode::Scrub)
            {
                CursorIcon::Grab
            } else {
                CursorIcon::Text
            };
            ui.ctx().set_cursor_icon(cursor);

            if resp.hovered() {
                let (zoom, scroll, pointer) =
                    ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta, i.pointer.hover_pos()));
                let (v0, v1) = self.view;
                if zoom != 1.0 {
                    let at = pointer.map(|p| t_of(p.x)).unwrap_or(self.playhead);
                    let span = (v1 - v0) / zoom as f64;
                    let span = span.clamp(MIN_SPAN.min(self.duration), self.duration.max(0.1));
                    let frac = (at - v0) / (v1 - v0).max(1e-6);
                    self.set_view(at - frac * span, span);
                } else if v1 - v0 < self.duration - 1e-6 {
                    let delta = if scroll.x.abs() > scroll.y.abs() { scroll.x } else { scroll.y };
                    if delta != 0.0 {
                        let shift = -(delta / rect.width()) as f64 * (v1 - v0);
                        self.set_view(v0 + shift, v1 - v0);
                        ui.ctx().input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
                    }
                }
            }
        }

        hovered_cut
    }

    fn paint_ruler(&self, painter: &Painter, rect: Rect, p: &ThemePalette, x_of: impl Fn(f64) -> f32) {
        let (v0, v1) = self.view;
        let px_per_sec = rect.width() as f64 / (v1 - v0).max(1e-6);
        let step = [0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 900.0, 1800.0, 3600.0]
            .into_iter()
            .find(|s| s * px_per_sec >= 72.0)
            .unwrap_or(7200.0);
        let mut t = (v0 / step).floor() * step;
        while t <= v1 {
            let x = x_of(t);
            painter.line_segment(
                [pos2(x, rect.top() + RULER_H - 6.0), pos2(x, rect.top() + RULER_H)],
                Stroke::new(1.0_f32, p.text3),
            );
            let half = x_of(t + step / 2.0);
            painter.line_segment(
                [pos2(half, rect.top() + RULER_H - 3.0), pos2(half, rect.top() + RULER_H)],
                Stroke::new(1.0_f32, p.border_strong),
            );
            painter.text(
                pos2(x + 4.0, rect.top() + RULER_H - 8.0),
                Align2::LEFT_BOTTOM,
                clock(t),
                semibold(9.5),
                p.text3,
            );
            t += step;
        }
    }

    fn paint_thumbs(&self, painter: &Painter, strip: Rect, p: &ThemePalette, t_of: impl Fn(f32) -> f64) {
        let tile_w = strip.height() * THUMB_W as f32 / THUMB_H as f32;
        let mut x = strip.left();
        while x < strip.right() - 0.5 {
            // The last tile is cut at the strip's edge, and its picture with it.
            let full = Rect::from_min_size(pos2(x, strip.top()), vec2(tile_w, strip.height()));
            let tile = full.intersect(strip);
            let last = tile.right() >= strip.right() - 0.5;
            let corners = body_corners(tile, strip, BODY_RADIUS, true, false);
            let at = t_of(tile.center().x);
            let index = ((at / self.duration.max(1e-6)) * THUMBS as f64).floor().clamp(0.0, (THUMBS - 1) as f64) as usize;
            // The nearest thumbnail that has arrived so far.
            let tex = (0..THUMBS)
                .flat_map(|d| [index.checked_sub(d), index.checked_add(d)])
                .flatten()
                .find_map(|i| self.thumbs.get(i).and_then(|t| t.as_ref()));
            match tex {
                Some(tex) => {
                    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(tile.width() / tile_w, 1.0));
                    painter.add(RectShape::filled(tile, corners, Color32::WHITE).with_texture(tex.id(), uv));
                }
                None => {
                    painter.add(RectShape::filled(tile.shrink(1.0), corners, p.surface2));
                }
            }
            if !last {
                painter.line_segment([tile.right_top(), tile.right_bottom()], Stroke::new(1.0_f32, p.bg));
            }
            x += tile_w;
        }
    }

    fn paint_wave(&self, painter: &Painter, wave: Rect, p: &ThemePalette, t_of: impl Fn(f32) -> f64) {
        let mid = wave.center().y;
        let half = wave.height() / 2.0 - 6.0;
        // Subtle technical telemetry baseline + quarter rules
        let grid_col = Color32::from_rgba_unmultiplied(
            p.border_strong.r(),
            p.border_strong.g(),
            p.border_strong.b(),
            if p.is_dark { 45 } else { 55 },
        );
        painter.line_segment([pos2(wave.left(), mid), pos2(wave.right(), mid)], Stroke::new(1.0, grid_col));

        let sections = self.timeline.sections();
        let step = 3.0_f32;
        let mut x = wave.left().floor();
        while x < wave.right() {
            let (t0, t1) = (t_of(x), t_of(x + step));
            let i0 = ((t0 * PEAKS_PER_SEC as f64).floor().max(0.0)) as usize;
            let i1 = ((t1 * PEAKS_PER_SEC as f64).ceil() as usize).max(i0 + 1).min(self.peaks.len());
            let peak = self.peaks.get(i0..i1).map(|s| s.iter().copied().fold(0.0_f32, f32::max)).unwrap_or(0.0);
            let amp = (((peak / self.loudest).sqrt() * half) / 2.0).round() * 2.0;
            let amp = amp.max(2.0);
            let keep = sections
                .get(self.timeline.section_at((t0 + t1) / 2.0))
                .map(|s| s.keep)
                .unwrap_or(true);
            let color = if keep { p.accent } else { p.text3.gamma_multiply(0.45) };
            painter.rect_filled(
                Rect::from_min_max(pos2(x, mid - amp), pos2(x + 2.0, mid + amp)),
                CornerRadius::ZERO,
                color,
            );
            x += step;
        }
    }

    fn paint_sections(
        &self,
        painter: &Painter,
        body: Rect,
        p: &ThemePalette,
        s: &Strings,
        x_of: impl Fn(f64) -> f32,
        hovered_cut: Option<usize>,
    ) {
        let sections = self.timeline.sections();
        for (i, sec) in sections.iter().enumerate() {
            let (x0, x1) = (x_of(sec.start).max(body.left()), x_of(sec.end).min(body.right()));
            if x1 <= x0 {
                continue;
            }
            let r = Rect::from_min_max(pos2(x0, body.top()), pos2(x1, body.bottom()));
            if !sec.keep {
                // Skipped: dimmed and hatched, so it reads as "left out" at a glance.
                let dim = Color32::from_black_alpha(if p.is_dark { 155 } else { 95 });
                painter.rect_filled(r, body_corners(r, body, BODY_RADIUS, true, true), dim);
                let (at_left, at_right) = (r.left() <= body.left() + 0.5, r.right() >= body.right() - 0.5);
                let inset = |on: bool| if on { 3.0 } else { 0.0 };
                let clip = Rect::from_min_max(
                    pos2(r.left() + inset(at_left), r.top() + 3.0),
                    pos2(r.right() - inset(at_right), r.bottom() - 3.0),
                );
                let hatch = painter.with_clip_rect(clip);
                let stroke = Stroke::new(1.0_f32, p.text3.gamma_multiply(0.35));
                let mut hx = r.left() - r.height();
                while hx < r.right() {
                    hatch.line_segment([pos2(hx, r.bottom()), pos2(hx + r.height(), r.top())], stroke);
                    hx += 9.0;
                }
            }

            // Crisp top-left clip state stamp badge when the section is wide enough
            if sections.len() > 1 || !sec.keep {
                let label = if sec.keep { s.clip_keep_badge } else { s.clip_skip_badge }.to_uppercase();
                let min_w = if sec.keep { 76.0 } else { 66.0 };
                if r.width() >= min_w {
                    let pill_w = (label.len() as f32 * 6.2 + 14.0).min(r.width() - 12.0);
                    let pill = Rect::from_min_size(pos2(r.left() + 6.0, r.top() + 6.0), vec2(pill_w, 18.0));
                    let (bg, fg, border_c) = if sec.keep {
                        (p.bg.gamma_multiply(0.92), p.ok, p.ok.gamma_multiply(0.65))
                    } else {
                        (p.bg.gamma_multiply(0.92), p.text3, p.border_strong)
                    };
                    painter.rect(
                        pill,
                        CornerRadius::same(2),
                        bg,
                        Stroke::new(1.0_f32, border_c),
                        egui::StrokeKind::Inside,
                    );
                    painter.text(
                        pill.center(),
                        Align2::CENTER_CENTER,
                        label,
                        semibold(9.5),
                        fg,
                    );
                }
            }

            if i > 0 {
                let x = x_of(sec.start);
                if x >= body.left() && x <= body.right() {
                    let hot = hovered_cut == Some(i);
                    let col = if hot { p.accent } else { p.text };
                    let w = if hot { 3.0 } else { 2.0 };
                    painter.line_segment([pos2(x, body.top()), pos2(x, body.bottom())], Stroke::new(w, col));
                    // Sharp industrial trim grip handle at mid-height
                    let grip = Rect::from_center_size(pos2(x, body.center().y), vec2(if hot { 8.0 } else { 6.0 }, 24.0));
                    painter.rect_filled(grip, CornerRadius::same(1), col);
                }
            }
            if self.selected == Some(i) {
                let outline = r.shrink(1.0);
                painter.rect_stroke(outline, CornerRadius::same(2), Stroke::new(2.0_f32, p.accent), egui::StrokeKind::Inside);
            }
        }
    }

    fn paint_range(&self, painter: &Painter, body: Rect, p: &ThemePalette, x_of: impl Fn(f64) -> f32) {
        let Some((a, b)) = self.normalized_range() else {
            return;
        };
        let x0 = x_of(a).max(body.left());
        let x1 = x_of(b).min(body.right());
        if x1 <= x0 {
            return;
        }
        let sel = Rect::from_min_max(pos2(x0, body.top()), pos2(x1, body.bottom()));
        let tint = Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 52);
        painter.rect_filled(sel, body_corners(sel, body, BODY_RADIUS, true, true), tint);
        painter.line_segment([pos2(x0, body.top()), pos2(x0, body.bottom())], Stroke::new(2.0, p.accent));
        painter.line_segment([pos2(x1, body.top()), pos2(x1, body.bottom())], Stroke::new(2.0, p.accent));

        // Floating architectural duration badge at bottom-center of the dragged range
        let label = format!("{} → {}  ({})", clock(a), clock(b), clock(b - a));
        let galley = painter.layout_no_wrap(label, semibold(10.5), p.on_accent);
        let pill_w = galley.size().x + 14.0;
        let cx = sel.center().x.clamp(body.left() + pill_w * 0.5 + 4.0, body.right() - pill_w * 0.5 - 4.0);
        let pill = Rect::from_center_size(pos2(cx, body.bottom() - 15.0), vec2(pill_w, 20.0));
        painter.rect_filled(pill, CornerRadius::same(2), p.accent);
        painter.galley(
            pos2(pill.center().x - galley.size().x * 0.5, pill.center().y - galley.size().y * 0.5),
            galley,
            p.on_accent,
        );
    }

    fn draw_footer(&mut self, ui: &mut Ui, p: &ThemePalette, s: &Strings) -> Option<EditorAction> {
        let mut action = None;
        let kept = self.timeline.kept_seconds();
        let hint = self.notice.clone().unwrap_or_else(|| s.editor_hint.to_string());
        let hint_color = if self.notice.is_some() { p.danger } else { p.text3 };
        row_with_note(
            ui,
            MIN_HINT_W,
            |ui| {
                ui.set_min_height(CONTROL_H + 2.0);
                if action_button_styled(ui, Icon::Check, s.transcribe_selection, true, true, None, p).clicked() {
                    if kept <= 0.0 {
                        self.notice = Some(s.nothing_selected.to_string());
                    } else if self.timeline.keeps_everything() {
                        action = Some(EditorAction::Transcribe(None));
                    } else {
                        action = Some(EditorAction::Transcribe(Some(self.timeline.kept_ranges())));
                    }
                }
                if ghost_button(ui, None, s.cancel, p, false).clicked() {
                    action = Some(EditorAction::Cancel);
                }
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!("{} {} {} {}", clock(kept), s.of, clock(self.duration), s.will_transcribe))
                        .size(12.5)
                        .color(p.text2),
                );
            },
            |ui| {
                ui.add(egui::Label::new(RichText::new(hint).size(12.0).color(hint_color)).wrap());
            },
        );
        action
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.requests.wake.notify_all();
        #[cfg(windows)]
        {
            self.player = None;
        }
        // The workers can be in the middle of an FFmpeg call; let them finish off the UI thread,
        // then remove the decoded audio.
        let workers = std::mem::take(&mut self.workers);
        let samples = self.samples.clone();
        thread::spawn(move || {
            for w in workers {
                let _ = w.join();
            }
            let _ = fs::remove_file(samples);
        });
    }
}

fn load(
    ctx: &egui::Context,
    ffmpeg: &str,
    path: &std::path::Path,
    samples: &std::path::Path,
    shared: &Mutex<Shared>,
    stop: &AtomicBool,
) {
    let fail = |msg: String| {
        shared.lock().unwrap().error = Some(msg);
        ctx.request_repaint();
    };
    let info = match probe(ffmpeg, path) {
        Ok(info) => info,
        Err(e) => return fail(e.to_string()),
    };
    if !info.has_audio {
        return fail("This file has no sound to transcribe.".into());
    }
    let total = info.duration.max(0.1);
    let decoded = decode_audio(
        ffmpeg,
        path,
        samples,
        |secs| {
            shared.lock().unwrap().progress = ((secs / total) as f32).min(1.0);
            ctx.request_repaint();
        },
        || stop.load(Ordering::Relaxed),
    );
    match decoded {
        Ok(()) => {}
        Err(ImportError::Cancelled) => return,
        Err(e) => return fail(e.to_string()),
    }
    let peaks = match peaks(samples, SAMPLE_RATE, PEAKS_PER_SEC) {
        Ok(p) => p,
        Err(e) => return fail(format!("Reading the sound failed: {e}")),
    };
    let duration = fs::metadata(samples)
        .map(|m| m.len() as f64 / 4.0 / SAMPLE_RATE as f64)
        .unwrap_or(info.duration);
    shared.lock().unwrap().media = Some(Media {
        duration,
        has_video: info.has_video,
        peaks,
    });
    ctx.request_repaint();

    if info.has_video {
        // Spread the thumbnails over the whole file, coarse first so the strip fills quickly.
        let mut order: Vec<usize> = (0..THUMBS).step_by(4).collect();
        order.extend((0..THUMBS).filter(|i| i % 4 != 0));
        for i in order {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            let at = (i as f64 + 0.5) * duration / THUMBS as f64;
            if let Some(px) = grab_frame(ffmpeg, path, at, THUMB_W, THUMB_H) {
                shared.lock().unwrap().thumbs.push((i, px));
                ctx.request_repaint();
            }
        }
    }
}

/// Grabs the frame for the latest requested time, skipping requests that went stale.
fn serve_frames(
    ctx: &egui::Context,
    ffmpeg: &str,
    path: &std::path::Path,
    shared: &Mutex<Shared>,
    stop: &AtomicBool,
    requests: &FrameRequests,
) {
    loop {
        let at = {
            let mut latest = requests.latest.lock().unwrap();
            loop {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                if let Some(at) = latest.take() {
                    break at;
                }
                latest = requests.wake.wait_timeout(latest, Duration::from_millis(250)).unwrap().0;
            }
        };
        if let Some(px) = grab_frame(ffmpeg, path, at, FRAME_W, FRAME_H) {
            shared.lock().unwrap().frame = Some(px);
            ctx.request_repaint();
        }
    }
}

/// A toolbar button that can stay pressed (play, brushes) and be disabled (undo, redo).
fn tool_button(ui: &mut Ui, icon: Icon, label: &str, active: bool, enabled: bool, p: &ThemePalette) -> Response {
    let font = FontId::proportional(13.0);
    let galley = ui.painter().layout_no_wrap(label.to_string(), font.clone(), p.text);
    let size = vec2(15.0 + 7.0 + galley.size().x + 22.0, CONTROL_H);
    let (rect, resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    let hovered = enabled && resp.hovered();
    let (bg, border, fg) = if active {
        (p.accent_soft, p.accent.gamma_multiply(0.6), p.accent_text)
    } else if hovered {
        (p.surface3, p.border_strong, p.text)
    } else {
        (p.surface2, p.border, if enabled { p.text2 } else { p.text3 })
    };
    let painter = ui.painter();
    painter.rect(rect, CornerRadius::same(2), bg, Stroke::new(1.0_f32, border), egui::StrokeKind::Inside);
    let icon_rect = Rect::from_center_size(pos2(rect.left() + 11.0 + 7.5, rect.center().y), vec2(15.0, 15.0));
    paint_icon(painter, icon_rect, icon, fg);
    painter.text(pos2(rect.left() + 33.0, rect.center().y), Align2::LEFT_CENTER, label, font, fg);
    if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

fn compact_tool_button(ui: &mut Ui, label: &str, enabled: bool, p: &ThemePalette) -> Response {
    let font = FontId::proportional(13.0);
    let galley = ui.painter().layout_no_wrap(label.to_string(), font.clone(), p.text);
    let size = vec2((galley.size().x + 18.0).max(CONTROL_H), CONTROL_H);
    let (rect, resp) = ui.allocate_exact_size(size, if enabled { Sense::click() } else { Sense::hover() });
    let hovered = enabled && resp.hovered();
    let (bg, border, fg) = if hovered {
        (p.surface3, p.border_strong, p.text)
    } else {
        (p.surface2, p.border, if enabled { p.text2 } else { p.text3 })
    };
    let painter = ui.painter();
    painter.rect(rect, CornerRadius::same(2), bg, Stroke::new(1.0_f32, border), egui::StrokeKind::Inside);
    painter.text(rect.center(), Align2::CENTER_CENTER, label, font, fg);
    if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

fn semibold(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name("semibold".into()))
}

fn clock(seconds: f64) -> String {
    let total = seconds.max(0.0).round() as u64;
    let (h, m, s) = (total / 3600, (total / 60) % 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}
