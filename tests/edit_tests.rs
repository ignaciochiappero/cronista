//! Choosing what to transcribe: the timeline sections, silencing the skipped parts of the
//! decoded audio, and transcribing several tracks (one per speaker) in one pass.

use cronista::engine::final_pass::{SpeechModel, TimestampedResult};
use cronista::importer::{silence_outside, transcribe_tracks_sequential, Track, SAMPLE_RATE};
use cronista::timeline::Timeline;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};
use tempfile::TempDir;

fn approx(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

// ── Timeline ────────────────────────────────────────────────────────────────────────────────

#[test]
fn a_new_timeline_keeps_everything_in_one_section() {
    let t = Timeline::new(60.0);
    assert_eq!(t.sections().len(), 1);
    assert!(t.keeps_everything());
    assert_eq!(t.kept_ranges(), vec![(0.0, 60.0)]);
}

#[test]
fn splitting_creates_two_kept_sections_at_the_cut() {
    let mut t = Timeline::new(60.0);
    assert!(t.split_at(20.0));
    let s = t.sections();
    assert_eq!(s.len(), 2);
    assert!(approx(s[0].end, 20.0) && approx(s[1].start, 20.0));
    assert!(s[0].keep && s[1].keep);
}

#[test]
fn splitting_on_an_existing_cut_or_the_edges_does_nothing() {
    let mut t = Timeline::new(60.0);
    t.split_at(20.0);
    assert!(!t.split_at(20.02));
    assert!(!t.split_at(0.0));
    assert!(!t.split_at(60.0));
    assert_eq!(t.sections().len(), 2);
}

#[test]
fn skipped_sections_drop_out_of_the_kept_ranges() {
    let mut t = Timeline::new(60.0);
    t.split_at(10.0);
    t.split_at(30.0);
    assert!(t.set_keep(t.section_at(15.0), false));
    assert_eq!(t.kept_ranges(), vec![(0.0, 10.0), (30.0, 60.0)]);
    assert!(approx(t.kept_seconds(), 40.0));
    assert!(!t.keeps_everything());
}

#[test]
fn neighbouring_kept_sections_merge_into_one_range() {
    let mut t = Timeline::new(60.0);
    t.split_at(10.0);
    t.split_at(30.0);
    assert_eq!(t.kept_ranges(), vec![(0.0, 60.0)]);
}

#[test]
fn painting_a_section_with_its_own_state_is_not_a_change() {
    let mut t = Timeline::new(60.0);
    assert!(!t.set_keep(0, true));
    assert!(!t.can_undo());
}

#[test]
fn undo_and_redo_walk_through_the_edits() {
    let mut t = Timeline::new(60.0);
    t.split_at(10.0);
    t.set_keep(1, false);
    assert!(t.undo());
    assert!(t.keeps_everything());
    assert_eq!(t.sections().len(), 2);
    assert!(t.undo());
    assert_eq!(t.sections().len(), 1);
    assert!(!t.undo());
    assert!(t.redo());
    assert!(t.redo());
    assert_eq!(t.kept_ranges(), vec![(0.0, 10.0)]);
    assert!(!t.redo());
}

#[test]
fn a_new_edit_after_undo_drops_the_redo_history() {
    let mut t = Timeline::new(60.0);
    t.split_at(10.0);
    t.undo();
    t.split_at(40.0);
    assert!(!t.redo());
    assert!(approx(t.sections()[0].end, 40.0));
}

#[test]
fn section_at_clamps_to_the_timeline() {
    let mut t = Timeline::new(60.0);
    t.split_at(10.0);
    assert_eq!(t.section_at(-5.0), 0);
    assert_eq!(t.section_at(5.0), 0);
    assert_eq!(t.section_at(10.0), 1);
    assert_eq!(t.section_at(99.0), 1);
}

#[test]
fn skipping_everything_leaves_nothing_to_transcribe() {
    let mut t = Timeline::new(60.0);
    t.set_keep(0, false);
    assert!(t.kept_ranges().is_empty());
    assert!(approx(t.kept_seconds(), 0.0));
}

// ── Silencing skipped audio ─────────────────────────────────────────────────────────────────

fn write_f32(path: &Path, samples: &[f32]) {
    let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
    fs::write(path, bytes).unwrap();
}

fn read_f32(path: &Path) -> Vec<f32> {
    fs::read(path)
        .unwrap()
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect()
}

#[test]
fn silence_outside_zeroes_only_the_skipped_samples() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("audio.f32");
    let sr = 10;
    write_f32(&path, &vec![0.5_f32; 60]); // 6 s at 10 Hz
    silence_outside(&path, &[(1.0, 2.0), (4.0, 5.0)], sr).unwrap();
    let out = read_f32(&path);
    assert_eq!(out.len(), 60, "length must not change");
    for (i, v) in out.iter().enumerate() {
        let kept = (10..20).contains(&i) || (40..50).contains(&i);
        assert_eq!(*v, if kept { 0.5 } else { 0.0 }, "sample {i}");
    }
}

