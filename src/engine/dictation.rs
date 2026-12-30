//! System-wide offline voice dictation ("voice typing") into any focused window,
//! terminal, or IDE, plus the native Windows system tray icon and non-activating
//! floating pill HUD.
//!
//! Security & audit properties:
//! - Uses OS-managed `RegisterHotKey` (`MOD_NOREPEAT`) — **never** installs a global
//!   `WH_KEYBOARD_LL` keyboard hook / keylogger.
//! - Runs 100% offline using the local SHA-256-verified Parakeet model via `LazyModelManager`.
//! - Strips newlines (`\r`, `\n`), tabs, and all control characters before `SendInput`
//!   (`KEYEVENTF_UNICODE`) so voice input never accidentally presses Enter or executes
//!   an unreviewed command in a terminal.
//! - The floating HUD uses `WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW` and
//!   `ShowWindow(SW_SHOWNOACTIVATE)` so keyboard focus stays strictly inside the user's
//!   terminal or IDE.

use crate::engine::canary_pass::CanaryRecognizer;
use crate::engine::final_pass::{find_quiet_cut, join_tokens, SpeechModel};
use crate::engine::stt::{canary_files, CanaryModel, LazyModelManager};
use crate::engine::transcript::tidy_text;
use crate::paths::canary_model_dir;
use crate::settings::{DictationHotkey, DictationMode};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Transcribes 16 kHz mono f32 audio of arbitrary length (chunking cleanly on quiet cuts
/// for utterances longer than 25 seconds) and returns the joined text.
fn transcribe_samples(model: &dyn SpeechModel, samples: &[f32]) -> Result<String, String> {
    const CHUNK_TARGET: usize = 16_000 * 25;
    if samples.len() <= CHUNK_TARGET {
        let res = model.recognize_with_timestamps(samples, 16_000)?;
        return Ok(join_tokens(&res.tokens));
    }
    let mut parts = Vec::new();
    let mut offset = 0usize;
    while offset < samples.len() {
        let remaining = samples.len() - offset;
        let cut = if remaining <= CHUNK_TARGET {
            samples.len()
        } else {
            let win_end = (offset + CHUNK_TARGET + 16_000 * 3).min(samples.len());
            let rel = find_quiet_cut(&samples[offset..win_end], CHUNK_TARGET, 16_000 * 3, 320);
            (offset + rel).max(offset + 16_000).min(samples.len())
        };
        let res = model.recognize_with_timestamps(&samples[offset..cut], 16_000)?;
        let txt = join_tokens(&res.tokens);
        if !txt.trim().is_empty() {
            parts.push(txt);
        }
        offset = cut;
    }
    Ok(parts.join(" "))
}
const MAX_DICTATION_SAMPLES: usize = 16_000 * 120;
const MIN_DICTATION_SAMPLES: usize = 16_000 / 5; // 200 ms

/// Sanitizes transcribed speech before injecting it into an arbitrary focused window
/// or terminal: tidies spacing/punctuation, replaces line breaks and tabs with spaces,
/// strips all control characters (preventing unintended Enter/Ctrl sequences in shells),
/// and collapses whitespace.
pub fn sanitize_dictation_text(raw: &str) -> String {
    let tidied = tidy_text(raw);
    let mut out = String::with_capacity(tidied.len());
    let mut prev_space = true;
    for ch in tidied.chars() {
        if ch == '\r' || ch == '\n' || ch == '\t' || ch == '\u{2028}' || ch == '\u{2029}' {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
            continue;
        }
        if ch.is_control() {
            continue;
        }
        if ch.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    out.trim().to_string()
}

/// Configuration snapshot synced from `AppController` / `CronistaApp` into the
/// dictation host thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DictationConfig {
    pub enabled: bool,
    pub mode: DictationMode,
    pub hotkey: DictationHotkey,
    pub microphone_id: Option<String>,
    pub lang_es: bool,
}

impl Default for DictationConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            mode: DictationMode::Toggle,
            hotkey: DictationHotkey::CtrlAltSpace,
            microphone_id: None,
            lang_es: false,
        }
    }
}

/// Visual state rendered by the floating non-activating HUD pill.
#[derive(Debug, Clone, PartialEq)]
pub enum HudPhase {
    Hidden,
    Idle,
    LoadingModel,
    Listening,
    Transcribing,
    Done(String),
    Error(String),
}

/// Events emitted by the dictation & system-tray host back to the UI/controller.
#[derive(Debug, Clone)]
pub enum DictationEvent {
    ShowMainWindow,
    QuitApp,
    HotkeyStatus { ok: bool, label: String },
    /// Global shortcuts cannot be registered at all (Linux without an X server, such as a
    /// pure Wayland session). Only the Linux host emits it.
    #[cfg_attr(windows, allow(dead_code))]
    HotkeyUnavailable,
    ActiveChanged(bool),
    Transcribed(String),
    Error(String),
}

/// RAII lease on `LazyModelManager` so `release_parakeet` always runs even on early exit.
struct ModelLease {
    mgr: Arc<LazyModelManager>,
    model: Arc<dyn SpeechModel>,
}

impl Drop for ModelLease {
    fn drop(&mut self) {
        self.mgr.release_parakeet();
    }
}

/// Peak amplitude below which a capture is treated as silence.
const SPEECH_PEAK_THRESHOLD: f32 = 0.004;
/// Longest padded utterance sent to Canary (24 s); longer ones go to Parakeet.
const CANARY_MAX_SAMPLES: usize = 16_000 * 24;

/// True when `samples` (16 kHz mono) are long and loud enough to be worth transcribing.
fn has_speech(samples: &[f32]) -> bool {
    let peak = samples.iter().fold(0.0f32, |acc, &x| acc.max(x.abs()));
    samples.len() >= MIN_DICTATION_SAMPLES && peak >= SPEECH_PEAK_THRESHOLD
}

/// Canary is used for the final pass only when it is installed and the utterance is short
/// enough for its language-locked decoder.
fn prefers_canary(canary_installed: bool, padded_len: usize) -> bool {
    canary_installed && padded_len <= CANARY_MAX_SAMPLES
}

/// Clean final pass over a full utterance, shared by every dictation host.
/// If Canary 1B v2 is installed, it is preferred for utterances <= 24 s with an explicit
/// `<|es|>` / `<|en|>` language lock so Spanish never drifts into English; Parakeet is the
/// fallback. Consumes `lease` so Parakeet is released before Canary loads.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
fn final_pass(lease: ModelLease, padded: &[f32], lang_es: bool) -> Result<String, String> {
    let want_canary = lease.mgr.preferred_tier() == "high";
    let canary_installed =
        want_canary && crate::downloads::missing(&canary_model_dir(), &canary_files()).is_empty();
    if prefers_canary(canary_installed, padded.len()) {
        let mgr = Arc::clone(&lease.mgr);
        drop(lease);
        let lang_code = if lang_es { "es" } else { "en" };
        match CanaryModel::load(&canary_model_dir(), 4)
            .and_then(|c| c.recognize_lang(padded, 16_000, lang_code))
        {
            Ok(t) => Ok(t),
            Err(_) => match mgr.acquire_parakeet() {
                Ok(m) => {
                    let res = transcribe_samples(m.as_ref(), padded);
                    mgr.release_parakeet();
                    res
                }
                Err(e) => Err(e),
            },
        }
    } else {
        let res = transcribe_samples(lease.model.as_ref(), padded);
        drop(lease);
        res
    }
}

