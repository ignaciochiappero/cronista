//! Local pure-Rust speech-to-text backend powered by Telegram's TinyASR (INT4 Zipformer,
//! Apache-2.0, zero external runtime dependencies).
//!
//! Uses a single ~30.7 MiB `en-es-it-pt.tzf.gz` pack + Silero VAD (~1.85 MiB, run natively
//! without ONNX Runtime) + `tinylid` (~3.7 MiB spoken language identification).

use crate::downloads::RemoteFile;
use crate::engine::final_pass::{join_tokens, SpeechModel, TimestampedResult};
use crate::engine::stt::MIRROR_BASE;
use flate2::read::GzDecoder;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const TINYASR_HF_BASE: &str =
    "https://huggingface.co/TelegramMessenger/TinyASR/resolve/0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239/models";

/// Pinned SHA-256 verified files for TinyASR (`en-es-it-pt` + Silero VAD + `tinylid`, ~36.25 MiB total).
pub fn tinyasr_files() -> Vec<RemoteFile> {
    vec![
        RemoteFile::new(
            "en-es-it-pt.tzf.gz",
            format!("{MIRROR_BASE}/tinyasr-en-es-it-pt.tzf.gz"),
            32_201_841,
            "7f2dcfcf16abd076769291aff538afa48ae08697c1ec69b90c7b9896f28b2e20",
        )
        .with_fallbacks(vec![format!("{TINYASR_HF_BASE}/en-es-it-pt.tzf.gz")]),
        RemoteFile::new(
            "silero_vad.onnx.gz",
            format!("{MIRROR_BASE}/tinyasr-silero_vad.onnx.gz"),
            1_936_861,
            "4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13",
        )
        .with_fallbacks(vec![format!("{TINYASR_HF_BASE}/silero_vad.onnx.gz")]),
        RemoteFile::new(
            "tinylid.bin.gz",
            format!("{MIRROR_BASE}/tinyasr-tinylid.bin.gz"),
            3_877_996,
            "40237963d6012b31ac8a62a3efe887f0a1a1a07ed6dd99bf0b3e48b739029876",
        )
        .with_fallbacks(vec![format!("{TINYASR_HF_BASE}/tinylid.bin.gz")]),
    ]
}

fn verify_once(folder: &Path) -> Result<(), String> {
    static VERIFIED: OnceLock<Mutex<Vec<PathBuf>>> = OnceLock::new();
    let verified = VERIFIED.get_or_init(|| Mutex::new(Vec::new()));
    if verified.lock().unwrap().iter().any(|p| p == folder) {
        return Ok(());
    }
    crate::downloads::verify(folder, &tinyasr_files())?;
    verified.lock().unwrap().push(folder.to_path_buf());
    Ok(())
}

fn gunzip_file(path: &Path) -> Result<Vec<u8>, String> {
    let file = File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
    let mut dec = GzDecoder::new(file);
    let mut out = Vec::new();
    dec.read_to_end(&mut out)
        .map_err(|e| format!("gunzip {}: {e}", path.display()))?;
    Ok(out)
}

/// Pure-Rust TinyASR INT4 Zipformer recognizer + spoken language ID (`tinylid`).
pub struct TinyAsrModel {
    models: Mutex<tinyasr::Models>,
    lid: Mutex<Option<tinyasr::lid::Model>>,
    default_lang: Mutex<String>,
}

