//! Transcribes dropped or picked audio/video files in any format FFmpeg reads.
//! Exact behavioral parity with `cronista/importer.py`.

use crate::engine::ffmpeg_locator::{configure_no_window, run_with_progress};
use crate::engine::final_pass::{
    refine_chunks_file, run_final_pass_file, run_parakeet_chunks_file, FinalPassOptions, RefinerFn,
    SpeechModel,
};
use crate::engine::transcript::TranscriptionSegment;
use crate::engine::recorders::SPEAKERS_NAME;
use crate::engine::voices::{drop_echoes, SOURCES};
use regex::Regex;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use thiserror::Error;

pub const SAMPLE_RATE: usize = 16_000;
pub const AUDIO_NAME: &str = "audio-16k.f32";
pub const CHUNK_SECONDS: f64 = 30.0;
pub const SEARCH_SECONDS: f64 = 5.0;

pub const MEDIA_EXTENSIONS: &[&str] = &[
    "mp3", "wav", "m4a", "aac", "ogg", "oga", "opus", "flac", "wma", "aif", "aiff", "amr", "mka",
    "mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv", "flv", "mpg", "mpeg", "ts", "mts", "m2ts",
    "3gp",
];

#[derive(Debug, Error)]
pub enum ImportError {
    #[error("{0}")]
    Failed(String),
    #[error("Transcription cancelled")]
    Cancelled,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MediaInfo {
    pub duration: f64,
    pub has_audio: bool,
    pub has_video: bool,
}

#[derive(Debug, Clone)]
pub struct ImportResult {
    pub duration: f64,
    pub has_video: bool,
    pub segments: Vec<TranscriptionSegment>,
}

fn duration_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?m)^\s*Duration: (\d+):(\d\d):(\d\d(?:\.\d+)?)").unwrap())
}

fn stream_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?m)^\s*Stream #\d+:\d+\S*: (\w+): (.*)$").unwrap())
}

/// Parses `ffmpeg -i <file>` stderr output for duration, audio, and non-cover-art video streams.
pub fn read_report(report: &str) -> Result<MediaInfo, ImportError> {
    if !report.contains("Input #0") {
        return Err(ImportError::Failed(
            "Cronista can't read this file. It doesn't look like audio or video.".to_string(),
        ));
    }
    let duration = duration_re()
        .captures(report)
        .map(|cap| {
            let h: f64 = cap[1].parse().unwrap_or(0.0);
            let m: f64 = cap[2].parse().unwrap_or(0.0);
            let s: f64 = cap[3].parse().unwrap_or(0.0);
            h * 3600.0 + m * 60.0 + s
        })
        .unwrap_or(0.0);

    let mut has_audio = false;
    let mut has_video = false;
    for cap in stream_re().captures_iter(report) {
        let kind = &cap[1];
        let details = &cap[2];
        if kind == "Audio" {
            has_audio = true;
        } else if kind == "Video" && !details.contains("(attached pic)") {
            has_video = true;
        }
    }
    Ok(MediaInfo {
        duration,
        has_audio,
        has_video,
    })
}

/// Converts a filesystem path into an absolute local path safe to pass after FFmpeg `-i`:
/// - Resolves relative paths so leading `-` or protocol-like prefixes cannot be misparsed.
/// - Strips Windows `\\?\` verbatim prefixes (`\\?\UNC\` -> `\\`, `\\?\C:\` -> `C:\`) that FFmpeg rejects.
pub fn safe_ffmpeg_input_path(path: &Path) -> String {
    let abs = fs::canonicalize(path).unwrap_or_else(|_| {
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir()
                .map(|cwd| cwd.join(path))
                .unwrap_or_else(|_| path.to_path_buf())
        }
    });
    let s = abs.to_string_lossy();
    if let Some(unc) = s.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        s.into_owned()
    }
}

pub fn probe(ffmpeg: &str, path: &Path) -> Result<MediaInfo, ImportError> {
    let safe_input = safe_ffmpeg_input_path(path);
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-hide_banner", "-nostdin", "-protocol_whitelist", "file", "-i"])
        .arg(&safe_input);
    configure_no_window(&mut cmd);
    let out = cmd
        .output()
        .map_err(|e| ImportError::Failed(format!("Running ffmpeg failed: {e}")))?;
    let stderr = String::from_utf8_lossy(&out.stderr);
    read_report(&stderr)
}

pub fn decode_audio<P, S>(
    ffmpeg: &str,
    path: &Path,
    target: &Path,
    progress: P,
    stopped: S,
) -> Result<(), ImportError>
where
    P: FnMut(f64),
    S: Fn() -> bool,
{
    decode_audio_stream(ffmpeg, path, 0, target, progress, stopped)
}

