use cronista::controller::{after_recording, AfterRecording};

#[test]
fn choose_parts_opens_the_editor_on_the_saved_recording() {
    assert_eq!(after_recording(true, true, true), AfterRecording::ChooseParts);
}

#[test]
fn choose_parts_without_a_media_file_offers_a_retry() {
    assert_eq!(after_recording(true, true, false), AfterRecording::Retry);
}

#[test]
fn a_cancelled_final_pass_offers_a_retry() {
    assert_eq!(after_recording(false, true, true), AfterRecording::Retry);
}

#[test]
fn a_finished_final_pass_needs_nothing_more() {
    assert_eq!(after_recording(false, false, true), AfterRecording::Done);
}