impl TinyAsrModel {
    pub fn load(folder: &Path, threads: usize, default_lang: &str) -> Result<Self, String> {
        let asr_path = folder.join("en-es-it-pt.tzf.gz");
        let vad_path = folder.join("silero_vad.onnx.gz");
        let lid_path = folder.join("tinylid.bin.gz");
        if !asr_path.is_file() || !vad_path.is_file() {
            return Err(format!("TinyASR model files missing in {}", folder.display()));
        }
        verify_once(folder)?;

        let asr_bytes = gunzip_file(&asr_path)?;
        let vad_bytes = gunzip_file(&vad_path)?;
        let mut models = tinyasr::Models::load(tinyasr::Files {
            asr: &asr_bytes,
            vad: &vad_bytes,
        })
        .map_err(|e| format!("TinyASR load failed: {e}"))?;
        models.set_threads(threads.max(1));

        let lid = if lid_path.is_file() {
            let lid_bytes = gunzip_file(&lid_path)?;
            let mut m = tinyasr::lid::Model::from_bytes(&lid_bytes)
                .map_err(|e| format!("TinyLID load failed: {e}"))?;
            let _ = m.set_vad(&vad_bytes);
            m.set_threads(threads.max(1));
            Some(m)
        } else {
            None
        };

        let fallback = if matches!(default_lang, "en" | "es" | "it" | "pt") {
            default_lang.to_string()
        } else {
            "es".to_string()
        };

        Ok(Self {
            models: Mutex::new(models),
            lid: Mutex::new(lid),
            default_lang: Mutex::new(fallback),
        })
    }

    pub fn set_default_lang(&self, lang: &str) {
        if matches!(lang, "en" | "es" | "it" | "pt") {
            *self.default_lang.lock().unwrap() = lang.to_string();
        }
    }

    /// Detects the spoken language among the languages supported by `en-es-it-pt`,
    /// falling back to `hint` or the user's configured default language on short/ambiguous clips.
    pub fn detect_lang(&self, audio: &[f32], hint: Option<&str>) -> String {
        let fallback = hint
            .filter(|l| matches!(*l, "en" | "es" | "it" | "pt"))
            .map(String::from)
            .unwrap_or_else(|| self.default_lang.lock().unwrap().clone());

        // Short clips (< ~0.9s) lack enough phonetic evidence for reliable LID: trust UI language.
        if audio.len() < 14_400 {
            return fallback;
        }
        let lid_guard = self.lid.lock().unwrap();
        let Some(lid) = lid_guard.as_ref() else {
            return fallback;
        };
        if let Some((detected, prob)) = lid.detect(audio, &["es", "en", "pt", "it"]) {
            if prob >= 0.55 {
                return detected;
            }
        }
        fallback
    }

    fn decode_internal(
        &self,
        audio: &[f32],
        lang_hint: Option<&str>,
    ) -> Result<TimestampedResult, String> {
        if audio.is_empty() {
            return Ok(TimestampedResult::default());
        }
        let lang = self.detect_lang(audio, lang_hint);
        let models = self.models.lock().unwrap();
        let mut tr = tinyasr::Transcription::new(&models, &lang, tinyasr::DEFAULT_BEAM)?;
        tr.push(audio);
        tr.finish();

        let mut tokens: Vec<String> = Vec::new();
        let mut timestamps: Vec<f64> = Vec::new();
        for piece in tr {
            for word in piece {
                let text = word.text;
                if text.is_empty() {
                    continue;
                }
                let formatted = if word.join || tokens.is_empty() {
                    text
                } else {
                    format!(" {text}")
                };
                tokens.push(formatted);
                timestamps.push(word.start.max(0.0) as f64);
            }
        }
        Ok(TimestampedResult { tokens, timestamps })
    }

    pub fn recognize_with_lang(
        &self,
        audio: &[f32],
        lang_hint: Option<&str>,
    ) -> Result<String, String> {
        let res = self.decode_internal(audio, lang_hint)?;
        Ok(join_tokens(&res.tokens))
    }
}

impl SpeechModel for TinyAsrModel {
    fn recognize_text(&self, audio: &[f32], _sample_rate: usize) -> Result<String, String> {
        let res = self.decode_internal(audio, None)?;
        Ok(join_tokens(&res.tokens))
    }

    fn recognize_with_timestamps(
        &self,
        audio: &[f32],
        _sample_rate: usize,
    ) -> Result<TimestampedResult, String> {
        self.decode_internal(audio, None)
    }
}