/// Decodes audio stream number `stream` of `path` to 16 kHz mono f32 at `target`.
pub fn decode_audio_stream<P, S>(
    ffmpeg: &str,
    path: &Path,
    stream: usize,
    target: &Path,
    mut progress: P,
    stopped: S,
) -> Result<(), ImportError>
where
    P: FnMut(f64),
    S: Fn() -> bool,
{
    let safe_input = safe_ffmpeg_input_path(path);
    let safe_target = safe_ffmpeg_input_path(target);
    let args: Vec<String> = vec![
        "-hide_banner".into(),
        "-nostdin".into(),
        "-loglevel".into(),
        "error".into(),
        "-y".into(),
        "-protocol_whitelist".into(),
        "file,pipe".into(),
        "-i".into(),
        safe_input,
        "-map".into(),
        format!("0:a:{stream}"),
        "-vn".into(),
        "-sn".into(),
        "-dn".into(),
        "-ac".into(),
        "1".into(),
        "-ar".into(),
        SAMPLE_RATE.to_string(),
        "-f".into(),
        "f32le".into(),
        "-progress".into(),
        "pipe:1".into(),
        "-stats_period".into(),
        "0.25".into(),
        safe_target,
    ];

    let res = run_with_progress(ffmpeg, &args, None, &mut progress, &stopped);
    if stopped() {
        let _ = fs::remove_file(target);
        return Err(ImportError::Cancelled);
    }
    match res {
        Ok((0, _)) => {
            let secs = fs::metadata(target)
                .map(|m| m.len() as f64 / 4.0 / SAMPLE_RATE as f64)
                .unwrap_or(0.0);
            progress(secs);
            Ok(())
        }
        Ok((_, errors)) => {
            let _ = fs::remove_file(target);
            let tail: String = errors
                .trim()
                .chars()
                .rev()
                .take(300)
                .collect::<String>()
                .chars()
                .rev()
                .collect();
            Err(ImportError::Failed(format!(
                "Reading the file's sound failed: {tail}"
            )))
        }
        Err(e) => {
            let _ = fs::remove_file(target);
            Err(ImportError::Failed(e))
        }
    }
}

pub fn transcribe_file<P, L, S>(
    model: &dyn SpeechModel,
    ffmpeg: &str,
    path: &Path,
    folder: &Path,
    mut progress: P,
    mut lines: L,
    stopped: S,
    refine: Option<RefinerFn<'_>>,
) -> Result<ImportResult, ImportError>
where
    P: FnMut(&str, f64, f64),
    L: FnMut(&[TranscriptionSegment]),
    S: Fn() -> bool,
{
    let info = probe(ffmpeg, path)?;
    if !info.has_audio {
        return Err(ImportError::Failed(
            "This file has no sound to transcribe.".to_string(),
        ));
    }

    let audio = folder.join(AUDIO_NAME);
    progress("reading", 0.0, info.duration);
    if let Err(err) = decode_audio(
        ffmpeg,
        path,
        &audio,
        |secs| progress("reading", secs, info.duration.max(secs)),
        &stopped,
    ) {
        let _ = fs::remove_file(&audio);
        return Err(err);
    }

    let total = fs::metadata(&audio)
        .map(|m| m.len() as f64 / 4.0 / SAMPLE_RATE as f64)
        .unwrap_or(0.0);
    progress("transcribing", 0.0, total);

    let opts = FinalPassOptions {
        sample_rate: SAMPLE_RATE,
        chunk_seconds: CHUNK_SECONDS,
        search_seconds: SEARCH_SECONDS,
        silence: 0.002,
    };
    let pass_res = run_final_pass_file(
        model,
        &audio,
        opts,
        |new_segs, secs| {
            if !new_segs.is_empty() {
                lines(new_segs);
            }
            progress("transcribing", secs, total);
        },
        &stopped,
        refine,
    );
    let _ = fs::remove_file(&audio);

    let segments = pass_res.map_err(ImportError::Failed)?;
    if stopped() {
        return Err(ImportError::Cancelled);
    }

    Ok(ImportResult {
        duration: if info.duration > 0.0 {
            info.duration
        } else {
            total
        },
        has_video: info.has_video,
        segments,
    })
}

/// One audio stream to transcribe, tagged with the speaker source it belongs to
/// (`mic` / `computer` for Cronista recordings, `None` for imported files).
#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    pub input: PathBuf,
    /// Audio stream index inside `input` (`0:a:<stream>`).
    pub stream: usize,
    pub source: Option<String>,
}

