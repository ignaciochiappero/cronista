//! The editor's preview: waveform peaks and video frames.

use cronista::engine::preview::{grab_frame, peaks};
use std::fs;
use std::path::Path;
use tempfile::TempDir;

fn write_f32(path: &Path, samples: &[f32]) {
    let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
    fs::write(path, bytes).unwrap();
}

#[test]
fn peaks_keep_the_loudest_sample_of_each_slice() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("a.f32");
    // 2 s at 10 Hz: loud first second (one negative spike), quiet second.
    let mut samples = vec![0.1_f32; 20];
    samples[3] = -0.8;
    samples[12] = 0.3;
    write_f32(&path, &samples);
    let p = peaks(&path, 10, 2).unwrap();
    assert_eq!(p, vec![0.8, 0.1, 0.3, 0.1]);
}

#[test]
fn a_short_last_slice_still_gets_a_peak() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("a.f32");
    write_f32(&path, &[0.2, 0.2, 0.2, 0.2, 0.2, 0.5, 0.5]);
    assert_eq!(peaks(&path, 10, 2).unwrap(), vec![0.2, 0.5]);
}

fn make(ffmpeg: &str, lavfi: &str, extra: &[&str], out: &Path) {
    let status = std::process::Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", lavfi])
        .args(extra)
        .arg(out)
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn a_frame_comes_back_at_the_requested_size() {
    let Some(ffmpeg) = cronista::engine::ffmpeg_locator::find_ffmpeg() else {
        return;
    };
    let dir = TempDir::new().unwrap();
    let video = dir.path().join("v.mp4");
    make(&ffmpeg, "testsrc=size=320x180:rate=10:duration=3", &["-c:v", "mpeg4"], &video);
    let frame = grab_frame(&ffmpeg, &video, 1.5, 128, 72).expect("a frame");
    assert_eq!(frame.len(), 128 * 72 * 4);
    assert!(frame.chunks_exact(4).any(|px| px[0] > 40), "the test pattern is not black");
}

#[test]
fn a_taller_video_is_letterboxed_into_the_frame() {
    let Some(ffmpeg) = cronista::engine::ffmpeg_locator::find_ffmpeg() else {
        return;
    };
    let dir = TempDir::new().unwrap();
    let video = dir.path().join("tall.mp4");
    make(&ffmpeg, "color=c=white:size=180x320:rate=10:duration=1", &["-c:v", "mpeg4"], &video);
    let frame = grab_frame(&ffmpeg, &video, 0.2, 128, 72).expect("a frame");
    assert_eq!(frame.len(), 128 * 72 * 4);
    let px = |x: usize, y: usize| frame[(y * 128 + x) * 4];
    assert!(px(2, 36) < 30, "the sides are padding");
    assert!(px(64, 36) > 200, "the middle is the white video");
}

#[test]
fn audio_files_have_no_frames() {
    let Some(ffmpeg) = cronista::engine::ffmpeg_locator::find_ffmpeg() else {
        return;
    };
    let dir = TempDir::new().unwrap();
    let audio = dir.path().join("a.wav");
    make(&ffmpeg, "sine=frequency=440:duration=1", &[], &audio);
    assert!(grab_frame(&ffmpeg, &audio, 0.5, 128, 72).is_none());
}

#[cfg(windows)]
#[test]
fn playback_moves_forward_from_the_start_point_and_ends() {
    use cronista::engine::preview::Player;
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("silence.f32");
    write_f32(&path, &vec![0.0_f32; 16_000]); // 1 s of silence
    let player = match Player::start(&path, 0.5, 16_000) {
        Ok(p) => p,
        Err(err) => {
            eprintln!("no sound output here: {err}");
            return;
        }
    };
    assert!(player.position() >= 0.5);
    let t0 = std::time::Instant::now();
    while !player.is_finished() && t0.elapsed().as_secs() < 5 {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(player.is_finished(), "half a second of audio should end");
    assert!((player.position() - 1.0).abs() < 0.05, "ended at {}", player.position());
}
