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
use crate::ui::widgets::{action_button_styled, control_row, ghost_button, row_with_note, CONTROL_H};
use egui::{
    pos2, vec2, Align, Align2, Color32, ColorImage, CornerRadius, CursorIcon, FontId, Frame, Image,
    Key, Layout, Margin, Painter, Rect, Response, RichText, Sense, Shape, Stroke, TextureHandle,
    TextureOptions, Ui,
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
const RULER_H: f32 = 22.0;
const STRIP_H: f32 = 54.0;
const WAVE_H: f32 = 86.0;
/// Narrowest the footer hint may get beside the buttons (about two lines) before it moves below
/// them.
const MIN_HINT_W: f32 = 300.0;
/// Corner radius of the timeline body (thumbnails and waveform).
const BODY_RADIUS: u8 = 10;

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
enum Brush {
    Keep,
    Skip,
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
    brush: Option<Brush>,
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
            brush: None,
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

    fn split(&mut self) {
        if self.timeline.split_at(self.playhead) {
            self.selected = Some(self.timeline.section_at(self.playhead));
        }
    }

    fn paint(&mut self, keep: bool) {
        let index = self.selected.unwrap_or_else(|| self.timeline.section_at(self.playhead));
        self.timeline.set_keep(index, keep);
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
        let (space, s, del, undo, redo, left, right, home, end, esc, shift) = ui.input(|i| {
            let cmd = i.modifiers.command;
            (
                i.key_pressed(Key::Space),
                i.key_pressed(Key::S) && !cmd,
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
        if s {
            self.split();
        }
        if del {
            self.paint(false);
        }
        if undo && self.timeline.undo() {
            self.clamp_selection();
        }
        if redo && self.timeline.redo() {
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
            self.brush = None;
        }
    }

    /// Draws the editor; returns what the user decided, if anything.
    pub fn ui(&mut self, ui: &mut Ui, p: &ThemePalette, s: &Strings) -> Option<EditorAction> {
        self.poll(ui.ctx());
        let mut action = None;
        Frame::new()
            .fill(p.surface)
            .stroke(Stroke::new(1.0_f32, p.border))
            .corner_radius(CornerRadius::same(18))
            .inner_margin(Margin::symmetric(24, 22))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new(s.editor_title).font(semibold(17.0)).color(p.text));
                        ui.add(
                            egui::Label::new(RichText::new(&self.target.title).size(12.5).color(p.text2))
                                .truncate(),
                        );
                    });
                });
                ui.add_space(16.0);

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
                    ui.add(egui::ProgressBar::new(self.progress).desired_height(4.0));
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
                self.draw_timeline(ui, p);
                // After the timeline, so a key pressed with a click acts on the new playhead.
                self.handle_keys(ui);
                ui.add_space(12.0);
                action = self.draw_footer(ui, p, s);
            });
        action
    }

    fn draw_frame(&mut self, ui: &mut Ui, p: &ThemePalette) {
        let w = ui.available_width();
        // Leave room for the tools, timeline and footer in short windows.
        let room = (ui.ctx().content_rect().height() - 510.0).clamp(150.0, 300.0);
        let h = (w * 9.0 / 16.0).min(room);
        let (row, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
        let rect = Rect::from_center_size(row.center(), vec2(h * 16.0 / 9.0, h));
        ui.painter().rect_filled(rect, CornerRadius::same(12), Color32::BLACK);
        match &self.frame {
            Some(tex) => {
                ui.put(rect, Image::new((tex.id(), rect.size())).corner_radius(12));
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
    }

    fn draw_tools(&mut self, ui: &mut Ui, p: &ThemePalette, s: &Strings) {
        control_row(ui, |ui| {
            let playing = self.is_playing();
            let clock = format!("{} / {}", clock(self.playhead), clock(self.duration));
            if tool_button(ui, if playing { Icon::Pause } else { Icon::Play }, &clock, playing, true, p)
                .on_hover_text("Space")
                .clicked()
            {
                self.toggle_play();
            }
            ui.add_space(10.0);
            if tool_button(ui, Icon::Scissors, s.split, false, true, p).on_hover_text("S").clicked() {
                self.split();
            }
            for (brush, icon, label) in [(Brush::Keep, Icon::Check, s.keep), (Brush::Skip, Icon::Skip, s.skip_part)] {
                let on = self.brush == Some(brush);
                if tool_button(ui, icon, label, on, true, p).clicked() {
                    self.brush = if on { None } else { Some(brush) };
                    // The selected part takes the paint right away, like a click with the brush.
                    if !on {
                        if let Some(i) = self.selected {
                            self.timeline.set_keep(i, brush == Brush::Keep);
                        }
                    }
                }
            }
            ui.add_space(10.0);
            let (can_undo, can_redo) = (self.timeline.can_undo(), self.timeline.can_redo());
            if tool_button(ui, Icon::Undo, s.undo, false, can_undo, p).on_hover_text("Ctrl+Z").clicked()
                && self.timeline.undo()
            {
                self.clamp_selection();
            }
            if tool_button(ui, Icon::Redo, s.redo, false, can_redo, p).on_hover_text("Ctrl+Y").clicked()
                && self.timeline.redo()
            {
                self.clamp_selection();
            }
        });
    }

    fn draw_timeline(&mut self, ui: &mut Ui, p: &ThemePalette) {
        let strip_h = if self.has_video { STRIP_H } else { 0.0 };
        let size = vec2(ui.available_width(), RULER_H + strip_h + WAVE_H);
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let body = Rect::from_min_max(pos2(rect.left(), rect.top() + RULER_H), rect.max);
        let wave = Rect::from_min_max(pos2(rect.left(), body.top() + strip_h), rect.max);
        let (v0, v1) = self.view;
        let span = (v1 - v0).max(1e-6);
        let x_of = |t: f64| rect.left() + ((t - v0) / span) as f32 * rect.width();
        let t_of = |x: f32| v0 + ((x - rect.left()) / rect.width()) as f64 * span;

        self.timeline_input(ui, &resp, rect, t_of);

        let painter = ui.painter_at(rect);
        painter.rect_filled(body, CornerRadius::same(BODY_RADIUS), p.bg);
        self.paint_ruler(&painter, rect, p, x_of);
        if self.has_video {
            self.paint_thumbs(&painter, Rect::from_min_size(body.min, vec2(rect.width(), strip_h)), p, t_of);
        }
        self.paint_wave(&painter, wave, p, t_of);
        self.paint_sections(&painter, body, p, x_of);

        // Hover guide and playhead.
        if let Some(pos) = resp.hover_pos() {
            painter.line_segment(
                [pos2(pos.x, body.top()), pos2(pos.x, body.bottom())],
                Stroke::new(1.0_f32, p.text3.gamma_multiply(0.6)),
            );
        }
        let x = x_of(self.playhead);
        painter.line_segment([pos2(x, rect.top() + 6.0), pos2(x, body.bottom())], Stroke::new(2.0_f32, p.rec));
        painter.add(Shape::convex_polygon(
            vec![pos2(x - 6.0, rect.top() + 4.0), pos2(x + 6.0, rect.top() + 4.0), pos2(x, rect.top() + 12.0)],
            p.rec,
            Stroke::NONE,
        ));
        painter.rect_stroke(body, CornerRadius::same(BODY_RADIUS), Stroke::new(1.0_f32, p.border), egui::StrokeKind::Inside);
    }

    fn timeline_input(&mut self, ui: &Ui, resp: &Response, rect: Rect, t_of: impl Fn(f32) -> f64) {
        if let Some(pos) = resp.interact_pointer_pos() {
            let t = t_of(pos.x).clamp(0.0, self.duration);
            if resp.drag_started() || resp.clicked() {
                self.scrubbing_resume = self.is_playing();
                self.pause();
            }
            if resp.is_pointer_button_down_on() || resp.clicked() {
                self.playhead = t;
                let index = self.timeline.section_at(t);
                match self.brush {
                    Some(brush) => {
                        self.timeline.set_keep(index, brush == Brush::Keep);
                    }
                    None => self.selected = Some(index),
                }
            }
            if (resp.drag_stopped() || resp.clicked()) && self.scrubbing_resume {
                self.scrubbing_resume = false;
                self.play();
            }
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(if self.brush.is_some() { CursorIcon::Cell } else { CursorIcon::Text });
            let (zoom, scroll, pointer) = ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta, i.pointer.hover_pos()));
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
                    // The timeline used the wheel; the page must not scroll too.
                    ui.ctx().input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
                }
            }
        }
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
                FontId::monospace(10.0),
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
        let sections = self.timeline.sections();
        let mut x = wave.left().floor();
        while x < wave.right() {
            let (t0, t1) = (t_of(x), t_of(x + 1.0));
            let i0 = ((t0 * PEAKS_PER_SEC as f64).floor().max(0.0)) as usize;
            let i1 = ((t1 * PEAKS_PER_SEC as f64).ceil() as usize).max(i0 + 1).min(self.peaks.len());
            let peak = self.peaks.get(i0..i1).map(|s| s.iter().copied().fold(0.0_f32, f32::max)).unwrap_or(0.0);
            let amp = ((peak / self.loudest).sqrt() * half).max(0.6);
            let keep = sections
                .get(self.timeline.section_at((t0 + t1) / 2.0))
                .map(|s| s.keep)
                .unwrap_or(true);
            let color = if keep { p.accent } else { p.text3.gamma_multiply(0.55) };
            painter.line_segment([pos2(x + 0.5, mid - amp), pos2(x + 0.5, mid + amp)], Stroke::new(1.0_f32, color));
            x += 1.0;
        }
    }

    fn paint_sections(&self, painter: &Painter, body: Rect, p: &ThemePalette, x_of: impl Fn(f64) -> f32) {
        let sections = self.timeline.sections();
        for (i, sec) in sections.iter().enumerate() {
            let (x0, x1) = (x_of(sec.start).max(body.left()), x_of(sec.end).min(body.right()));
            if x1 <= x0 {
                continue;
            }
            let r = Rect::from_min_max(pos2(x0, body.top()), pos2(x1, body.bottom()));
            if !sec.keep {
                // Skipped: dimmed and hatched, so it reads as "left out" at a glance.
                let dim = Color32::from_black_alpha(if p.is_dark { 150 } else { 90 });
                painter.rect_filled(r, body_corners(r, body, BODY_RADIUS, true, true), dim);
                // Kept 3 px inside the body's rounded corners.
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
            if i > 0 {
                let x = x_of(sec.start);
                if x >= body.left() && x <= body.right() {
                    painter.line_segment([pos2(x, body.top()), pos2(x, body.bottom())], Stroke::new(2.0_f32, p.text));
                    painter.circle_filled(pos2(x, body.top() + 1.0), 3.5, p.text);
                }
            }
            if self.selected == Some(i) {
                let outline = r.shrink(1.0);
                let mut corners = body_corners(outline, body.shrink(1.0), BODY_RADIUS - 1, true, true);
                for c in [&mut corners.nw, &mut corners.ne, &mut corners.sw, &mut corners.se] {
                    *c = (*c).max(6);
                }
                painter.rect_stroke(outline, corners, Stroke::new(2.0_f32, p.accent), egui::StrokeKind::Inside);
            }
        }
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
    painter.rect(rect, CornerRadius::same(8), bg, Stroke::new(1.0_f32, border), egui::StrokeKind::Inside);
    let icon_rect = Rect::from_center_size(pos2(rect.left() + 11.0 + 7.5, rect.center().y), vec2(15.0, 15.0));
    paint_icon(painter, icon_rect, icon, fg);
    painter.text(pos2(rect.left() + 33.0, rect.center().y), Align2::LEFT_CENTER, label, font, fg);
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
