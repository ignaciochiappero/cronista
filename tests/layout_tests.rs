//! Rows of controls must never spill past the right edge of a narrow window: they wrap instead.

use cronista::ui::icons::Icon;
use cronista::ui::theme::palette_for;
use cronista::ui::widgets::{control_row, icon_button, keep_together, pill_rows, CONTROL_H};
use egui::{pos2, vec2, Context, RawInput, Rect, Sense, Ui};

/// Runs a few frames of a `width` px wide window (enough for measurements from one frame to
/// be used by the next) and calls `add` inside its central panel.
fn run_in_window(width: f32, mut add: impl FnMut(&mut Ui)) {
    let ctx = Context::default();
    for _ in 0..3 {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 400.0))),
            ..Default::default()
        };
        // No renderer here, so the texture uploads are dropped on purpose.
        ctx.run_ui(input, |ui| {
            egui::CentralPanel::default().show(ui, |ui| add(ui));
        })
        .drop_without_applying_deltas();
    }
}

/// Lays out a 180 px control followed by a group of two `part_w` px controls kept together,
/// and returns (right edge of the panel, first control, group).
fn row_with_group(window_w: f32, part_w: f32) -> (f32, Rect, Rect) {
    let mut edge = 0.0;
    let mut first = Rect::NOTHING;
    let mut group = Rect::NOTHING;
    run_in_window(window_w, |ui| {
        edge = ui.max_rect().right();
        control_row(ui, |ui| {
            first = ui.allocate_exact_size(vec2(180.0, 20.0), Sense::hover()).0;
            group = keep_together(ui, "group", |ui| {
                ui.allocate_exact_size(vec2(part_w, 20.0), Sense::hover());
                ui.allocate_exact_size(vec2(part_w, 20.0), Sense::hover());
            })
            .response
            .rect;
        });
    });
    (edge, first, group)
}

#[test]
fn a_group_that_does_not_fit_starts_a_new_row() {
    let (edge, first, group) = row_with_group(300.0, 60.0);
    assert!(group.right() <= edge, "group ends at {} past the edge {edge}", group.right());
    assert!(group.top() >= first.bottom(), "group {group:?} is not below {first:?}");
}

#[test]
fn a_group_that_fits_stays_on_the_same_row() {
    let (edge, first, group) = row_with_group(600.0, 60.0);
    assert!(group.right() <= edge);
    assert!(group.top() < first.bottom(), "group {group:?} is not beside {first:?}");
}

#[test]
fn an_icon_button_is_a_square_as_tall_as_the_other_controls() {
    let palette = palette_for("dark", true);
    let mut rect = Rect::NOTHING;
    run_in_window(300.0, |ui| {
        rect = icon_button(ui, Icon::Help, "Guide", &palette, false).rect;
    });
    assert_eq!(rect.size(), vec2(CONTROL_H, CONTROL_H));
}

#[test]
fn pills_wrap_into_rows_that_fit() {
    assert_eq!(pill_rows(&[40.0, 40.0, 40.0, 40.0], 7.0, 100.0), vec![0..2, 2..4]);
}

#[test]
fn all_pills_share_one_row_when_there_is_room() {
    assert_eq!(pill_rows(&[40.0, 40.0, 40.0], 7.0, 500.0), vec![0..3]);
}

#[test]
fn a_pill_wider_than_the_row_gets_a_row_of_its_own() {
    assert_eq!(pill_rows(&[40.0, 200.0, 40.0], 7.0, 100.0), vec![0..1, 1..2, 2..3]);
}
