//! H.264 encoder fallback outside screen capture: burning subtitles into a copy must also
//! survive a crashing GPU encoder by probing the same ladder on a synthetic frame.

use cronista::engine::video_encoder::{
    choose_encoder, file_probe_args, with_quiet_crashes, EncoderChoice, H264Encoder,
};
use cronista::subtitles::burn_plan;
use std::path::Path;

fn value_after(args: &[String], flag: &str) -> Option<String> {
    args.iter().position(|a| a == flag).map(|i| args[i + 1].clone())
}

fn filter(args: &[String]) -> String {
    value_after(args, "-vf").expect("video filter")
}

#[test]
fn choose_encoder_reports_every_failure_when_nothing_works() {
    let err = choose_encoder(|enc| Err(format!("{enc:?} broke"))).unwrap_err();
    for enc in H264Encoder::LADDER {
        assert!(err.contains(&format!("{enc:?} broke")), "{err}");
    }
}

#[test]
fn media_foundation_takes_nv12_and_openh264_takes_yuv420p() {
    assert_eq!(H264Encoder::MediaFoundationHardware.pixel_format(), "nv12");
    assert_eq!(H264Encoder::MediaFoundationSoftware.pixel_format(), "nv12");
    assert_eq!(H264Encoder::OpenH264.pixel_format(), "yuv420p");
}

#[test]
fn file_probe_encodes_one_synthetic_frame_without_touching_the_screen() {
    for enc in H264Encoder::LADDER {
        let args = file_probe_args(enc, 70);
        assert_eq!(value_after(&args, "-f").as_deref(), Some("lavfi"));
        assert!(!args.iter().any(|a| a.contains("gfxcapture")));
        assert_eq!(value_after(&args, "-frames:v").as_deref(), Some("1"));
        assert_eq!(args.last().map(String::as_str), Some("-"));
        assert!(args.windows(2).any(|w| w[0] == "-f" && w[1] == "null"));
        assert_eq!(
            value_after(&args, "-c:v"),
            value_after(&enc.codec_args(70, None), "-c:v")
        );
        assert!(filter(&args).ends_with(&format!("format={}", enc.pixel_format())));
    }
}

#[test]
fn subtitles_on_a_recording_use_the_chosen_encoder() {
    let plan = burn_plan(None, H264Encoder::MediaFoundationSoftware, 70);
    assert_eq!(plan.video, "recording.mp4");
    assert_eq!(plan.output_name, "recording-subtitled.mp4");
    assert_eq!(value_after(&plan.args, "-c:v").as_deref(), Some("h264_mf"));
    assert_eq!(value_after(&plan.args, "-hw_encoding").as_deref(), Some("0"));
    assert_eq!(value_after(&plan.args, "-scenario").as_deref(), Some("display_remoting"));
    assert!(filter(&plan.args).starts_with("fps=30,subtitles=subtitles.ass"));
    assert!(filter(&plan.args).ends_with("format=nv12"));
}

#[test]
fn subtitles_on_an_imported_video_can_use_openh264() {
    let clip = Path::new("clips").join("talk.mkv");
    let plan = burn_plan(Some(&clip), H264Encoder::OpenH264, 70);
    assert_eq!(plan.output_name, "talk-subtitled.mp4");
    assert_eq!(value_after(&plan.args, "-c:v").as_deref(), Some("libopenh264"));
    assert!(value_after(&plan.args, "-hw_encoding").is_none());
    assert!(value_after(&plan.args, "-scenario").is_none());
    assert!(filter(&plan.args).ends_with("format=yuv420p"));
    assert_eq!(value_after(&plan.args, "-c:a").as_deref(), Some("aac"));
}

#[test]
fn hardware_subtitles_keep_the_previous_arguments() {
    let plan = burn_plan(None, H264Encoder::MediaFoundationHardware, 70);
    let expected: Vec<String> = [
        "-c:v", "h264_mf", "-hw_encoding", "1", "-rate_control", "quality", "-quality", "70",
        "-scenario", "display_remoting", "-profile:v", "100", "-g", "300",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let at = plan.args.iter().position(|a| a == "-c:v").unwrap();
    assert_eq!(plan.args[at..at + expected.len()], expected[..]);
}

#[test]
fn encoder_choice_caches_success_only() {
    let choice = EncoderChoice::default();
    assert_eq!(choice.get(), None);
    assert!(choice.ensure_with(|_| Err("busy".to_string())).is_err());
    assert_eq!(choice.get(), None);
    let picked = choice.ensure_with(|enc| match enc {
        H264Encoder::MediaFoundationHardware => Err("crash".to_string()),
        _ => Ok(()),
    });
    assert_eq!(picked, Ok(H264Encoder::MediaFoundationSoftware));
    assert_eq!(choice.clone().get(), Some(H264Encoder::MediaFoundationSoftware));
}

/// A crashing encoder must not sit in Windows Error Reporting for seconds, and the app's own
/// error mode must come back so its real crashes still reach WER.
#[cfg(windows)]
#[test]
fn quiet_crashes_mutes_crash_reporting_only_while_spawning() {
    use windows::Win32::System::Diagnostics::Debug::{
        GetErrorMode, SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX,
    };
    let before = unsafe { GetErrorMode() };
    let inside = with_quiet_crashes(|| unsafe { GetErrorMode() });
    assert_ne!(inside & SEM_NOGPFAULTERRORBOX.0, 0, "mode inside: {inside:#x}");
    assert_ne!(inside & SEM_FAILCRITICALERRORS.0, 0, "mode inside: {inside:#x}");
    assert_eq!(unsafe { GetErrorMode() }, before);
}
