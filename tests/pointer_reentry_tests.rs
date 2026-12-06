//! Clicks must not be lost when the cursor comes back to the window at the pixel it left from.

use cronista::ui::app::resize_edge;
use cronista::ui::pointer_reentry::{far_outside_lparam, PointerReentry, FAR_OUTSIDE};
use egui::{pos2, Event, Modifiers, PointerButton, RawInput, Rect, ResizeDirection};

/// Where the far move lands at 125 % display scaling: -32000 physical pixels are -25600 points.
const FAR: f32 = -25600.0;

fn input(events: Vec<Event>) -> RawInput {
    RawInput {
        events,
        ..Default::default()
    }
}

fn press(x: f32, y: f32, pressed: bool) -> Event {
    Event::PointerButton {
        pos: pos2(x, y),
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn the_far_move_holds_two_signed_16_bit_coordinates() {
    // Decoded like GET_X_LPARAM and GET_Y_LPARAM, as winit does.
    let lparam = far_outside_lparam() as u32;
    assert_eq!((lparam & 0xffff) as u16 as i16, FAR_OUTSIDE);
    assert_eq!((lparam >> 16) as u16 as i16, FAR_OUTSIDE);
}

#[test]
fn egui_sees_the_far_move_as_the_pointer_leaving() {
    let mut raw = input(vec![Event::PointerMoved(pos2(FAR, FAR))]);
    PointerReentry::default().on_raw_input(&mut raw);
    assert_eq!(raw.events, vec![Event::PointerGone]);
}

#[test]
fn a_real_move_outside_the_window_is_kept() {
    // During a drag that left the window, winit still reports where the cursor is.
    let events = vec![
        Event::PointerMoved(pos2(-40.0, 120.0)),
        Event::PointerMoved(pos2(900.0, -15.0)),
    ];
    let mut raw = input(events.clone());
    PointerReentry::default().on_raw_input(&mut raw);
    assert_eq!(raw.events, events);
}

#[test]
fn the_pointer_leaving_the_window_is_reported() {
    assert!(PointerReentry::default().on_raw_input(&mut input(vec![Event::PointerGone])));
}

#[test]
fn moves_and_clicks_are_not_a_leave() {
    let mut raw = input(vec![Event::PointerMoved(pos2(10.0, 10.0)), press(10.0, 10.0, true)]);
    assert!(!PointerReentry::default().on_raw_input(&mut raw));
}

#[test]
fn a_click_after_the_far_move_lands_where_the_cursor_really_is() {
    // The far move was handled after the real move, so winit gives the click the far position.
    let mut reentry = PointerReentry::default();
    let mut raw = input(vec![
        Event::PointerMoved(pos2(640.0, 300.0)),
        Event::PointerMoved(pos2(FAR, FAR)),
        press(FAR, FAR, true),
    ]);
    reentry.on_raw_input(&mut raw);
    assert_eq!(
        raw.events,
        vec![
            Event::PointerMoved(pos2(640.0, 300.0)),
            Event::PointerGone,
            press(640.0, 300.0, true),
        ]
    );

    // The release comes in a later frame, still at the far position.
    let mut raw = input(vec![press(FAR, FAR, false)]);
    reentry.on_raw_input(&mut raw);
    assert_eq!(raw.events, vec![press(640.0, 300.0, false)]);
}

#[test]
fn a_click_at_the_far_position_is_dropped_when_the_cursor_position_is_unknown() {
    // After a real leave, an old position may be somewhere else: clicking there could hit the
    // wrong button, so the click is dropped instead.
    let mut reentry = PointerReentry::default();
    reentry.on_raw_input(&mut input(vec![
        Event::PointerMoved(pos2(640.0, 300.0)),
        Event::PointerGone,
    ]));
    let mut raw = input(vec![Event::PointerMoved(pos2(FAR, FAR)), press(FAR, FAR, true)]);
    reentry.on_raw_input(&mut raw);
    assert_eq!(raw.events, vec![Event::PointerGone]);
}

#[test]
fn a_pointer_outside_the_window_never_starts_a_resize() {
    let screen = Rect::from_min_max(pos2(0.0, 0.0), pos2(1280.0, 768.0));
    assert_eq!(resize_edge(screen, pos2(FAR, FAR)), None);
    assert_eq!(resize_edge(screen, pos2(-40.0, 2.0)), None);
    assert_eq!(resize_edge(screen, pos2(2.0, 2.0)), Some(ResizeDirection::NorthWest));
    assert_eq!(resize_edge(screen, pos2(1278.0, 400.0)), Some(ResizeDirection::East));
    assert_eq!(resize_edge(screen, pos2(640.0, 400.0)), None);
}