#[test]
fn silence_outside_with_no_ranges_silences_everything() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("audio.f32");
    write_f32(&path, &[0.3_f32; 20]);
    silence_outside(&path, &[], 10).unwrap();
    assert!(read_f32(&path).iter().all(|v| *v == 0.0));
}

// ── Several tracks, one pass ────────────────────────────────────────────────────────────────

/// Answers one word per chunk and records how loud each chunk it heard was.
struct LoudnessModel {
    heard: Mutex<Vec<f32>>,
}

impl SpeechModel for LoudnessModel {
    fn recognize_text(&self, _audio: &[f32], _sr: usize) -> Result<String, String> {
        Ok(String::new())
    }
    fn recognize_with_timestamps(&self, audio: &[f32], _sr: usize) -> Result<TimestampedResult, String> {
        let peak = audio.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
        let mut heard = self.heard.lock().unwrap();
        heard.push(peak);
        Ok(TimestampedResult {
            tokens: vec![format!(" word{}", heard.len()), ".".into()],
            timestamps: vec![0.2, 0.4],
        })
    }
}

fn tone(ffmpeg: &str, path: &Path, seconds: u32) {
    let status = std::process::Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("sine=frequency=440:duration={seconds}:sample_rate=16000"))
        .arg(path)
        .status()
        .unwrap();
    assert!(status.success());
}

fn run_tracks(
    ffmpeg: &str,
    tracks: &[Track],
    keep: Option<&[(f64, f64)]>,
    folder: &Path,
) -> (Vec<cronista::engine::transcript::TranscriptionSegment>, Arc<LoudnessModel>) {
    let model = Arc::new(LoudnessModel {
        heard: Mutex::new(Vec::new()),
    });
    let m = Arc::clone(&model);
    let no_refiner: Option<
        fn() -> Option<Box<dyn FnMut(&[f32], Vec<String>, Vec<f64>, usize) -> (Vec<String>, Vec<f64>) + Send>>,
    > = None;
    let res = transcribe_tracks_sequential(
        move || Ok(m as Arc<dyn SpeechModel>),
        || {},
        no_refiner,
        ffmpeg,
        tracks,
        keep,
        folder,
        |_, _, _| {},
        |_| {},
        || false,
    )
    .unwrap();
    (res.segments, model)
}

#[test]
fn each_track_is_transcribed_and_labelled_with_its_source() {
    let Some(ffmpeg) = cronista::engine::ffmpeg_locator::find_ffmpeg() else {
        return;
    };
    let dir = TempDir::new().unwrap();
    let (a, b) = (dir.path().join("a.wav"), dir.path().join("b.wav"));
    tone(&ffmpeg, &a, 2);
    tone(&ffmpeg, &b, 2);
    let tracks = [
        Track { input: a, stream: 0, source: Some("mic".into()) },
        Track { input: b, stream: 0, source: Some("computer".into()) },
    ];
    let (segments, _) = run_tracks(&ffmpeg, &tracks, None, dir.path());
    let sources: Vec<_> = segments.iter().filter_map(|s| s.source.clone()).collect();
    assert!(sources.contains(&"mic".to_string()), "{segments:?}");
    assert!(sources.contains(&"computer".to_string()), "{segments:?}");
    assert!(
        fs::read_dir(dir.path()).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().ends_with(".f32")),
        "temporary audio must be removed"
    );
}

#[test]
fn skipped_parts_never_reach_the_model() {
    let Some(ffmpeg) = cronista::engine::ffmpeg_locator::find_ffmpeg() else {
        return;
    };
    let dir = TempDir::new().unwrap();
    let a = dir.path().join("a.wav");
    tone(&ffmpeg, &a, 3);
    let tracks = [Track { input: a, stream: 0, source: None }];
    let (segments, model) = run_tracks(&ffmpeg, &tracks, Some(&[]), dir.path());
    assert!(segments.is_empty(), "{segments:?}");
    assert!(model.heard.lock().unwrap().is_empty());
}

// ── Keeping each speaker's sound after a recording ──────────────────────────────────────────