/// Removes microphone DC offset and adds 320 ms of clean silence padding before and after
/// the utterance so Parakeet/Canary mel normalization and language detection stay accurate
/// even on short 1–3 s Spanish phrases.
pub fn prepare_stt_audio(samples: &[f32]) -> Vec<f32> {
    if samples.is_empty() {
        return Vec::new();
    }
    let pad = 16_000 * 32 / 100; // 320 ms = 5,120 samples
    let mean = samples.iter().copied().sum::<f32>() / samples.len() as f32;
    let mut out = Vec::with_capacity(samples.len() + pad * 2);
    out.resize(pad, 0.0);
    for &s in samples {
        out.push((s - mean).clamp(-1.0, 1.0));
    }
    out.resize(out.len() + pad, 0.0);
    out
}

/// Downsamples interleaved multi-channel PCM (e.g. 48 kHz mono/stereo) to 16 kHz mono f32
/// using a 15-tap Hamming-windowed sinc low-pass anti-aliasing filter (cutoff ~7.2 kHz).
pub fn downsample_to_16k_mono(samples: &[f32], src_rate: u32, channels: usize) -> Vec<f32> {
    if samples.is_empty() || channels == 0 || src_rate == 0 {
        return Vec::new();
    }
    let frames = samples.len() / channels;
    if frames == 0 {
        return Vec::new();
    }
    let mono: Vec<f32> = if channels == 1 {
        samples[..frames].to_vec()
    } else {
        (0..frames)
            .map(|i| {
                let mut sum = 0.0f32;
                for c in 0..channels {
                    sum += samples[i * channels + c];
                }
                sum / channels as f32
            })
            .collect()
    };
    if src_rate == 16_000 {
        return mono;
    }

    // 15-tap symmetric low-pass FIR kernel for 48 kHz -> 16 kHz decimation (fc = 7.2 kHz / 48 kHz = 0.15)
    if src_rate == 48_000 {
        const HALF: isize = 7;
        const KERNEL: [f32; 15] = [
            -0.004_904, -0.011_668, 0.000_000, 0.036_707, 0.088_903, 0.140_261, 0.175_718,
            0.189_966, 0.175_718, 0.140_261, 0.088_903, 0.036_707, 0.000_000, -0.011_668,
            -0.004_904,
        ];
        const INV_SUM: f32 = 1.0 / (
            -0.004_904 * 2.0
            - 0.011_668 * 2.0
            + 0.036_707 * 2.0
            + 0.088_903 * 2.0
            + 0.140_261 * 2.0
            + 0.175_718 * 2.0
            + 0.189_966
        );
        let out_len = mono.len() / 3;
        let mut out = Vec::with_capacity(out_len);
        let len_i = mono.len() as isize;
        for i in 0..out_len {
            let center = (i * 3) as isize;
            let mut acc = 0.0f32;
            for (k, &w) in KERNEL.iter().enumerate() {
                let idx = (center + k as isize - HALF).clamp(0, len_i - 1) as usize;
                acc += mono[idx] * w;
            }
            out.push(acc * INV_SUM);
        }
        return out;
    }

    let ratio = src_rate as f64 / 16_000.0;
    let out_len = ((mono.len() as f64) / ratio).floor() as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let pos = i as f64 * ratio;
        let idx = pos as usize;
        let frac = (pos - idx as f64) as f32;
        let a = mono[idx];
        let b = mono.get(idx + 1).copied().unwrap_or(a);
        out.push(a + (b - a) * frac);
    }
    out
}

