//! Persistent settings stored in `%LOCALAPPDATA%\Cronista\settings.json`.
//! Fully backward-compatible with Cronista 0.8.0's JSON schema, plus Rust-native
//! fields (`record_mode`, `live_transcription`, `model_idle_unload_secs`).

use crate::engine::voices::SOURCES;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

pub const THEMES: &[&str] = &[
    "system",
    "dark",
    "light",
    "mars_ops",
    "dither_ink",
    "riso_paper",
    "acid_plate",
    "concrete",
    "midnight",
    "contrast",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RecordMode {
    #[default]
    ScreenAndAudio,
    AudioOnly,
}

impl RecordMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            RecordMode::ScreenAndAudio => "screen",
            RecordMode::AudioOnly => "audio",
        }
    }

    pub fn from_str_opt(s: Option<&str>) -> Self {
        match s {
            Some("audio") | Some("audio_only") => RecordMode::AudioOnly,
            _ => RecordMode::ScreenAndAudio,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DictationMode {
    #[default]
    Toggle,
    PushToTalk,
}

impl DictationMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            DictationMode::Toggle => "toggle",
            DictationMode::PushToTalk => "push_to_talk",
        }
    }

    pub fn from_str_opt(s: Option<&str>) -> Self {
        match s {
            Some("push_to_talk") | Some("ptt") => DictationMode::PushToTalk,
            _ => DictationMode::Toggle,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DictationHotkey {
    #[default]
    CtrlAltSpace,
    CtrlShiftSpace,
    CtrlAltD,
    AltQ,
    F8,
    F9,
}

impl DictationHotkey {
    pub const ALL: &'static [DictationHotkey] = &[
        DictationHotkey::CtrlAltSpace,
        DictationHotkey::CtrlShiftSpace,
        DictationHotkey::CtrlAltD,
        DictationHotkey::AltQ,
        DictationHotkey::F8,
        DictationHotkey::F9,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            DictationHotkey::CtrlAltSpace => "ctrl_alt_space",
            DictationHotkey::CtrlShiftSpace => "ctrl_shift_space",
            DictationHotkey::CtrlAltD => "ctrl_alt_d",
            DictationHotkey::AltQ => "alt_q",
            DictationHotkey::F8 => "f8",
            DictationHotkey::F9 => "f9",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            DictationHotkey::CtrlAltSpace => "Ctrl + Alt + Space",
            DictationHotkey::CtrlShiftSpace => "Ctrl + Shift + Space",
            DictationHotkey::CtrlAltD => "Ctrl + Alt + D",
            DictationHotkey::AltQ => "Alt + Q",
            DictationHotkey::F8 => "F8",
            DictationHotkey::F9 => "F9",
        }
    }

    pub fn from_str_opt(s: Option<&str>) -> Self {
        match s {
            Some("ctrl_shift_space") => DictationHotkey::CtrlShiftSpace,
            Some("ctrl_alt_d") => DictationHotkey::CtrlAltD,
            Some("alt_q") => DictationHotkey::AltQ,
            Some("f8") => DictationHotkey::F8,
            Some("f9") => DictationHotkey::F9,
            _ => DictationHotkey::CtrlAltSpace,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AppSettings {
    pub microphone: Option<String>,
    pub quality: String,
    pub system_audio: bool,
    pub language: Option<String>,
    pub tour_seen: bool,
    pub labels: HashMap<String, String>,
    pub subtitles: bool,
    pub theme: String,
    pub transcription: String,
    pub record_mode: RecordMode,
    /// When false, skips live STT during recording and only transcribes in the final pass
    /// (near-zero CPU/RAM while recording!).
    pub live_transcription: bool,
    /// Seconds of idle time before unloading Parakeet from RAM (Kiri-style ~20MB idle footprint).
    pub model_idle_unload_secs: u64,
    /// Open the editor to choose parts before transcribing a dropped file.
    pub pick_parts: bool,
    /// Enable system-wide voice dictation into any focused app/terminal.
    pub dictation_enabled: bool,
    /// Toggle (press to start/stop) or Push-to-talk (hold key and release).
    pub dictation_mode: DictationMode,
    /// Global shortcut registered via Win32 RegisterHotKey.
    pub dictation_hotkey: DictationHotkey,
    /// Hide to the Windows system tray when closing the main window so dictation stays ready.
    pub close_to_tray: bool,
    /// Whether the user has already seen the animated first-run dictation walkthrough.
    pub dictation_intro_seen: bool,
    /// Save dictated prompts into a dedicated session entry in the History library.
    pub dictation_save_session: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            microphone: None,
            quality: "balanced".to_string(),
            system_audio: true,
            language: None,
            tour_seen: false,
            labels: HashMap::new(),
            subtitles: false,
            theme: "system".to_string(),
            transcription: "fast".to_string(),
            record_mode: RecordMode::ScreenAndAudio,
            live_transcription: true,
            pick_parts: false,
            model_idle_unload_secs: 60,
            dictation_enabled: true,
            dictation_mode: DictationMode::Toggle,
            dictation_hotkey: DictationHotkey::CtrlAltSpace,
            close_to_tray: true,
            dictation_intro_seen: false,
            dictation_save_session: true,
        }
    }
}

pub fn clean_labels(raw: &HashMap<String, String>) -> HashMap<String, String> {
    let mut clean = HashMap::new();
    for &source in SOURCES {
        if let Some(val) = raw.get(source) {
            let trimmed: String = val.split_whitespace().collect::<Vec<_>>().join(" ");
            let truncated: String = trimmed.chars().take(40).collect();
            if !truncated.is_empty() {
                clean.insert(source.to_string(), truncated);
            }
        }
    }
    clean
}

pub fn load_raw(path: &Path) -> Map<String, Value> {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

pub fn load_settings(path: &Path) -> AppSettings {
    let raw = load_raw(path);
    let mut s = AppSettings::default();

    s.microphone = raw
        .get("microphone")
        .and_then(|v| v.as_str())
        .map(|v| v.to_string());
    if let Some(q) = raw.get("quality").and_then(|v| v.as_str()) {
        if matches!(q, "best" | "balanced" | "smallest") {
            s.quality = q.to_string();
        }
    }
    if let Some(sa) = raw.get("system_audio").and_then(|v| v.as_bool()) {
        s.system_audio = sa;
    }
    if let Some(lang) = raw.get("language").and_then(|v| v.as_str()) {
        if matches!(lang, "en" | "es") {
            s.language = Some(lang.to_string());
        }
    }
    if let Some(ts) = raw.get("tour_seen").and_then(|v| v.as_bool()) {
        s.tour_seen = ts;
    }
    if let Some(obj) = raw.get("labels").and_then(|v| v.as_object()) {
        let mut map = HashMap::new();
        for (k, v) in obj {
            if let Some(val) = v.as_str() {
                map.insert(k.clone(), val.to_string());
            }
        }
        s.labels = clean_labels(&map);
    }
    if let Some(sub) = raw.get("subtitles").and_then(|v| v.as_bool()) {
        s.subtitles = sub;
    }
    if let Some(theme) = raw.get("theme").and_then(|v| v.as_str()) {
        if THEMES.contains(&theme) {
            s.theme = theme.to_string();
        }
    }
    if let Some(tr) = raw.get("transcription").and_then(|v| v.as_str()) {
        if matches!(tr, "fast" | "standard" | "high") {
            s.transcription = tr.to_string();
        }
    }
    s.record_mode = RecordMode::from_str_opt(raw.get("record_mode").and_then(|v| v.as_str()));
    if let Some(pick) = raw.get("pick_parts").and_then(|v| v.as_bool()) {
        s.pick_parts = pick;
    }
    if let Some(live) = raw.get("live_transcription").and_then(|v| v.as_bool()) {
        s.live_transcription = live;
    }
    if let Some(secs) = raw.get("model_idle_unload_secs").and_then(|v| v.as_u64()) {
        s.model_idle_unload_secs = secs;
    }
    if let Some(de) = raw.get("dictation_enabled").and_then(|v| v.as_bool()) {
        s.dictation_enabled = de;
    }
    s.dictation_mode =
        DictationMode::from_str_opt(raw.get("dictation_mode").and_then(|v| v.as_str()));
    s.dictation_hotkey =
        DictationHotkey::from_str_opt(raw.get("dictation_hotkey").and_then(|v| v.as_str()));
    if let Some(ct) = raw.get("close_to_tray").and_then(|v| v.as_bool()) {
        s.close_to_tray = ct;
    }
    if let Some(di) = raw.get("dictation_intro_seen").and_then(|v| v.as_bool()) {
        s.dictation_intro_seen = di;
    }
    if let Some(ds) = raw.get("dictation_save_session").and_then(|v| v.as_bool()) {
        s.dictation_save_session = ds;
    }
    s
}

pub fn save_settings_patch(path: &Path, patch: Map<String, Value>) -> std::io::Result<()> {
    let mut merged = load_raw(path);
    for (k, v) in patch {
        merged.insert(k, v);
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string(&Value::Object(merged))
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
    // Atomic write via sibling temp file so a crash mid-write cannot corrupt settings.json.
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, &text)?;
    if fs::rename(&tmp, path).is_err() {
        fs::write(path, &text)?;
        let _ = fs::remove_file(&tmp);
    }
    Ok(())
}
