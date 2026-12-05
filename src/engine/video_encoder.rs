//! H.264 encoder ladder shared by screen recording and subtitle burning.
//!
//! Some GPU encoders crash on some drivers (an Intel Quick Sync MFT crashes inside an MSIX
//! package, for example), so Cronista never assumes one works: it encodes a single frame with
//! each encoder in [`H264Encoder::LADDER`] and keeps the first that exits cleanly.

use crate::engine::ffmpeg_locator::configure_no_window;
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// How long one probe may take before it counts as failed. A crashing driver can keep the
/// process alive for several seconds while Windows Error Reporting collects the dump.
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(20);

/// H.264 encoders, in the order Cronista tries them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum H264Encoder {
    /// GPU encoder through Media Foundation (cheapest; screen frames never leave the GPU).
    MediaFoundationHardware,
    /// Microsoft's software H.264 encoder.
    MediaFoundationSoftware,
    /// OpenH264 built into FFmpeg; works without Media Foundation (Windows N editions).
    OpenH264,
}

impl H264Encoder {
    pub const LADDER: [H264Encoder; 3] = [
        H264Encoder::MediaFoundationHardware,
        H264Encoder::MediaFoundationSoftware,
        H264Encoder::OpenH264,
    ];

    pub fn label(self) -> &'static str {
        match self {
            H264Encoder::MediaFoundationHardware => "hardware H.264 (Media Foundation)",
            H264Encoder::MediaFoundationSoftware => "software H.264 (Media Foundation)",
            H264Encoder::OpenH264 => "software H.264 (OpenH264)",
        }
    }

    /// Pixel format to hand the encoder when frames are in system memory.
    pub fn pixel_format(self) -> &'static str {
        match self {
            H264Encoder::OpenH264 => "yuv420p",
            _ => "nv12",
        }
    }

    /// Codec arguments, `-c:v` through `-g`. `quality` is Media Foundation's 0-100 scale;
    /// `scenario` is a Media Foundation hint such as `display_remoting`.
    pub fn codec_args(self, quality: u32, scenario: Option<&str>) -> Vec<String> {
        let mut args: Vec<String> = match self {
            H264Encoder::MediaFoundationHardware | H264Encoder::MediaFoundationSoftware => {
                let hw = if self == H264Encoder::MediaFoundationHardware { "1" } else { "0" };
                let mut mf: Vec<String> = vec![
                    "-c:v".into(),
                    "h264_mf".into(),
                    "-hw_encoding".into(),
                    hw.into(),
                    "-rate_control".into(),
                    "quality".into(),
                    "-quality".into(),
                    quality.to_string(),
                ];
                if let Some(s) = scenario {
                    mf.extend(["-scenario".into(), s.into()]);
                }
                mf.extend(["-profile:v".into(), "100".into()]);
                mf
            }
            H264Encoder::OpenH264 => vec![
                "-c:v".into(),
                "libopenh264".into(),
                "-rc_mode".into(),
                "quality".into(),
                "-b:v".into(),
                openh264_bitrate(quality).into(),
                "-profile:v".into(),
                "high".into(),
            ],
        };
        args.extend(["-g".into(), "300".into()]);
        args
    }
}

/// OpenH264 has no constant-quality mode, so Media Foundation's quality maps to a bitrate.
pub fn openh264_bitrate(quality: u32) -> &'static str {
    match quality {
        q if q >= 80 => "10M",
        q if q <= 60 => "3M",
        _ => "6M",
    }
}

/// Tries each encoder of the ladder with `probe` and returns the first that works. The error
/// lists why each one failed, for the caller to wrap in a message.
pub fn choose_encoder<F>(mut probe: F) -> Result<H264Encoder, String>
where
    F: FnMut(H264Encoder) -> Result<(), String>,
{
    let mut failures = Vec::new();
    for enc in H264Encoder::LADDER {
        match probe(enc) {
            Ok(()) => return Ok(enc),
            Err(why) => failures.push(format!("{}: {why}", enc.label())),
        }
    }
    Err(failures.join("; "))
}

/// The encoder picked by the first successful probe, shared by clones for the app run.
/// Failures are not cached, so the next attempt probes again.
#[derive(Debug, Clone, Default)]
pub struct EncoderChoice(Arc<Mutex<Option<H264Encoder>>>);