#[cfg(windows)]
mod win_impl {
    use super::*;
    use crate::engine::dictation_hud::render::{
        hit_test, surface_size, update_layered_hud, HoverZone, HudRenderInput, SHADOW_PAD,
        SURF_ACTIVE_H, SURF_ACTIVE_W, SURF_IDLE_H, SURF_IDLE_W,
    };
    use crate::engine::recorders::pick_microphone;
    use crate::engine::wasapi::{capture_devices, device_enumerator, ComGuard, WasapiStream};
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::sync::atomic::AtomicIsize;
    use std::thread;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, RegisterHotKey, ReleaseCapture, SendInput, SetCapture, TrackMouseEvent,
        UnregisterHotKey, HOT_KEY_MODIFIERS, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
        KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT,
        TME_LEAVE, TRACKMOUSEEVENT, VIRTUAL_KEY, VK_CONTROL, VK_ESCAPE, VK_F8, VK_F9, VK_LWIN,
        VK_MENU, VK_RWIN, VK_SHIFT, VK_SPACE,
    };
    use windows::Win32::UI::Shell::{
        Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
        NOTIFYICONDATAW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
        DispatchMessageW, GetCursorPos, GetForegroundWindow, GetMessageW, GetWindowRect, KillTimer,
        LoadCursorW, LoadIconW, PostMessageW, PostQuitMessage, RegisterClassW, SetForegroundWindow,
        SetTimer, SetWindowPos, ShowWindow, TrackPopupMenu, TranslateMessage, CREATESTRUCTW,
        CW_USEDEFAULT, GWLP_USERDATA, HICON, HWND_TOPMOST, IDC_HAND, IDI_APPLICATION,
        MA_NOACTIVATE, MF_SEPARATOR, MF_STRING, MSG, SWP_NOACTIVATE, SWP_NOSIZE, SWP_SHOWWINDOW,
        SW_HIDE, SW_SHOWNOACTIVATE, TPM_BOTTOMALIGN, TPM_LEFTALIGN, WM_COMMAND, WM_CREATE,
        WM_DESTROY, WM_HOTKEY, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE,
        WM_MOUSEMOVE, WM_RBUTTONUP, WM_TIMER, WM_USER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW, SetWindowLongPtrW};

    const WM_MOUSELEAVE: u32 = 0x02A3;

    const HOTKEY_ID_MAIN: i32 = 1;
    const HOTKEY_ID_CANCEL: i32 = 2;

    const TIMER_PTT_RELEASE: usize = 10;
    const TIMER_HUD_ANIM: usize = 11;
    const TIMER_HUD_AUTOHIDE: usize = 12;

    const WM_TRAYICON: u32 = WM_USER + 101;
    const WM_APP_RECONFIG: u32 = WM_USER + 102;
    const WM_APP_HUD_UPDATE: u32 = WM_USER + 103;
    const WM_APP_SHUTDOWN: u32 = WM_USER + 104;
    const WM_APP_TRIGGER: u32 = WM_USER + 105;

    const MENU_SHOW: usize = 1001;
    const MENU_DICTATE: usize = 1002;
    const MENU_TOGGLE_FLOAT: usize = 1003;
    const MENU_QUIT: usize = 1004;

    fn wide_null(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
    }

    fn hotkey_spec(hk: DictationHotkey) -> (HOT_KEY_MODIFIERS, u32) {
        match hk {
            DictationHotkey::CtrlAltSpace => {
                (MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, VK_SPACE.0 as u32)
            }
            DictationHotkey::CtrlShiftSpace => {
                (MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT, VK_SPACE.0 as u32)
            }
            DictationHotkey::CtrlAltD => (MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, b'D' as u32),
            DictationHotkey::AltQ => (MOD_ALT | MOD_NOREPEAT, b'Q' as u32),
            DictationHotkey::F8 => (MOD_NOREPEAT, VK_F8.0 as u32),
            DictationHotkey::F9 => (MOD_NOREPEAT, VK_F9.0 as u32),
        }
    }

    fn key_is_down(vk: i32) -> bool {
        unsafe { (GetAsyncKeyState(vk) as u16 & 0x8000) != 0 }
    }

    /// Waits briefly until the user has released modifier keys (Ctrl/Alt/Shift/Win) so
    /// `SendInput` Unicode characters aren't swallowed or misinterpreted as shortcuts.
    fn wait_for_modifiers_release() {
        let deadline = Instant::now() + Duration::from_millis(450);
        let mods = [
            VK_CONTROL.0 as i32,
            VK_MENU.0 as i32,
            VK_SHIFT.0 as i32,
            VK_LWIN.0 as i32,
            VK_RWIN.0 as i32,
        ];
        while Instant::now() < deadline {
            if !mods.iter().any(|&vk| key_is_down(vk)) {
                break;
            }
            thread::sleep(Duration::from_millis(15));
        }
        // Small settle pause after modifier release for terminal ConPTY / Electron apps.
        thread::sleep(Duration::from_millis(20));
    }

    /// Injects sanitized Unicode text directly into the active window/terminal via Win32
    /// `SendInput` (`KEYEVENTF_UNICODE`) in small batches so terminals never drop characters.
    pub fn inject_text(text: &str) -> Result<(), String> {
        let clean = sanitize_dictation_text(text);
        if clean.is_empty() {
            return Ok(());
        }
        wait_for_modifiers_release();

        let units: Vec<u16> = clean.encode_utf16().collect();
        for chunk in units.chunks(20) {
            let mut inputs: Vec<INPUT> = Vec::with_capacity(chunk.len() * 2);
            for &u in chunk {
                inputs.push(INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: VIRTUAL_KEY(0),
                            wScan: u,
                            dwFlags: KEYEVENTF_UNICODE,
                            time: 0,
                            dwExtraInfo: 0,
                        },
                    },
                });
                inputs.push(INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: VIRTUAL_KEY(0),
                            wScan: u,
                            dwFlags: KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
                            time: 0,
                            dwExtraInfo: 0,
                        },
                    },
                });
            }
            let sent = unsafe {
                SendInput(&inputs, std::mem::size_of::<INPUT>() as i32)
            };
            if sent == 0 {
                return Err(
                    "Windows blocked text injection (the target window may be running as Administrator)"
                        .to_string(),
                );
            }
            if units.len() > 20 {
                thread::sleep(Duration::from_millis(2));
            }
        }
        Ok(())
    }

    struct HudState {
        phase: HudPhase,
        pinned: bool,
        preview: String,
        level: f32,
        bars: [f32; 7],
        tick: u32,
        hotkey_label: String,
        lang_es: bool,
        push_to_talk: bool,
        hover: HoverZone,
        tracking_leave: bool,
        /// Optional user-dragged anchor: (center_x, bottom_y) in screen coordinates.
        anchor: Option<(i32, i32)>,
        /// Active mouse drag state inside the non-activating pill.
        drag_down: bool,
        drag_moved: bool,
        drag_start_cursor: (i32, i32),
        drag_start_win: (i32, i32),
        cur_size: (i32, i32),
        theme_id: String,
        system_dark: bool,
    }

    impl Default for HudState {
        fn default() -> Self {
            Self {
                phase: HudPhase::Hidden,
                pinned: false,
                preview: String::new(),
                level: 0.0,
                bars: [0.15; 7],
                tick: 0,
                hotkey_label: DictationHotkey::CtrlAltSpace.label().to_string(),
                lang_es: false,
                push_to_talk: false,
                hover: HoverZone::None,
                tracking_leave: false,
                anchor: None,
                drag_down: false,
                drag_moved: false,
                drag_start_cursor: (0, 0),
                drag_start_win: (0, 0),
                cur_size: (SURF_IDLE_W, SURF_IDLE_H),
                theme_id: "dark".to_string(),
                system_dark: true,
            }
        }
    }

    struct ActiveCapture {
        stop: Arc<AtomicBool>,
        cancel: Arc<AtomicBool>,
    }

    struct Shared {
        config: Mutex<DictationConfig>,
        hud: Mutex<HudState>,
        active: Mutex<Option<ActiveCapture>>,
        model_mgr: Arc<LazyModelManager>,
        can_dictate: Arc<dyn Fn() -> bool + Send + Sync>,
        on_event: Arc<dyn Fn(DictationEvent) + Send + Sync>,
        host_hwnd: AtomicIsize,
        hud_hwnd: AtomicIsize,
    }

    impl Shared {
        fn notify_hud(&self) {
            let h = self.host_hwnd.load(Ordering::SeqCst);
            if h != 0 {
                unsafe {
                    let _ = PostMessageW(HWND(h as *mut _), WM_APP_HUD_UPDATE, WPARAM(0), LPARAM(0));
                }
            }
        }

        fn set_hud(&self, phase: HudPhase, preview: Option<String>) {
            {
                let mut hud = self.hud.lock().unwrap();
                hud.phase = phase;
                if let Some(p) = preview {
                    hud.preview = p;
                }
            }
            self.notify_hud();
        }
    }

    fn load_tray_icon(hinst: HINSTANCE) -> HICON {
        unsafe {
            // Win32 MAKEINTRESOURCEW(1): matches `1 ICON` embedded by build.rs.
            #[allow(clippy::manual_dangling_ptr)]
            let res_id = PCWSTR(1usize as *const u16);
            if let Ok(ic) = LoadIconW(hinst, res_id) {
                if !ic.0.is_null() {
                    return ic;
                }
            }
            LoadIconW(None, IDI_APPLICATION).unwrap_or_default()
        }
    }

    unsafe fn add_or_update_tray(hwnd: HWND, hinst: HINSTANCE, tip: &str, add: bool) {
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: WM_TRAYICON,
            hIcon: load_tray_icon(hinst),
            ..Default::default()
        };
        let wide: Vec<u16> = tip.encode_utf16().take(127).collect();
        for (dst, &src) in nid.szTip.iter_mut().zip(wide.iter()) {
            *dst = src;
        }
        let _ = Shell_NotifyIconW(if add { NIM_ADD } else { NIM_MODIFY }, &nid);
    }

    unsafe fn remove_tray(hwnd: HWND) {
        let nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            ..Default::default()
        };
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
    }

    unsafe fn show_tray_menu(hwnd: HWND, shared: &Shared) {
        let cfg = shared.config.lock().unwrap().clone();
        let active = shared.active.lock().unwrap().is_some();
        let Ok(menu) = CreatePopupMenu() else {
            return;
        };

        let open_txt = if cfg.lang_es {
            "Abrir Cronista"
        } else {
            "Open Cronista"
        };
        let dictate_txt = if active {
            if cfg.lang_es {
                "Detener dictado".to_string()
            } else {
                "Stop dictation".to_string()
            }
        } else if cfg.lang_es {
            format!("Dictar ahora ({})", cfg.hotkey.label())
        } else {
            format!("Dictate now ({})", cfg.hotkey.label())
        };
        let float_txt = {
            let pinned = shared.hud.lock().unwrap().pinned;
            if cfg.lang_es {
                if pinned {
                    "Ocultar ventana flotante"
                } else {
                    "Mostrar ventana flotante"
                }
            } else if pinned {
                "Hide floating pill"
            } else {
                "Show floating pill"
            }
        };
        let quit_txt = if cfg.lang_es {
            "Salir de Cronista"
        } else {
            "Quit Cronista"
        };

        let w_open = wide_null(open_txt);
        let w_dict = wide_null(&dictate_txt);
        let w_float = wide_null(float_txt);
        let w_quit = wide_null(quit_txt);

        let _ = AppendMenuW(menu, MF_STRING, MENU_SHOW, PCWSTR(w_open.as_ptr()));
        let _ = AppendMenuW(menu, MF_STRING, MENU_DICTATE, PCWSTR(w_dict.as_ptr()));
        let _ = AppendMenuW(menu, MF_STRING, MENU_TOGGLE_FLOAT, PCWSTR(w_float.as_ptr()));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, MENU_QUIT, PCWSTR(w_quit.as_ptr()));

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let _ = TrackPopupMenu(menu, TPM_LEFTALIGN | TPM_BOTTOMALIGN, pt.x, pt.y, 0, hwnd, None);
        let _ = DestroyMenu(menu);
    }

    unsafe fn register_configured_hotkey(hwnd: HWND, shared: &Shared) {
        let _ = UnregisterHotKey(hwnd, HOTKEY_ID_MAIN);
        let cfg = shared.config.lock().unwrap().clone();
        {
            let mut hud = shared.hud.lock().unwrap();
            hud.hotkey_label = cfg.hotkey.label().to_string();
            hud.lang_es = cfg.lang_es;
            hud.push_to_talk = cfg.mode == DictationMode::PushToTalk;
        }
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let tip = if cfg.enabled {
            if cfg.lang_es {
                format!("Cronista · Dictado ({})", cfg.hotkey.label())
            } else {
                format!("Cronista · Voice typing ({})", cfg.hotkey.label())
            }
        } else {
            "Cronista".to_string()
        };
        add_or_update_tray(hwnd, HINSTANCE(hinst.0), &tip, false);

        if !cfg.enabled {
            (shared.on_event)(DictationEvent::HotkeyStatus {
                ok: true,
                label: cfg.hotkey.label().to_string(),
            });
            return;
        }
        let (mods, vk) = hotkey_spec(cfg.hotkey);
        let ok = RegisterHotKey(hwnd, HOTKEY_ID_MAIN, mods, vk).is_ok();
        (shared.on_event)(DictationEvent::HotkeyStatus {
            ok,
            label: cfg.hotkey.label().to_string(),
        });
    }

    unsafe fn refresh_layered_hud(hud_hwnd: HWND, pos: Option<(i32, i32)>, shared: &Shared) {
        let (phase, preview, level, bars, tick, hotkey_label, lang_es, push_to_talk, hover, theme_id, system_dark) = {
            let h = shared.hud.lock().unwrap();
            (
                h.phase.clone(),
                h.preview.clone(),
                h.level,
                h.bars,
                h.tick,
                h.hotkey_label.clone(),
                h.lang_es,
                h.push_to_talk,
                h.hover,
                h.theme_id.clone(),
                h.system_dark,
            )
        };
        let inp = HudRenderInput {
            phase: &phase,
            preview: &preview,
            level,
            bars,
            tick,
            hotkey_label: &hotkey_label,
            lang_es,
            push_to_talk,
            hover,
            theme_id: &theme_id,
            system_dark,
        };
        update_layered_hud(hud_hwnd, pos, &inp);
    }

    unsafe fn position_and_show_hud(hud_hwnd: HWND, shared: &Shared, compact: bool) {
        let (w, h) = surface_size(compact);
        let fg = GetForegroundWindow();
        let mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let work = if GetMonitorInfoW(mon, &mut mi).as_bool() {
            mi.rcWork
        } else {
            RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1040,
            }
        };
        let (x, y) = {
            let mut st = shared.hud.lock().unwrap();
            st.cur_size = (w, h);
            if let Some((cx, bottom_y)) = st.anchor {
                let mut nx = cx - w / 2;
                let mut ny = bottom_y - h;
                nx = nx.clamp(
                    work.left + 4 - SHADOW_PAD,
                    (work.right - w - 4 + SHADOW_PAD).max(work.left + 4 - SHADOW_PAD),
                );
                ny = ny.clamp(
                    work.top + 4 - SHADOW_PAD,
                    (work.bottom - h - 4 + SHADOW_PAD).max(work.top + 4 - SHADOW_PAD),
                );
                (nx, ny)
            } else {
                let nx = work.left + ((work.right - work.left) - w) / 2;
                let ny = work.bottom - h - 18 + SHADOW_PAD;
                (nx, ny)
            }
        };
        refresh_layered_hud(hud_hwnd, Some((x, y)), shared);
        let _ = SetWindowPos(
            hud_hwnd,
            HWND_TOPMOST,
            x,
            y,
            w,
            h,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        let _ = ShowWindow(hud_hwnd, SW_SHOWNOACTIVATE);
    }

    fn start_dictation_worker(shared: Arc<Shared>, host_hwnd_raw: isize) {
        let cfg = shared.config.lock().unwrap().clone();
        if !(shared.can_dictate)() {
            finish_cleanup(&shared, host_hwnd_raw);
            let msg = if cfg.lang_es {
                "Detené la grabación antes de dictar".to_string()
            } else {
                "Stop recording before dictating".to_string()
            };
            shared.set_hud(HudPhase::Error(msg), Some(String::new()));
            return;
        }
        if !shared.model_mgr.is_model_present_on_disk() {
            finish_cleanup(&shared, host_hwnd_raw);
            let msg = if cfg.lang_es {
                "Descargá el modelo en Cronista primero".to_string()
            } else {
                "Download the speech model in Cronista first".to_string()
            };
            shared.set_hud(HudPhase::Error(msg.clone()), Some(String::new()));
            (shared.on_event)(DictationEvent::Error(msg));
            return;
        }

        let stop = Arc::new(AtomicBool::new(false));
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut active = shared.active.lock().unwrap();
            if active.is_some() {
                return;
            }
            *active = Some(ActiveCapture {
                stop: Arc::clone(&stop),
                cancel: Arc::clone(&cancel),
            });
        }
        (shared.on_event)(DictationEvent::ActiveChanged(true));

        let initial_phase = if shared.model_mgr.is_loaded_in_ram() {
            HudPhase::Listening
        } else {
            HudPhase::LoadingModel
        };
        shared.set_hud(initial_phase, Some(String::new()));

        thread::spawn(move || {
            run_dictation_session(shared, stop, cancel, cfg, host_hwnd_raw);
        });
    }

    fn stop_active_dictation(shared: &Shared, cancelled: bool) {
        let active = shared.active.lock().unwrap();
        if let Some(cap) = active.as_ref() {
            if cancelled {
                cap.cancel.store(true, Ordering::SeqCst);
            }
            cap.stop.store(true, Ordering::SeqCst);
        }
    }

    fn run_dictation_session(
        shared: Arc<Shared>,
        stop: Arc<AtomicBool>,
        cancel: Arc<AtomicBool>,
        cfg: DictationConfig,
        host_hwnd_raw: isize,
    ) {
        // 1. Acquire Parakeet FIRST before opening the microphone, so the user gets an
        //    unmistakable "Loading model -> Ready, speak now" transition and never speaks
        //    into a model that is still waking up.
        let lease = match shared.model_mgr.acquire_parakeet() {
            Ok(model) => ModelLease {
                mgr: Arc::clone(&shared.model_mgr),
                model,
            },
            Err(e) => {
                finish_cleanup(&shared, host_hwnd_raw);
                shared.set_hud(HudPhase::Error(e.clone()), Some(String::new()));
                (shared.on_event)(DictationEvent::Error(e));
                return;
            }
        };

        // If user cancelled or stopped while the model was still loading, exit cleanly.
        if cancel.load(Ordering::SeqCst) || stop.load(Ordering::Relaxed) {
            drop(lease);
            finish_cleanup(&shared, host_hwnd_raw);
            let next_phase = if shared.hud.lock().unwrap().pinned {
                HudPhase::Idle
            } else {
                HudPhase::Hidden
            };
            shared.set_hud(next_phase, Some(String::new()));
            return;
        }

        // 2. Model is loaded and ready — now open WASAPI microphone capture and switch HUD
        //    immediately to the active Listening state ("Speak now").
        let samples_buf: Arc<Mutex<Vec<f32>>> = Arc::new(Mutex::new(Vec::with_capacity(16_000 * 10)));
        let cap_error: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let cap_ready = Arc::new(AtomicBool::new(false));

        let cap_stop = Arc::clone(&stop);
        let cap_samples = Arc::clone(&samples_buf);
        let cap_err_clone = Arc::clone(&cap_error);
        let cap_ready_clone = Arc::clone(&cap_ready);
        let cap_shared = Arc::clone(&shared);
        let wanted_mic = cfg.microphone_id.clone();

        let cap_handle = thread::spawn(move || {
            let _com = ComGuard::init();
            let enumerator = match device_enumerator() {
                Ok(e) => e,
                Err(e) => {
                    *cap_err_clone.lock().unwrap() = Some(e);
                    cap_ready_clone.store(true, Ordering::SeqCst);
                    return;
                }
            };
            let (devices, default_id) = match capture_devices() {
                Ok(v) => v,
                Err(e) => {
                    *cap_err_clone.lock().unwrap() = Some(e);
                    cap_ready_clone.store(true, Ordering::SeqCst);
                    return;
                }
            };
            let Some(mic) = pick_microphone(&devices, wanted_mic.as_deref(), default_id.as_deref())
            else {
                *cap_err_clone.lock().unwrap() = Some(if cfg.lang_es {
                    "No se encontró micrófono activo".to_string()
                } else {
                    "No active microphone found".to_string()
                });
                cap_ready_clone.store(true, Ordering::SeqCst);
                return;
            };

            // Open at native 48 kHz mono first (matching Cronista's recording pipeline — avoids
            // Windows WASAPI's low-quality 16 kHz AUTOCONVERTPCM resampler on USB headsets),
            // then decimate cleanly with our 15-tap anti-aliasing FIR filter.
            let (stream, rate, channels) =
                if let Ok(s) = WasapiStream::open(&enumerator, &mic.id, 48_000, 1, false) {
                    (s, 48_000u32, 1usize)
                } else if let Ok(s) = WasapiStream::open(&enumerator, &mic.id, 48_000, 2, false) {
                    (s, 48_000u32, 2usize)
                } else {
                    match WasapiStream::open(&enumerator, &mic.id, 16_000, 1, false) {
                        Ok(s) => (s, 16_000u32, 1usize),
                        Err(e) => {
                            *cap_err_clone.lock().unwrap() = Some(e);
                            cap_ready_clone.store(true, Ordering::SeqCst);
                            return;
                        }
                    }
                };

            cap_ready_clone.store(true, Ordering::SeqCst);

            while !cap_stop.load(Ordering::Relaxed) {
                match stream.read_packets() {
                    Ok(packets) => {
                        let mut chunk_f32 = Vec::new();
                        for (bytes, _, _) in packets {
                            for b in bytes.as_chunks::<4>().0 {
                                chunk_f32.push(f32::from_le_bytes(*b));
                            }
                        }
                        if !chunk_f32.is_empty() {
                            let mono16 = downsample_to_16k_mono(&chunk_f32, rate, channels);
                            if !mono16.is_empty() {
                                let sum_sq: f32 = mono16.iter().map(|&x| x * x).sum();
                                let rms = (sum_sq / mono16.len() as f32).sqrt();
                                let lvl = (rms * 11.0).clamp(0.0, 1.0);
                                {
                                    let mut hud = cap_shared.hud.lock().unwrap();
                                    hud.level = hud.level * 0.45 + lvl * 0.55;
                                }
                                let mut buf = cap_samples.lock().unwrap();
                                let remaining = MAX_DICTATION_SAMPLES.saturating_sub(buf.len());
                                if remaining == 0 {
                                    cap_stop.store(true, Ordering::SeqCst);
                                    break;
                                }
                                let take = mono16.len().min(remaining);
                                buf.extend_from_slice(&mono16[..take]);
                            }
                        }
                    }
                    Err(e) => {
                        *cap_err_clone.lock().unwrap() = Some(e);
                        break;
                    }
                }
                thread::sleep(Duration::from_millis(20));
            }
        });

        // Wait until the WASAPI mic stream is actually open (~5-20 ms) before showing "Speak now"
        let ready_deadline = Instant::now() + Duration::from_secs(2);
        while !cap_ready.load(Ordering::SeqCst) && Instant::now() < ready_deadline {
            thread::sleep(Duration::from_millis(10));
        }

        if !stop.load(Ordering::Relaxed) && cap_error.lock().unwrap().is_none() {
            shared.set_hud(HudPhase::Listening, Some(String::new()));
        }

        // 3. Periodic live preview while listening (every ~650 ms on rolling tail <= 12 s).
        let mut last_preview_len = 0usize;
        let mut last_preview_at = Instant::now();
        while !stop.load(Ordering::Relaxed) {
            if cap_error.lock().unwrap().is_some() {
                stop.store(true, Ordering::SeqCst);
                break;
            }
            let cur_len = samples_buf.lock().unwrap().len();
            if cur_len >= 7_200
                && cur_len.saturating_sub(last_preview_len) >= 4_800
                && last_preview_at.elapsed() >= Duration::from_millis(650)
            {
                let tail: Vec<f32> = {
                    let guard = samples_buf.lock().unwrap();
                    let start = guard.len().saturating_sub(16_000 * 12);
                    prepare_stt_audio(&guard[start..])
                };
                last_preview_len = cur_len;
                last_preview_at = Instant::now();
                if let Ok(res) = lease.model.recognize_with_timestamps(&tail, 16_000) {
                    let preview = sanitize_dictation_text(&join_tokens(&res.tokens));
                    if !preview.is_empty() && !stop.load(Ordering::Relaxed) {
                        shared.set_hud(HudPhase::Listening, Some(preview));
                    }
                }
            }
            thread::sleep(Duration::from_millis(45));
        }

        let _ = cap_handle.join();

        if let Some(err) = cap_error.lock().unwrap().clone() {
            drop(lease);
            finish_cleanup(&shared, host_hwnd_raw);
            shared.set_hud(HudPhase::Error(err.clone()), Some(String::new()));
            (shared.on_event)(DictationEvent::Error(err));
            return;
        }

        if cancel.load(Ordering::SeqCst) {
            drop(lease);
            finish_cleanup(&shared, host_hwnd_raw);
            let next_phase = if shared.hud.lock().unwrap().pinned {
                HudPhase::Idle
            } else {
                HudPhase::Hidden
            };
            shared.set_hud(next_phase, Some(String::new()));
            return;
        }

        let all_samples = samples_buf.lock().unwrap().clone();
        if !has_speech(&all_samples) {
            drop(lease);
            finish_cleanup(&shared, host_hwnd_raw);
            let msg = if cfg.lang_es {
                "No se detectó voz".to_string()
            } else {
                "No speech detected".to_string()
            };
            shared.set_hud(HudPhase::Done(msg), Some(String::new()));
            return;
        }

        // 4. Clean final pass over the full padded utterance.
        // If Canary 1B v2 is already installed on disk, prefer it for utterances <= 24s with
        // explicit `<|es|>` / `<|en|>` language lock so Spanish never drifts into English.
        shared.set_hud(HudPhase::Transcribing, None);

        let padded = prepare_stt_audio(&all_samples);
        let raw_text = final_pass(lease, &padded, cfg.lang_es);

        finish_cleanup(&shared, host_hwnd_raw);

        match raw_text {
            Ok(txt) => {
                let clean = sanitize_dictation_text(&txt);
                if clean.is_empty() {
                    let msg = if cfg.lang_es {
                        "No se detectó voz".to_string()
                    } else {
                        "No speech detected".to_string()
                    };
                    shared.set_hud(HudPhase::Done(msg), Some(String::new()));
                    return;
                }
                match inject_text(&clean) {
                    Ok(()) => {
                        (shared.on_event)(DictationEvent::Transcribed(clean.clone()));
                        let done_msg = if cfg.lang_es {
                            "Escrito ✓".to_string()
                        } else {
                            "Typed ✓".to_string()
                        };
                        shared.set_hud(HudPhase::Done(done_msg), Some(clean));
                    }
                    Err(e) => {
                        shared.set_hud(HudPhase::Error(e.clone()), Some(clean));
                        (shared.on_event)(DictationEvent::Error(e));
                    }
                }
            }
            Err(e) => {
                shared.set_hud(HudPhase::Error(e.clone()), Some(String::new()));
                (shared.on_event)(DictationEvent::Error(e));
            }
        }
    }

    fn finish_cleanup(shared: &Shared, host_hwnd_raw: isize) {
        {
            let mut active = shared.active.lock().unwrap();
            *active = None;
        }
        (shared.on_event)(DictationEvent::ActiveChanged(false));
        if host_hwnd_raw != 0 {
            unsafe {
                let hwnd = HWND(host_hwnd_raw as *mut _);
                let _ = UnregisterHotKey(hwnd, HOTKEY_ID_CANCEL);
                let _ = KillTimer(hwnd, TIMER_PTT_RELEASE);
            }
        }
    }

    unsafe extern "system" fn hud_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_CREATE {
            let cs = &*(lparam.0 as *const CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
            return LRESULT(0);
        }
        if msg == WM_MOUSEACTIVATE {
            // Never steal keyboard focus from the user's terminal / IDE when clicked!
            return LRESULT(MA_NOACTIVATE as isize);
        }
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Shared;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let shared_ref = &*ptr;

        match msg {
            WM_LBUTTONDOWN => {
                let mut pt = POINT::default();
                let mut wr = RECT::default();
                let _ = GetCursorPos(&mut pt);
                let _ = GetWindowRect(hwnd, &mut wr);
                {
                    let mut st = shared_ref.hud.lock().unwrap();
                    st.drag_down = true;
                    st.drag_moved = false;
                    st.drag_start_cursor = (pt.x, pt.y);
                    st.drag_start_win = (wr.left, wr.top);
                }
                let _ = SetCapture(hwnd);
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let lx = (lparam.0 & 0xFFFF) as i16 as i32;
                let ly = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let mut pt = POINT::default();
                let _ = GetCursorPos(&mut pt);

                let (move_to, need_track, hover_changed) = {
                    let mut st = shared_ref.hud.lock().unwrap();
                    let need_track = !st.tracking_leave;
                    st.tracking_leave = true;
                    let compact = matches!(st.phase, HudPhase::Idle);
                    let new_hover = hit_test(lx, ly, compact, &st.phase);
                    let hover_changed = new_hover != st.hover;
                    st.hover = new_hover;

                    let move_to = if st.drag_down {
                        let dx = pt.x - st.drag_start_cursor.0;
                        let dy = pt.y - st.drag_start_cursor.1;
                        if dx.abs() > 5 || dy.abs() > 5 {
                            st.drag_moved = true;
                        }
                        if st.drag_moved {
                            let nx = st.drag_start_win.0 + dx;
                            let ny = st.drag_start_win.1 + dy;
                            let (cw, ch) = st.cur_size;
                            st.anchor = Some((nx + cw / 2, ny + ch));
                            Some((nx, ny))
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    (move_to, need_track, hover_changed)
                };

                if need_track {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = TrackMouseEvent(&mut tme);
                }
                if let Some((nx, ny)) = move_to {
                    let _ = SetWindowPos(
                        hwnd,
                        HWND_TOPMOST,
                        nx,
                        ny,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                } else if hover_changed {
                    refresh_layered_hud(hwnd, None, shared_ref);
                }
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                let changed = {
                    let mut st = shared_ref.hud.lock().unwrap();
                    st.tracking_leave = false;
                    let c = st.hover != HoverZone::None;
                    st.hover = HoverZone::None;
                    c
                };
                if changed {
                    refresh_layered_hud(hwnd, None, shared_ref);
                }
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let _ = ReleaseCapture();
                let lx = (lparam.0 & 0xFFFF) as i16 as i32;
                let ly = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let (was_click, phase) = {
                    let mut st = shared_ref.hud.lock().unwrap();
                    let clicked = st.drag_down && !st.drag_moved;
                    st.drag_down = false;
                    st.drag_moved = false;
                    (clicked, st.phase.clone())
                };
                if was_click {
                    let compact = matches!(phase, HudPhase::Idle);
                    let zone = hit_test(lx, ly, compact, &phase);
                    match phase {
                        HudPhase::Idle => match zone {
                            HoverZone::CloseOrCancel => {
                                {
                                    let mut st = shared_ref.hud.lock().unwrap();
                                    st.pinned = false;
                                    st.phase = HudPhase::Hidden;
                                    st.hover = HoverZone::None;
                                }
                                shared_ref.notify_hud();
                            }
                            HoverZone::OpenApp => {
                                (shared_ref.on_event)(DictationEvent::ShowMainWindow);
                            }
                            HoverZone::Body => {
                                let host_h = shared_ref.host_hwnd.load(Ordering::SeqCst);
                                if host_h != 0 {
                                    let _ = PostMessageW(
                                        HWND(host_h as *mut _),
                                        WM_APP_TRIGGER,
                                        WPARAM(0),
                                        LPARAM(0),
                                    );
                                }
                            }
                            HoverZone::None => {}
                        },
                        HudPhase::Listening | HudPhase::LoadingModel => match zone {
                            HoverZone::CloseOrCancel => stop_active_dictation(shared_ref, true),
                            HoverZone::Body | HoverZone::OpenApp => {
                                stop_active_dictation(shared_ref, false);
                            }
                            HoverZone::None => {}
                        },
                        _ => {}
                    }
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    unsafe extern "system" fn host_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_CREATE {
            let cs = &*(lparam.0 as *const CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
            return LRESULT(0);
        }
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Shared;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let shared_ref = &*ptr;

        match msg {
            WM_HOTKEY => {
                let id = wparam.0 as i32;
                if id == HOTKEY_ID_CANCEL {
                    stop_active_dictation(shared_ref, true);
                } else if id == HOTKEY_ID_MAIN {
                    let is_active = shared_ref.active.lock().unwrap().is_some();
                    let cfg = shared_ref.config.lock().unwrap().clone();
                    if !is_active {
                        // Temporarily register Esc only while dictating so user can cancel cleanly.
                        let _ = RegisterHotKey(
                            hwnd,
                            HOTKEY_ID_CANCEL,
                            MOD_NOREPEAT,
                            VK_ESCAPE.0 as u32,
                        );
                        if cfg.mode == DictationMode::PushToTalk {
                            SetTimer(hwnd, TIMER_PTT_RELEASE, 30, None);
                        }
                        Arc::increment_strong_count(ptr);
                        let shared_arc = Arc::from_raw(ptr);
                        start_dictation_worker(shared_arc, hwnd.0 as isize);
                    } else if cfg.mode == DictationMode::Toggle {
                        stop_active_dictation(shared_ref, false);
                    }
                }
                LRESULT(0)
            }
            WM_APP_TRIGGER => {
                let is_active = shared_ref.active.lock().unwrap().is_some();
                if !is_active {
                    let _ = RegisterHotKey(
                        hwnd,
                        HOTKEY_ID_CANCEL,
                        MOD_NOREPEAT,
                        VK_ESCAPE.0 as u32,
                    );
                    Arc::increment_strong_count(ptr);
                    let shared_arc = Arc::from_raw(ptr);
                    start_dictation_worker(shared_arc, hwnd.0 as isize);
                } else {
                    stop_active_dictation(shared_ref, false);
                }
                LRESULT(0)
            }
            WM_TIMER => {
                let tid = wparam.0;
                if tid == TIMER_PTT_RELEASE {
                    let is_active = shared_ref.active.lock().unwrap().is_some();
                    if !is_active {
                        let _ = KillTimer(hwnd, TIMER_PTT_RELEASE);
                    } else {
                        let cfg = shared_ref.config.lock().unwrap().clone();
                        let (_, vk) = hotkey_spec(cfg.hotkey);
                        if !key_is_down(vk as i32) {
                            let _ = KillTimer(hwnd, TIMER_PTT_RELEASE);
                            stop_active_dictation(shared_ref, false);
                        }
                    }
                } else if tid == TIMER_HUD_ANIM {
                    let hud_h = shared_ref.hud_hwnd.load(Ordering::SeqCst);
                    if hud_h != 0 {
                        {
                            let mut h = shared_ref.hud.lock().unwrap();
                            h.tick = h.tick.wrapping_add(1);
                            let base = h.level;
                            for i in 0..7 {
                                let center_bias = 1.0 - ((i as f32 - 3.0).abs() / 4.2);
                                let wave = ((h.tick as f32 * 0.34 + i as f32 * 0.92).sin() * 0.5 + 0.5)
                                    * (0.18 + base * 0.92)
                                    * (0.55 + center_bias * 0.55);
                                h.bars[i] = h.bars[i] * 0.45 + wave * 0.55;
                            }
                        }
                        refresh_layered_hud(HWND(hud_h as *mut _), None, shared_ref);
                    }
                } else if tid == TIMER_HUD_AUTOHIDE {
                    let _ = KillTimer(hwnd, TIMER_HUD_AUTOHIDE);
                    let hud_h = shared_ref.hud_hwnd.load(Ordering::SeqCst);
                    let next = {
                        let mut h = shared_ref.hud.lock().unwrap();
                        if matches!(h.phase, HudPhase::Done(_) | HudPhase::Error(_)) {
                            if h.pinned {
                                h.phase = HudPhase::Idle;
                                Some(true)
                            } else {
                                h.phase = HudPhase::Hidden;
                                Some(false)
                            }
                        } else {
                            None
                        }
                    };
                    if let Some(stay_idle) = next {
                        if hud_h != 0 {
                            let _ = KillTimer(hwnd, TIMER_HUD_ANIM);
                            if stay_idle {
                                position_and_show_hud(HWND(hud_h as *mut _), shared_ref, true);
                            } else {
                                let _ = ShowWindow(HWND(hud_h as *mut _), SW_HIDE);
                            }
                        }
                    }
                }
                LRESULT(0)
            }
            WM_APP_RECONFIG => {
                register_configured_hotkey(hwnd, shared_ref);
                let hud_h = shared_ref.hud_hwnd.load(Ordering::SeqCst);
                if hud_h != 0 && shared_ref.hud.lock().unwrap().phase == HudPhase::Idle {
                    refresh_layered_hud(HWND(hud_h as *mut _), None, shared_ref);
                }
                LRESULT(0)
            }
            WM_APP_HUD_UPDATE => {
                let hud_h = shared_ref.hud_hwnd.load(Ordering::SeqCst);
                if hud_h != 0 {
                    let hud_hwnd = HWND(hud_h as *mut _);
                    let phase = shared_ref.hud.lock().unwrap().phase.clone();
                    match phase {
                        HudPhase::Hidden => {
                            let _ = KillTimer(hwnd, TIMER_HUD_ANIM);
                            let _ = KillTimer(hwnd, TIMER_HUD_AUTOHIDE);
                            let _ = ShowWindow(hud_hwnd, SW_HIDE);
                        }
                        HudPhase::Idle => {
                            let _ = KillTimer(hwnd, TIMER_HUD_ANIM);
                            let _ = KillTimer(hwnd, TIMER_HUD_AUTOHIDE);
                            position_and_show_hud(hud_hwnd, shared_ref, true);
                        }
                        HudPhase::LoadingModel | HudPhase::Listening | HudPhase::Transcribing => {
                            let _ = KillTimer(hwnd, TIMER_HUD_AUTOHIDE);
                            position_and_show_hud(hud_hwnd, shared_ref, false);
                            SetTimer(hwnd, TIMER_HUD_ANIM, 33, None);
                        }
                        HudPhase::Done(_) => {
                            let _ = KillTimer(hwnd, TIMER_HUD_ANIM);
                            position_and_show_hud(hud_hwnd, shared_ref, false);
                            SetTimer(hwnd, TIMER_HUD_AUTOHIDE, 1100, None);
                        }
                        HudPhase::Error(_) => {
                            let _ = KillTimer(hwnd, TIMER_HUD_ANIM);
                            position_and_show_hud(hud_hwnd, shared_ref, false);
                            SetTimer(hwnd, TIMER_HUD_AUTOHIDE, 2600, None);
                        }
                    }
                }
                LRESULT(0)
            }
            WM_TRAYICON => {
                let ev = (lparam.0 & 0xFFFF) as u32;
                if ev == WM_LBUTTONUP || ev == WM_LBUTTONDBLCLK {
                    (shared_ref.on_event)(DictationEvent::ShowMainWindow);
                } else if ev == WM_RBUTTONUP {
                    show_tray_menu(hwnd, shared_ref);
                }
                LRESULT(0)
            }
            WM_COMMAND => {
                let cmd = wparam.0 & 0xFFFF;
                match cmd {
                    MENU_SHOW => (shared_ref.on_event)(DictationEvent::ShowMainWindow),
                    MENU_DICTATE => {
                        let _ = PostMessageW(hwnd, WM_APP_TRIGGER, WPARAM(0), LPARAM(0));
                    }
                    MENU_TOGGLE_FLOAT => {
                        {
                            let mut st = shared_ref.hud.lock().unwrap();
                            st.pinned = !st.pinned;
                            if st.pinned && st.phase == HudPhase::Hidden {
                                st.phase = HudPhase::Idle;
                            } else if !st.pinned && st.phase == HudPhase::Idle {
                                st.phase = HudPhase::Hidden;
                            }
                        }
                        shared_ref.notify_hud();
                    }
                    MENU_QUIT => (shared_ref.on_event)(DictationEvent::QuitApp),
                    _ => {}
                }
                LRESULT(0)
            }
            WM_APP_SHUTDOWN => {
                stop_active_dictation(shared_ref, true);
                let _ = UnregisterHotKey(hwnd, HOTKEY_ID_MAIN);
                let _ = UnregisterHotKey(hwnd, HOTKEY_ID_CANCEL);
                remove_tray(hwnd);
                let hud_h = shared_ref.hud_hwnd.swap(0, Ordering::SeqCst);
                if hud_h != 0 {
                    let _ = DestroyWindow(HWND(hud_h as *mut _));
                }
                let _ = DestroyWindow(hwnd);
                PostQuitMessage(0);
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    pub struct DictationHost {
        shared: Arc<Shared>,
    }

    impl DictationHost {
        pub fn start(
            initial: DictationConfig,
            model_mgr: Arc<LazyModelManager>,
            can_dictate: Arc<dyn Fn() -> bool + Send + Sync>,
            on_event: Arc<dyn Fn(DictationEvent) + Send + Sync>,
        ) -> Self {
            let hud_init = HudState {
                hotkey_label: initial.hotkey.label().to_string(),
                lang_es: initial.lang_es,
                push_to_talk: initial.mode == DictationMode::PushToTalk,
                ..Default::default()
            };

            let shared = Arc::new(Shared {
                config: Mutex::new(initial),
                hud: Mutex::new(hud_init),
                active: Mutex::new(None),
                model_mgr,
                can_dictate,
                on_event,
                host_hwnd: AtomicIsize::new(0),
                hud_hwnd: AtomicIsize::new(0),
            });

            let thread_shared = Arc::clone(&shared);
            thread::spawn(move || unsafe {
                let hinst = HINSTANCE(GetModuleHandleW(None).unwrap_or_default().0);
                let host_cls = wide_null("CronistaDictationHostWnd");
                let hud_cls = wide_null("CronistaDictationHudWnd");

                let wc_host = WNDCLASSW {
                    lpfnWndProc: Some(host_wnd_proc),
                    hInstance: hinst,
                    lpszClassName: PCWSTR(host_cls.as_ptr()),
                    ..Default::default()
                };
                RegisterClassW(&wc_host);

                let wc_hud = WNDCLASSW {
                    lpfnWndProc: Some(hud_wnd_proc),
                    hInstance: hinst,
                    hCursor: LoadCursorW(None, IDC_HAND).unwrap_or_default(),
                    lpszClassName: PCWSTR(hud_cls.as_ptr()),
                    ..Default::default()
                };
                RegisterClassW(&wc_hud);

                let shared_ptr = Arc::as_ptr(&thread_shared) as *const std::ffi::c_void;
                let Ok(host_hwnd) = CreateWindowExW(
                    Default::default(),
                    PCWSTR(host_cls.as_ptr()),
                    PCWSTR(wide_null("Cronista Dictation Host").as_ptr()),
                    WS_POPUP,
                    0,
                    0,
                    0,
                    0,
                    None,
                    None,
                    hinst,
                    Some(shared_ptr),
                ) else {
                    return;
                };

                let Ok(hud_hwnd) = CreateWindowExW(
                    WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    PCWSTR(hud_cls.as_ptr()),
                    PCWSTR(wide_null("Cronista Dictation HUD").as_ptr()),
                    WS_POPUP,
                    CW_USEDEFAULT,
                    CW_USEDEFAULT,
                    SURF_ACTIVE_W,
                    SURF_ACTIVE_H,
                    None,
                    None,
                    hinst,
                    Some(shared_ptr),
                ) else {
                    let _ = DestroyWindow(host_hwnd);
                    return;
                };

                thread_shared
                    .host_hwnd
                    .store(host_hwnd.0 as isize, Ordering::SeqCst);
                thread_shared
                    .hud_hwnd
                    .store(hud_hwnd.0 as isize, Ordering::SeqCst);

                add_or_update_tray(host_hwnd, hinst, "Cronista", true);
                register_configured_hotkey(host_hwnd, &thread_shared);

                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }

                thread_shared.host_hwnd.store(0, Ordering::SeqCst);
                thread_shared.hud_hwnd.store(0, Ordering::SeqCst);
            });

            Self { shared }
        }

        pub fn update_config(&self, cfg: DictationConfig) {
            *self.shared.config.lock().unwrap() = cfg;
            let h = self.shared.host_hwnd.load(Ordering::SeqCst);
            if h != 0 {
                unsafe {
                    let _ = PostMessageW(HWND(h as *mut _), WM_APP_RECONFIG, WPARAM(0), LPARAM(0));
                }
            }
        }

        pub fn trigger_toggle(&self) {
            let h = self.shared.host_hwnd.load(Ordering::SeqCst);
            if h != 0 {
                unsafe {
                    let _ = PostMessageW(HWND(h as *mut _), WM_APP_TRIGGER, WPARAM(0), LPARAM(0));
                }
            }
        }

        pub fn set_hud_theme(&self, theme_id: &str, system_dark: bool) {
            {
                let mut st = self.shared.hud.lock().unwrap();
                st.theme_id = theme_id.to_string();
                st.system_dark = system_dark;
            }
            self.shared.notify_hud();
        }

        pub fn set_pinned_hud(&self, pinned: bool) {
            {
                let mut st = self.shared.hud.lock().unwrap();
                st.pinned = pinned;
                if pinned && st.phase == HudPhase::Hidden {
                    st.phase = HudPhase::Idle;
                } else if !pinned && st.phase == HudPhase::Idle {
                    st.phase = HudPhase::Hidden;
                }
            }
            self.shared.notify_hud();
            // Pre-warm Parakeet in the background when entering floating dictation mode
            // so the user's first dictation starts instantaneously.
            if pinned
                && self.shared.model_mgr.is_model_present_on_disk()
                && !self.shared.model_mgr.is_loaded_in_ram()
            {
                let mgr = Arc::clone(&self.shared.model_mgr);
                thread::spawn(move || {
                    if mgr.acquire_parakeet().is_ok() {
                        mgr.release_parakeet();
                    }
                });
            }
        }

        pub fn shutdown(&self) {
            let h = self.shared.host_hwnd.load(Ordering::SeqCst);
            if h != 0 {
                unsafe {
                    let _ = PostMessageW(HWND(h as *mut _), WM_APP_SHUTDOWN, WPARAM(0), LPARAM(0));
                }
            }
        }
    }

    impl Drop for DictationHost {
        fn drop(&mut self) {
            self.shutdown();
        }
    }
}

#[cfg(target_os = "linux")]
#[path = "dictation_linux.rs"]
mod linux_impl;

#[cfg(target_os = "linux")]
pub use linux_impl::DictationHost;

#[cfg(not(any(windows, target_os = "linux")))]
mod win_impl {
    use super::*;

    pub struct DictationHost;

    impl DictationHost {
        pub fn start(
            _initial: DictationConfig,
            _model_mgr: Arc<LazyModelManager>,
            _can_dictate: Arc<dyn Fn() -> bool + Send + Sync>,
            _on_event: Arc<dyn Fn(DictationEvent) + Send + Sync>,
        ) -> Self {
            Self
        }

        pub fn update_config(&self, _cfg: DictationConfig) {}
        pub fn trigger_toggle(&self) {}
        pub fn set_hud_theme(&self, _theme_id: &str, _system_dark: bool) {}
        pub fn set_pinned_hud(&self, _pinned: bool) {}
        pub fn shutdown(&self) {}
    }
}

#[cfg(not(target_os = "linux"))]
pub use win_impl::DictationHost;

#[cfg(test)]
mod final_pass_tests {
    use super::*;

    #[test]
    fn silence_or_too_short_captures_are_not_speech() {
        assert!(!has_speech(&[]));
        assert!(!has_speech(&vec![0.5; MIN_DICTATION_SAMPLES - 1]));
        assert!(!has_speech(&vec![0.003; MIN_DICTATION_SAMPLES * 2]));
        let mut loud = vec![0.0; MIN_DICTATION_SAMPLES];
        loud[10] = -0.004;
        assert!(has_speech(&loud));
    }

    #[test]
    fn canary_only_takes_short_utterances_when_installed() {
        assert!(prefers_canary(true, CANARY_MAX_SAMPLES));
        assert!(!prefers_canary(true, CANARY_MAX_SAMPLES + 1));
        assert!(!prefers_canary(false, 16_000));
        assert_eq!(CANARY_MAX_SAMPLES, 16_000 * 24);
    }
}
