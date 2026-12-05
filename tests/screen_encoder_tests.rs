//! Screen encoder fallback: Cronista must record the screen on any GPU/CPU. It probes the
//! encoders in order (hardware Media Foundation, software Media Foundation, OpenH264) and keeps
//! the first one that works, because some hardware encoders crash on some drivers.

use cronista::engine::recorders::{
    choose_screen_encoder, PipeInputSpec, RecorderSettings, WindowsRecorder,
};
use cronista::engine::video_encoder::H264Encoder;
use std::cell::RefCell;
use std::sync::atomic::{AtomicUsize, Ordering};
use tempfile::TempDir;

fn mic() -> PipeInputSpec {
    PipeInputSpec {
        ffmpeg_input: vec!["-f".into(), "f32le".into(), "-i".into(), r"\\.\pipe\mic".into()],
    }
}

fn screen_args(rec: &WindowsRecorder) -> Vec<String> {
    let dir = TempDir::new().unwrap();
    let procs = rec.processes(dir.path(), &RecorderSettings::default(), &[mic()]);
    assert_eq!(procs[0].name, "screen");
    procs[0].args.clone()
}

fn graph(args: &[String]) -> String {
    let at = args.iter().position(|a| a == "-filter_complex").expect("filter graph");
    args[at + 1].clone()
}

fn value_after(args: &[String], flag: &str) -> Option<String> {
    args.iter().position(|a| a == flag).map(|i| args[i + 1].clone())
}

#[test]
fn ladder_tries_hardware_then_software_then_openh264() {
    assert_eq!(
        H264Encoder::LADDER,
        [
            H264Encoder::MediaFoundationHardware,
            H264Encoder::MediaFoundationSoftware,
            H264Encoder::OpenH264,
        ]
    );
}

#[test]
fn crashing_hardware_encoder_falls_back_to_software() {
    let tried = RefCell::new(Vec::new());
    let chosen = choose_screen_encoder(|enc| {
        tried.borrow_mut().push(enc);
        match enc {
            H264Encoder::MediaFoundationHardware => Err("exit -1073741819".into()),
            _ => Ok(()),
        }
    });
    assert_eq!(chosen, Ok(H264Encoder::MediaFoundationSoftware));
    assert_eq!(
        *tried.borrow(),
        vec![
            H264Encoder::MediaFoundationHardware,
            H264Encoder::MediaFoundationSoftware
        ]
    );
}

#[test]
fn working_hardware_encoder_is_probed_once() {
    let tried = RefCell::new(Vec::new());
    let chosen = choose_screen_encoder(|enc| {
        tried.borrow_mut().push(enc);
        Ok(())
    });
    assert_eq!(chosen, Ok(H264Encoder::MediaFoundationHardware));
    assert_eq!(tried.borrow().len(), 1);
}

#[test]
fn no_media_foundation_still_records_with_openh264() {
    let chosen = choose_screen_encoder(|enc| match enc {
        H264Encoder::OpenH264 => Ok(()),
        _ => Err("h264_mf not available".into()),
    });
    assert_eq!(chosen, Ok(H264Encoder::OpenH264));
}

#[test]
fn no_working_encoder_explains_and_points_to_audio_only() {
    let err = choose_screen_encoder(|enc| Err(format!("{enc:?} broke"))).unwrap_err();
    assert!(err.contains("Audio only"), "{err}");
    assert!(err.contains("MediaFoundationHardware broke"), "{err}");
    assert!(err.contains("OpenH264 broke"), "{err}");
}

#[test]
fn hardware_args_keep_frames_on_the_gpu() {
    let rec = WindowsRecorder::new("ffmpeg".into());
    rec.set_screen_encoder(H264Encoder::MediaFoundationHardware);
    let args = screen_args(&rec);
    assert!(!graph(&args).contains("hwdownload"));
    assert_eq!(value_after(&args, "-c:v").as_deref(), Some("h264_mf"));
    assert_eq!(value_after(&args, "-hw_encoding").as_deref(), Some("1"));
}

#[test]
fn software_args_download_frames_and_disable_hardware() {
    let rec = WindowsRecorder::new("ffmpeg".into());
    rec.set_screen_encoder(H264Encoder::MediaFoundationSoftware);
    let args = screen_args(&rec);
    assert!(graph(&args).contains("gfxcapture="));
    assert!(graph(&args).contains("hwdownload,format=bgra"));
    assert!(graph(&args).contains("showinfo"), "first-frame detection needs showinfo");
    assert_eq!(value_after(&args, "-c:v").as_deref(), Some("h264_mf"));
    assert_eq!(value_after(&args, "-hw_encoding").as_deref(), Some("0"));
}

#[test]
fn openh264_args_feed_yuv420p() {
    let rec = WindowsRecorder::new("ffmpeg".into());
    rec.set_screen_encoder(H264Encoder::OpenH264);
    let args = screen_args(&rec);
    assert!(graph(&args).contains("hwdownload,format=bgra,format=yuv420p"));
    assert_eq!(value_after(&args, "-c:v").as_deref(), Some("libopenh264"));
    assert!(value_after(&args, "-hw_encoding").is_none());
}

#[test]
fn probe_runs_the_recording_encoder_on_one_discarded_frame() {
    for enc in H264Encoder::LADDER {
        let rec = WindowsRecorder::new("ffmpeg".into());
        rec.set_screen_encoder(enc);
        let record = screen_args(&rec);
        let probe = WindowsRecorder::probe_args(enc, &RecorderSettings::default());

        assert_eq!(value_after(&probe, "-frames:v").as_deref(), Some("1"));
        assert_eq!(value_after(&probe, "-f").as_deref(), Some("null"));
        assert_eq!(value_after(&probe, "-c:v"), value_after(&record, "-c:v"));
        assert_eq!(value_after(&probe, "-hw_encoding"), value_after(&record, "-hw_encoding"));
        let probe_graph = graph(&probe);
        let record_graph = graph(&record);
        let capture = record_graph.split(",showinfo").next().unwrap();
        assert!(probe_graph.starts_with(capture), "{probe_graph} vs {record_graph}");
    }
}

#[test]
fn chosen_encoder_is_cached_and_shared_by_clones() {
    let rec = WindowsRecorder::new("ffmpeg".into());
    let clone = rec.clone();
    let probes = AtomicUsize::new(0);
    let probe = |enc: H264Encoder| {
        probes.fetch_add(1, Ordering::SeqCst);
        match enc {
            H264Encoder::MediaFoundationHardware => Err("crash".to_string()),
            _ => Ok(()),
        }
    };
    assert_eq!(
        rec.ensure_screen_encoder_with(probe),
        Ok(H264Encoder::MediaFoundationSoftware)
    );
    assert_eq!(
        clone.ensure_screen_encoder_with(probe),
        Ok(H264Encoder::MediaFoundationSoftware)
    );
    assert_eq!(probes.load(Ordering::SeqCst), 2, "second call must reuse the cached choice");
    let args = screen_args(&clone);
    assert_eq!(value_after(&args, "-hw_encoding").as_deref(), Some("0"));
}

#[test]
fn failed_probe_is_not_cached_so_the_next_recording_retries() {
    let rec = WindowsRecorder::new("ffmpeg".into());
    assert!(rec.ensure_screen_encoder_with(|_| Err("busy".to_string())).is_err());
    assert_eq!(
        rec.ensure_screen_encoder_with(|_| Ok(())),
        Ok(H264Encoder::MediaFoundationHardware)
    );
}