/// What to transcribe when a saved item is transcribed again: each speaker's own sound if the
/// recording kept it (see [`SPEAKERS_NAME`]), otherwise the media itself, labelled with its
/// previous speaker when there was only one.
pub fn tracks_for_retranscription(
    media: &Path,
    folder: &Path,
    old_segments: &[TranscriptionSegment],
) -> Vec<Track> {
    let speakers = folder.join(SPEAKERS_NAME);
    if speakers.is_file() {
        return SOURCES
            .iter()
            .enumerate()
            .map(|(stream, source)| Track {
                input: speakers.clone(),
                stream,
                source: Some((*source).to_string()),
            })
            .collect();
    }
    let mut sources = old_segments.iter().map(|s| s.source.as_deref());
    let first = sources.next().flatten();
    let only = if sources.all(|s| s == first) { first } else { None };
    vec![Track {
        input: media.to_path_buf(),
        stream: 0,
        source: only.map(String::from),
    }]
}

/// Zeroes every sample of a 16 kHz-style f32 file outside the `keep` ranges (seconds), in
/// place. The final pass skips silent chunks, so skipped parts cost nothing and transcript
/// times still match the original media.
pub fn silence_outside(path: &Path, keep: &[(f64, f64)], sample_rate: usize) -> std::io::Result<()> {
    use std::io::{Seek, SeekFrom, Write};
    let total = (fs::metadata(path)?.len() / 4) as usize;
    let to_sample = |t: f64| ((t.max(0.0) * sample_rate as f64).round() as usize).min(total);
    let mut gaps = Vec::new();
    let mut cursor = 0;
    for &(a, b) in keep {
        let (a, b) = (to_sample(a), to_sample(b));
        if a > cursor {
            gaps.push((cursor, a));
        }
        cursor = cursor.max(b);
    }
    if cursor < total {
        gaps.push((cursor, total));
    }

    let mut file = fs::OpenOptions::new().write(true).open(path)?;
    let zeros = vec![0u8; 64 * 1024];
    for (a, b) in gaps {
        file.seek(SeekFrom::Start(a as u64 * 4))?;
        let mut left = (b - a) * 4;
        while left > 0 {
            let n = left.min(zeros.len());
            file.write_all(&zeros[..n])?;
            left -= n;
        }
    }
    file.flush()
}

fn decoded_seconds(path: &Path) -> f64 {
    fs::metadata(path)
        .map(|m| m.len() as f64 / 4.0 / SAMPLE_RATE as f64)
        .unwrap_or(0.0)
}