#[test]
fn speaker_tapes_are_kept_as_one_small_file_with_a_stream_per_source() {
    use cronista::engine::recorders::{save_speaker_tracks, SPEAKERS_NAME};
    let Some(ffmpeg) = cronista::engine::ffmpeg_locator::find_ffmpeg() else {
        return;
    };
    let dir = TempDir::new().unwrap();
    let tapes = [dir.path().join("mic.f32"), dir.path().join("computer.f32")];
    for tape in &tapes {
        write_f32(tape, &vec![0.25_f32; SAMPLE_RATE * 2]);
    }
    save_speaker_tracks(&ffmpeg, &tapes, dir.path()).unwrap();

    let kept = dir.path().join(SPEAKERS_NAME);
    let size = fs::metadata(&kept).unwrap().len();
    assert!(size > 0 && size < 64_000, "two seconds should be tiny, got {size} bytes");
    for stream in 0..2 {
        let out = dir.path().join(format!("back-{stream}.f32"));
        cronista::importer::decode_audio_stream(&ffmpeg, &kept, stream, &out, |_| {}, || false).unwrap();
        let secs = fs::metadata(&out).unwrap().len() as f64 / 4.0 / SAMPLE_RATE as f64;
        assert!((secs - 2.0).abs() < 0.1, "stream {stream} lasts {secs} s");
    }
}

// ── Transcribing a saved item again ─────────────────────────────────────────────────────────

fn seg(start: f64, text: &str, source: Option<&str>) -> cronista::engine::transcript::TranscriptionSegment {
    cronista::engine::transcript::TranscriptionSegment::new(start, start + 1.0, text, source.map(String::from))
}

#[test]
fn replacing_a_transcript_updates_text_segments_and_search() {
    use cronista::library::{Library, NewRecording};
    let dir = TempDir::new().unwrap();
    let lib = Library::open(dir.path().join("library.db")).unwrap();
    let id = lib
        .add(&NewRecording {
            title: "Call".into(),
            created_at: "2026-12-05T10:00:00".into(),
            duration_seconds: 60.0,
            size_bytes: 1,
            folder: dir.path().to_string_lossy().into_owned(),
            video_path: String::new(),
            transcript: "old words".into(),
            segments: vec![seg(0.0, "old words", None)],
            labels: Default::default(),
            kind: "recording".into(),
        })
        .unwrap();

    let new_segments = vec![seg(5.0, "fresh budget", Some("mic"))];
    lib.replace_transcript(&id, &new_segments).unwrap();

    let rec = lib.get(&id).unwrap().unwrap();
    assert_eq!(rec.transcript, "fresh budget");
    assert_eq!(rec.segments, new_segments);
    assert_eq!(rec.title, "Call", "everything else stays");
    assert_eq!(lib.list(Some("budget"), 10).unwrap().len(), 1);
    assert!(lib.list(Some("old"), 10).unwrap().is_empty());
}

#[test]
fn a_recording_with_kept_speaker_tracks_is_transcribed_per_speaker() {
    use cronista::engine::recorders::SPEAKERS_NAME;
    use cronista::importer::tracks_for_retranscription;
    let dir = TempDir::new().unwrap();
    let media = dir.path().join("recording.mp4");
    fs::write(dir.path().join(SPEAKERS_NAME), b"x").unwrap();
    let tracks = tracks_for_retranscription(&media, dir.path(), &[]);
    assert_eq!(tracks.len(), 2);
    assert_eq!(tracks[0].input, dir.path().join(SPEAKERS_NAME));
    assert_eq!((tracks[0].stream, tracks[0].source.as_deref()), (0, Some("mic")));
    assert_eq!((tracks[1].stream, tracks[1].source.as_deref()), (1, Some("computer")));
}

#[test]
fn without_speaker_tracks_the_media_is_used_with_its_only_speaker() {
    use cronista::importer::tracks_for_retranscription;
    let dir = TempDir::new().unwrap();
    let media = dir.path().join("audio.m4a");
    let one = [seg(0.0, "a", Some("mic")), seg(2.0, "b", Some("mic"))];
    let tracks = tracks_for_retranscription(&media, dir.path(), &one);
    assert_eq!(tracks.len(), 1);
    assert_eq!(tracks[0].input, media);
    assert_eq!(tracks[0].source.as_deref(), Some("mic"));

    let mixed = [seg(0.0, "a", Some("mic")), seg(2.0, "b", Some("computer"))];
    assert_eq!(tracks_for_retranscription(&media, dir.path(), &mixed)[0].source, None);
    assert_eq!(tracks_for_retranscription(&media, dir.path(), &[])[0].source, None);
}
