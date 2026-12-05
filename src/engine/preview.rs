//! What the editor shows and plays before transcribing: waveform peaks of the decoded
//! 16 kHz mono audio, video frames grabbed with FFmpeg, and playback of the decoded audio.

use crate::engine::ffmpeg_locator::configure_no_window;
use crate::importer::safe_ffmpeg_input_path;
use std::fs::File;
use std::io::{self, BufReader, Read};
use std::path::Path;
use std::process::{Command, Stdio};

/// The loudest absolute sample of every `1 / per_second` slice of a little-endian f32 file.
pub fn peaks(path: &Path, sample_rate: usize, per_second: usize) -> io::Result<Vec<f32>> {
    let slice = (sample_rate / per_second.max(1)).max(1);
    let mut reader = BufReader::new(File::open(path)?);
    let mut buf = vec![0u8; slice * 4];
    let mut out = Vec::new();
    loop {
        let n = read_up_to(&mut reader, &mut buf)?;
        let whole = n - n % 4;
        if whole == 0 {
            break;
        }
        let peak = buf[..whole]
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]).abs())
            .fold(0.0_f32, f32::max);
        out.push(peak);
        if n < buf.len() {
            break;
        }
    }
    Ok(out)
}

/// Fills `buf` unless the reader ends first; returns how many bytes were read.
fn read_up_to(reader: &mut impl Read, buf: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        match reader.read(&mut buf[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(filled)
}

/// The video frame at `at` seconds as `width` x `height` RGBA, letterboxed on black.
/// `None` when the file has no video there.
pub fn grab_frame(ffmpeg: &str, path: &Path, at: f64, width: u32, height: u32) -> Option<Vec<u8>> {
    let filter = format!(
        "scale={width}:{height}:force_original_aspect_ratio=decrease,\
         pad={width}:{height}:(ow-iw)/2:(oh-ih)/2:color=black"
    );
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-hide_banner", "-nostdin", "-loglevel", "error"])
        .args(["-protocol_whitelist", "file", "-ss"])
        .arg(format!("{:.3}", at.max(0.0)))
        .arg("-i")
        .arg(safe_ffmpeg_input_path(path))
        .args(["-map", "0:v:0", "-an", "-sn", "-frames:v", "1", "-vf"])
        .arg(filter)
        .args(["-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    configure_no_window(&mut cmd);
    let out = cmd.output().ok()?;
    let expected = (width * height * 4) as usize;
    (out.stdout.len() == expected).then_some(out.stdout)
}

#[cfg(windows)]
pub use player::Player;

#[cfg(windows)]
mod player {
    use crate::engine::wasapi::{device_enumerator, ComGuard, WasapiRender};
    use std::fs::File;
    use std::io::{Seek, SeekFrom};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{mpsc, Arc};
    use std::thread::{self, JoinHandle};
    use std::time::Duration;

    /// Plays a 16 kHz-style mono f32 file on the default output from a given second.
    /// Dropping it stops the sound.
    pub struct Player {
        from: f64,
        rate: u32,
        played: Arc<AtomicU64>,
        finished: Arc<AtomicBool>,
        stop: Arc<AtomicBool>,
        handle: Option<JoinHandle<()>>,
    }

    impl Player {
        pub fn start(samples: &Path, from: f64, rate: u32) -> Result<Self, String> {
            let played = Arc::new(AtomicU64::new(0));
            let finished = Arc::new(AtomicBool::new(false));
            let stop = Arc::new(AtomicBool::new(false));
            let (ready_tx, ready_rx) = mpsc::channel();
            let path: PathBuf = samples.to_path_buf();
            let (p, f, s) = (Arc::clone(&played), Arc::clone(&finished), Arc::clone(&stop));
            let handle = thread::spawn(move || {
                let res = play(&path, from, rate, &p, &s, &ready_tx);
                if let Err(err) = res {
                    let _ = ready_tx.send(Err(err));
                }
                f.store(true, Ordering::Relaxed);
            });
            match ready_rx.recv_timeout(Duration::from_secs(3)) {
                Ok(Ok(())) => Ok(Self {
                    from,
                    rate,
                    played,
                    finished,
                    stop,
                    handle: Some(handle),
                }),
                Ok(Err(err)) => {
                    let _ = handle.join();
                    Err(err)
                }
                Err(_) => {
                    stop.store(true, Ordering::Relaxed);
                    Err("The sound output didn't answer.".into())
                }
            }
        }

        /// The second being heard right now.
        pub fn position(&self) -> f64 {
            self.from + self.played.load(Ordering::Relaxed) as f64 / self.rate as f64
        }

        pub fn is_finished(&self) -> bool {
            self.finished.load(Ordering::Relaxed)
        }
    }

    impl Drop for Player {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(h) = self.handle.take() {
                let _ = h.join();
            }
        }
    }

    fn play(
        path: &Path,
        from: f64,
        rate: u32,
        played: &AtomicU64,
        stop: &AtomicBool,
        ready: &mpsc::Sender<Result<(), String>>,
    ) -> Result<(), String> {
        let _com = ComGuard::init();
        let out = WasapiRender::open_default(&device_enumerator()?, rate, 1)?;
        let mut file = File::open(path).map_err(|e| format!("Opening the preview audio failed: {e}"))?;
        let offset = (from.max(0.0) * rate as f64) as u64 * 4;
        file.seek(SeekFrom::Start(offset))
            .map_err(|e| format!("Seeking the preview audio failed: {e}"))?;

        let capacity = out.buffer_frames();
        let mut bytes = vec![0u8; capacity as usize * 4];
        let mut samples: Vec<f32> = Vec::with_capacity(capacity as usize);
        let mut written: u64 = 0;
        let mut at_end = false;
        let mut started = false;
        while !stop.load(Ordering::Relaxed) {
            let pending = out.padding()?;
            played.store(written.saturating_sub(pending as u64), Ordering::Relaxed);
            if at_end && pending == 0 {
                break;
            }
            let free = (capacity - pending) as usize;
            if free > 0 && !at_end {
                let n = super::read_up_to(&mut file, &mut bytes[..free * 4])
                    .map_err(|e| format!("Reading the preview audio failed: {e}"))?;
                at_end = n < free * 4;
                samples.clear();
                samples.extend(
                    bytes[..n - n % 4]
                        .chunks_exact(4)
                        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])),
                );
                if !samples.is_empty() {
                    out.write(&samples)?;
                    written += samples.len() as u64;
                }
            }
            if !started {
                out.start()?;
                started = true;
                let _ = ready.send(Ok(()));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        Ok(())
    }
}
