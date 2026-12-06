//! Clicks must not be lost when the cursor comes back to the window at the pixel it left from.

use cronista::ui::pointer_reentry::{far_outside_lparam, on_raw_input, FAR_OUTSIDE};
use egui::{pos2, Event, Modifiers, PointerButton, RawInput};

fn input(events: Vec<Event>) -> RawInput {
    RawInput {
        events,
        ..Default::default()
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
    // At 125 % display scaling, -32000 physical pixels are -25600 points.
    let mut raw = input(vec![Event::PointerMoved(pos2(-25600.0, -25600.0))]);
    on_raw_input(&mut raw);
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
    on_raw_input(&mut raw);
    assert_eq!(raw.events, events);
}

#[test]
fn the_pointer_leaving_the_window_is_reported() {
    assert!(on_raw_input(&mut input(vec![Event::PointerGone])));
}

#[test]
fn moves_and_clicks_are_not_a_leave() {
    let click = Event::PointerButton {
        pos: pos2(10.0, 10.0),
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    };
    let mut raw = input(vec![Event::PointerMoved(pos2(10.0, 10.0)), click]);
    assert!(!on_raw_input(&mut raw));
}