impl EncoderChoice {
    pub fn get(&self) -> Option<H264Encoder> {
        *self.0.lock().unwrap()
    }

    pub fn set(&self, encoder: H264Encoder) {
        *self.0.lock().unwrap() = Some(encoder);
    }

    pub fn ensure_with<F>(&self, probe: F) -> Result<H264Encoder, String>
    where
        F: FnMut(H264Encoder) -> Result<(), String>,
    {
        let mut cached = self.0.lock().unwrap();
        if let Some(enc) = *cached {
            return Ok(enc);
        }
        let enc = choose_encoder(probe)?;
        *cached = Some(enc);
        Ok(enc)
    }
}

/// FFmpeg arguments that encode one synthetic frame from system memory, as subtitle burning
/// does, and discard it.
pub fn file_probe_args(encoder: H264Encoder, quality: u32) -> Vec<String> {
    let mut args: Vec<String> = vec![
        "-hide_banner".into(),
        "-nostdin".into(),
        "-loglevel".into(),
        "error".into(),
        "-f".into(),
        "lavfi".into(),
        "-i".into(),
        "color=c=black:s=320x240:r=30".into(),
        "-frames:v".into(),
        "1".into(),
        "-vf".into(),
        format!("format={}", encoder.pixel_format()),
    ];
    args.extend(encoder.codec_args(quality, None));
    args.extend(["-f".into(), "null".into(), "-".into()]);
    args
}

/// Runs `spawn` with Windows crash reporting muted, so a child that crashes exits at once
/// instead of waiting seconds for Windows Error Reporting. Children inherit the error mode
/// when they are created; the app's own mode is restored right after, so its crashes are
/// still reported.
#[cfg(windows)]
pub fn with_quiet_crashes<T>(spawn: impl FnOnce() -> T) -> T {
    use windows::Win32::System::Diagnostics::Debug::{
        GetErrorMode, SetErrorMode, SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX,
        THREAD_ERROR_MODE,
    };
    // SAFETY: these calls only read and write a process-wide flag word.
    let old = unsafe { GetErrorMode() };
    let quiet = old | SEM_FAILCRITICALERRORS.0 | SEM_NOGPFAULTERRORBOX.0;
    unsafe { SetErrorMode(THREAD_ERROR_MODE(quiet)) };
    let out = spawn();
    unsafe { SetErrorMode(THREAD_ERROR_MODE(old)) };
    out
}

#[cfg(not(windows))]
pub fn with_quiet_crashes<T>(spawn: impl FnOnce() -> T) -> T {
    spawn()
}

fn last_line(text: &str) -> &str {
    text.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("")
}

/// Runs one probe and reports whether FFmpeg exited cleanly. `nudge` is called every two
/// seconds while it runs (screen probes use it to make a still screen produce a frame).
pub fn run_probe<N: FnMut()>(ffmpeg: &str, args: &[String], mut nudge: N) -> Result<(), String> {
    let mut cmd = Command::new(ffmpeg);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    configure_no_window(&mut cmd);
    let mut child = with_quiet_crashes(|| cmd.spawn())
        .map_err(|e| format!("FFmpeg did not start: {e}"))?;

    let stderr = child.stderr.take();
    let reader = thread::spawn(move || {
        let mut text = String::new();
        if let Some(mut err) = stderr {
            let _ = err.read_to_string(&mut text);
        }
        text
    });

    let started = Instant::now();
    let mut next_nudge = Duration::from_secs(2);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {}
            Err(_) => break None,
        }
        let elapsed = started.elapsed();
        if elapsed >= PROBE_TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        if elapsed >= next_nudge {
            nudge();
            next_nudge += Duration::from_secs(2);
        }
        thread::sleep(Duration::from_millis(50));
    };
    let log = reader.join().unwrap_or_default();
    let detail = last_line(&log);
    match status {
        Some(status) if status.success() => Ok(()),
        Some(status) => {
            let code = status
                .code()
                .map(|c| format!("exit code {:#010X}", c as u32))
                .unwrap_or_else(|| "no exit code".into());
            Err(if detail.is_empty() {
                code
            } else {
                format!("{code}, {detail}")
            })
        }
        None => Err(format!("no answer after {} s", PROBE_TIMEOUT.as_secs())),
    }
}