/// Memory-efficient two-stage transcription of one or more tracks:
/// 1. Decodes each track to `audio-16k-<n>.f32` and silences what `keep` leaves out.
/// 2. Acquires Parakeet (`acquire_parakeet`) and runs Stage 1 over every track.
/// 3. Drops Parakeet (`on_release_parakeet`) BEFORE loading Canary via `acquire_refiner`.
/// 4. If a refiner is returned, runs Stage 2 over the saved chunks, then drops the refiner.
///
/// Peak RAM stays bounded by `max(Parakeet, Canary)` instead of `Parakeet + Canary`.
/// `keep = None` transcribes everything. Segments carry each track's source.
#[allow(clippy::too_many_arguments)]
pub fn transcribe_tracks_sequential<A, R, F, P, L, S>(
    acquire_parakeet: A,
    on_release_parakeet: R,
    acquire_refiner: Option<F>,
    ffmpeg: &str,
    tracks: &[Track],
    keep: Option<&[(f64, f64)]>,
    folder: &Path,
    mut progress: P,
    mut lines: L,
    stopped: S,
) -> Result<ImportResult, ImportError>
where
    A: FnOnce() -> Result<std::sync::Arc<dyn SpeechModel>, String>,
    R: FnOnce(),
    F: FnOnce() -> Option<Box<dyn FnMut(&[f32], Vec<String>, Vec<f64>, usize) -> (Vec<String>, Vec<f64>) + Send>>,
    P: FnMut(&str, f64, f64),
    L: FnMut(&[TranscriptionSegment]),
    S: Fn() -> bool,
{
    let Some(first) = tracks.first() else {
        return Err(ImportError::Failed("There is nothing to transcribe.".to_string()));
    };
    let info = probe(ffmpeg, &first.input)?;
    if !info.has_audio {
        return Err(ImportError::Failed(
            "This file has no sound to transcribe.".to_string(),
        ));
    }

    let audio: Vec<PathBuf> = (0..tracks.len())
        .map(|i| folder.join(format!("audio-16k-{i}.f32")))
        .collect();
    let cleanup = |paths: &[PathBuf]| {
        for p in paths {
            let _ = fs::remove_file(p);
        }
    };

    // Decode (and silence the skipped parts of) every track.
    let read_total = info.duration.max(0.0) * tracks.len() as f64;
    progress("reading", 0.0, read_total);
    for (i, track) in tracks.iter().enumerate() {
        let before = info.duration.max(0.0) * i as f64;
        let res = decode_audio_stream(
            ffmpeg,
            &track.input,
            track.stream,
            &audio[i],
            |secs| progress("reading", before + secs, read_total.max(before + secs)),
            &stopped,
        );
        if let Err(err) = res {
            cleanup(&audio);
            return Err(err);
        }
        if let Some(ranges) = keep {
            if let Err(e) = silence_outside(&audio[i], ranges, SAMPLE_RATE) {
                cleanup(&audio);
                return Err(ImportError::Failed(format!("Preparing the sound failed: {e}")));
            }
        }
    }

    let lengths: Vec<f64> = audio.iter().map(|p| decoded_seconds(p)).collect();
    let total: f64 = lengths.iter().sum();
    let has_refiner = acquire_refiner.is_some();
    let total_units = if has_refiner { total * 2.0 } else { total };
    progress("transcribing", 0.0, total_units);

    let opts = || FinalPassOptions {
        sample_rate: SAMPLE_RATE,
        chunk_seconds: CHUNK_SECONDS,
        search_seconds: SEARCH_SECONDS,
        silence: 0.002,
    };
    let tag = |segs: Vec<TranscriptionSegment>, source: &Option<String>| -> Vec<TranscriptionSegment> {
        segs.into_iter()
            .map(|s| TranscriptionSegment::new(s.start, s.end, s.text, source.clone()))
            .collect()
    };

    // Stage 1: Parakeet over every track.
    let parakeet = match acquire_parakeet() {
        Ok(m) => m,
        Err(e) => {
            cleanup(&audio);
            return Err(ImportError::Failed(e));
        }
    };
    let mut raw_per_track = Vec::with_capacity(tracks.len());
    let mut parakeet_segments = Vec::new();
    let mut done_before = 0.0;
    for (i, track) in tracks.iter().enumerate() {
        let stage1 = run_parakeet_chunks_file(
            parakeet.as_ref(),
            &audio[i],
            opts(),
            |new_segs, secs| {
                if !new_segs.is_empty() {
                    lines(&tag(new_segs.to_vec(), &track.source));
                }
                progress("transcribing", done_before + secs, total_units);
            },
            &stopped,
        );
        match stage1 {
            Ok((raw, segs)) => {
                raw_per_track.push(raw);
                parakeet_segments.extend(tag(segs, &track.source));
            }
            Err(e) => {
                drop(parakeet);
                on_release_parakeet();
                cleanup(&audio);
                return Err(ImportError::Failed(e));
            }
        }
        done_before += lengths[i];
        if stopped() {
            break;
        }
    }
    drop(parakeet);
    on_release_parakeet();

    if stopped() {
        cleanup(&audio);
        return Err(ImportError::Cancelled);
    }

    // Stage 2: optional Canary refinement (Parakeet is already out of RAM).
    let mut segments = parakeet_segments;
    if let Some(make_refiner) = acquire_refiner {
        if let Some(mut refiner_box) = make_refiner() {
            let mut refined = Vec::new();
            let mut done_before = total;
            for (i, (track, raw)) in tracks.iter().zip(raw_per_track).enumerate() {
                let refiner_fn: RefinerFn<'_> = &mut *refiner_box;
                let stage2 = refine_chunks_file(
                    &audio[i],
                    SAMPLE_RATE,
                    raw,
                    refiner_fn,
                    |new_segs, secs| {
                        if !new_segs.is_empty() {
                            lines(&tag(new_segs.to_vec(), &track.source));
                        }
                        progress("transcribing", done_before + secs, total_units);
                    },
                    &stopped,
                );
                match stage2 {
                    Ok(segs) => refined.extend(tag(segs, &track.source)),
                    Err(e) => {
                        cleanup(&audio);
                        return Err(ImportError::Failed(e));
                    }
                }
                done_before += lengths[i];
            }
            segments = refined;
        }
    }
    cleanup(&audio);

    if stopped() {
        return Err(ImportError::Cancelled);
    }
    segments = if tracks.len() > 1 {
        drop_echoes(&segments, 0.6, 1.0)
    } else {
        segments
    };

    Ok(ImportResult {
        duration: if info.duration > 0.0 {
            info.duration
        } else {
            lengths.iter().cloned().fold(0.0, f64::max)
        },
        has_video: info.has_video,
        segments,
    })
}
