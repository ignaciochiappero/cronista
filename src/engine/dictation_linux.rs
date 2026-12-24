//! Linux implementation of system-wide voice dictation.
//!
//! Same session flow as the Windows host (acquire Parakeet -> capture the microphone ->
//! shared `final_pass` -> type into the focused window), with Linux triggers and feedback:
//! - Global hotkey through the `global-hotkey` crate (an X11 `XGrabKey` grab, also served
//!   by XWayland). Push-to-talk uses its key-release events. Registration failure (for
//!   example a pure Wayland session) is reported and the other triggers keep working.
//! - `cronista --toggle-dictation` over a per-user Unix socket (see `crate::ipc`): the
//!   Wayland-native path, bound as a desktop custom shortcut.
//! - `SIGUSR2` toggles dictation (same as Handy, <https://github.com/cjpais/Handy>).
//! - Feedback through `DictationEvent`s plus optional `notify-send` notifications; there
//!   is no on-screen HUD or tray icon on Linux.
//!
//! Like Windows, no keylogger-style global keyboard hook is installed: the hotkey is a
//! passive key grab, and Esc is only grabbed while a dictation is active.

use super::*;
use crate::engine::linux_typing::{inject_text, notify, SessionKind};
use crate::ipc::{IpcCommand, IpcServer};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;

/// How long the session waits for the microphone thread to close after a stop request.
const CAPTURE_STOP_TIMEOUT: Duration = Duration::from_secs(5);
/// How long the session waits for the microphone to open before it reports "Listening".
const CAPTURE_READY_TIMEOUT: Duration = Duration::from_secs(3);

struct ActiveCapture {
    stop: Arc<AtomicBool>,
    cancel: Arc<AtomicBool>,
}

/// Where the dictation session is, as far as triggers are concerned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SessionPhase {
    Idle,
    /// Loading the model or capturing the microphone.
    Recording,
    /// Stop was requested; the capture is closing or the text is being transcribed/typed.
    Transcribing,
}

/// A user input that can change the session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Trigger {
    /// The dictation hotkey went down (or a toggle arrived from the socket or SIGUSR2).
    Pressed,
    /// The dictation hotkey went up.
    Released,
    /// Esc went down while a session was active.
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Start,
    Stop,
    Cancel,
    /// Tell the user a transcription is still running.
    Busy,
    Ignore,
}

/// The dictation state machine: what `trigger` does in `mode` while the session is in
/// `phase`. While dictation is disabled (`enabled == false`) nothing new starts, whatever
/// the trigger (hotkey, `--toggle-dictation` or SIGUSR2); a session already running can
/// still be stopped or cancelled.
fn decide(trigger: Trigger, mode: DictationMode, phase: SessionPhase, enabled: bool) -> Action {
    use SessionPhase::*;
    match (trigger, phase) {
        (Trigger::Pressed, Idle) if !enabled => Action::Ignore,
        (Trigger::Pressed, Idle) => Action::Start,
        (Trigger::Pressed, Recording) if mode == DictationMode::Toggle => Action::Stop,
        // Push-to-talk: key auto-repeat while held must not restart or stop anything.
        (Trigger::Pressed, Recording) => Action::Ignore,
        (Trigger::Pressed | Trigger::Cancel, Transcribing) => Action::Busy,
        (Trigger::Released, Recording) if mode == DictationMode::PushToTalk => Action::Stop,
        (Trigger::Released, _) => Action::Ignore,
        (Trigger::Cancel, Recording) => Action::Cancel,
        (Trigger::Cancel, Idle) => Action::Ignore,
    }
}

struct Shared {
    config: Mutex<DictationConfig>,
    active: Mutex<Option<ActiveCapture>>,
    model_mgr: Arc<LazyModelManager>,
    can_dictate: Arc<dyn Fn() -> bool + Send + Sync>,
    on_event: Arc<dyn Fn(DictationEvent) + Send + Sync>,
    hotkey_tx: Mutex<Option<Sender<HotkeyMsg>>>,
}

impl Shared {
    fn phase(&self) -> SessionPhase {
        match self.active.lock().unwrap().as_ref() {
            None => SessionPhase::Idle,
            Some(cap) if cap.stop.load(Ordering::SeqCst) => SessionPhase::Transcribing,
            Some(_) => SessionPhase::Recording,
        }
    }

    fn send_hotkey(&self, msg: HotkeyMsg) {
        if let Some(tx) = self.hotkey_tx.lock().unwrap().as_ref() {
            let _ = tx.send(msg);
        }
    }
}

enum HotkeyMsg {
    Reconfigure,
    CancelKey(bool),
    Shutdown,
}

fn hotkey_for(hk: DictationHotkey) -> HotKey {
    let ctrl_alt = Modifiers::CONTROL | Modifiers::ALT;
    match hk {
        DictationHotkey::CtrlAltSpace => HotKey::new(Some(ctrl_alt), Code::Space),
        DictationHotkey::CtrlShiftSpace => {
            HotKey::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::Space)
        }
        DictationHotkey::CtrlAltD => HotKey::new(Some(ctrl_alt), Code::KeyD),
        DictationHotkey::AltQ => HotKey::new(Some(Modifiers::ALT), Code::KeyQ),
        DictationHotkey::F8 => HotKey::new(None, Code::F8),
        DictationHotkey::F9 => HotKey::new(None, Code::F9),
    }
}

fn tr(lang_es: bool, es: &str, en: &str) -> String {
    if lang_es { es } else { en }.to_string()
}

fn msg(cfg: &DictationConfig, es: &str, en: &str) -> String {
    tr(cfg.lang_es, es, en)
}

/// Applies `trigger` to the current session.
fn handle_trigger(shared: &Arc<Shared>, trigger: Trigger, mode: DictationMode) {
    let enabled = shared.config.lock().unwrap().enabled;
    match decide(trigger, mode, shared.phase(), enabled) {
        Action::Start => start_dictation_worker(Arc::clone(shared)),
        Action::Stop => stop_active_dictation(shared, false),
        Action::Cancel => stop_active_dictation(shared, true),
        Action::Busy => {
            let cfg = shared.config.lock().unwrap().clone();
            notify("Cronista", &msg(&cfg, "Todavía transcribiendo…", "Still transcribing…"));
        }
        Action::Ignore => {}
    }
}

/// Socket and signal toggles behave like a toggle-mode hotkey press, whatever the mode.
fn toggle(shared: &Arc<Shared>) {
    handle_trigger(shared, Trigger::Pressed, DictationMode::Toggle);
}

fn stop_active_dictation(shared: &Shared, cancelled: bool) {
    if let Some(cap) = shared.active.lock().unwrap().as_ref() {
        if cancelled {
            cap.cancel.store(true, Ordering::SeqCst);
        }
        cap.stop.store(true, Ordering::SeqCst);
    }
}

fn report_error(shared: &Shared, message: String) {
    eprintln!("cronista: dictation: {message}");
    notify("Cronista", &message);
    (shared.on_event)(DictationEvent::Error(message));
}

fn start_dictation_worker(shared: Arc<Shared>) {
    let cfg = shared.config.lock().unwrap().clone();
    // Disabled dictation ignores every trigger silently, like the unregistered hotkey.
    if !cfg.enabled {
        return;
    }
    if !(shared.can_dictate)() {
        report_error(
            &shared,
            msg(&cfg, "Detené la grabación antes de dictar", "Stop recording before dictating"),
        );
        return;
    }
    if !shared.model_mgr.is_model_present_on_disk() {
        report_error(
            &shared,
            msg(
                &cfg,
                "Descargá el modelo en Cronista primero",
                "Download the speech model in Cronista first",
            ),
        );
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
    shared.send_hotkey(HotkeyMsg::CancelKey(true));

    thread::spawn(move || run_dictation_session(shared, stop, cancel, cfg));
}

fn finish_cleanup(shared: &Shared) {
    *shared.active.lock().unwrap() = None;
    (shared.on_event)(DictationEvent::ActiveChanged(false));
    shared.send_hotkey(HotkeyMsg::CancelKey(false));
}

/// Picks the configured microphone by name (or id) and falls back to the default input.
fn pick_input_device(host: &cpal::Host, wanted: Option<&str>) -> Option<cpal::Device> {
    if let Some(wanted) = wanted.filter(|w| !w.is_empty()) {
        if let Ok(devices) = host.input_devices() {
            for dev in devices {
                let name_matches = dev.description().is_ok_and(|d| d.name() == wanted);
                let id_matches = dev.id().is_ok_and(|id| id.to_string() == wanted);
                if name_matches || id_matches {
                    return Some(dev);
                }
            }
        }
    }
    host.default_input_device()
}

fn push_samples(
    data: &[f32],
    rate: u32,
    channels: usize,
    buf: &Mutex<Vec<f32>>,
    stop: &AtomicBool,
) {
    let mono16 = downsample_to_16k_mono(data, rate, channels);
    if mono16.is_empty() {
        return;
    }
    let mut buf = buf.lock().unwrap();
    let remaining = MAX_DICTATION_SAMPLES.saturating_sub(buf.len());
    if remaining == 0 {
        stop.store(true, Ordering::SeqCst);
        return;
    }
    let take = mono16.len().min(remaining);
    buf.extend_from_slice(&mono16[..take]);
}

/// State shared between the session and its microphone thread.
struct Capture {
    buf: Mutex<Vec<f32>>,
    error: Mutex<Option<String>>,
    ready: AtomicBool,
}

/// Opens the microphone and records into `capture.buf` until `stop` is set. Runs on its
/// own thread because cpal streams must stay on the thread that created them.
fn capture_microphone(
    wanted: Option<String>,
    lang_es: bool,
    capture: Arc<Capture>,
    stop: Arc<AtomicBool>,
) {
    let fail = |e: String| {
        *capture.error.lock().unwrap() = Some(e);
        capture.ready.store(true, Ordering::SeqCst);
    };
    let host = cpal::default_host();
    let Some(device) = pick_input_device(&host, wanted.as_deref()) else {
        return fail(tr(lang_es, "No se encontró micrófono activo", "No active microphone found"));
    };
    let supported = match device.default_input_config() {
        Ok(c) => c,
        Err(e) => {
            return fail(format!(
                "{}: {e}",
                tr(lang_es, "Falló la configuración del micrófono", "Microphone configuration failed")
            ))
        }
    };
    let rate = supported.sample_rate();
    let channels = supported.channels() as usize;
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();

    let on_error = {
        let capture = Arc::clone(&capture);
        let stop = Arc::clone(&stop);
        let prefix = tr(lang_es, "Error del micrófono", "Microphone error");
        move |e: cpal::Error| {
            *capture.error.lock().unwrap() = Some(format!("{prefix}: {e}"));
            stop.store(true, Ordering::SeqCst);
        }
    };

    macro_rules! build {
        ($t:ty) => {{
            let capture = Arc::clone(&capture);
            let stop = Arc::clone(&stop);
            device.build_input_stream::<$t, _, _>(
                config,
                move |data: &[$t], _: &cpal::InputCallbackInfo| {
                    let floats: Vec<f32> = data
                        .iter()
                        .map(|&s| cpal::Sample::to_sample::<f32>(s))
                        .collect();
                    push_samples(&floats, rate, channels, &capture.buf, &stop);
                },
                on_error.clone(),
                None,
            )
        }};
    }

    let stream = match format {
        cpal::SampleFormat::F32 => build!(f32),
        cpal::SampleFormat::I16 => build!(i16),
        cpal::SampleFormat::I32 => build!(i32),
        cpal::SampleFormat::U16 => build!(u16),
        cpal::SampleFormat::U8 => build!(u8),
        other => {
            return fail(format!(
                "{}: {other}",
                tr(
                    lang_es,
                    "Formato de muestra del micrófono no soportado",
                    "Unsupported microphone sample format"
                )
            ))
        }
    };
    let stream = match stream {
        Ok(s) => s,
        Err(e) => {
            return fail(format!(
                "{}: {e}",
                tr(lang_es, "No se pudo abrir el micrófono", "Could not open the microphone")
            ))
        }
    };
    if let Err(e) = stream.play() {
        return fail(format!(
            "{}: {e}",
            tr(lang_es, "No se pudo iniciar el micrófono", "Could not start the microphone")
        ));
    }
    capture.ready.store(true, Ordering::SeqCst);
    while !stop.load(Ordering::Relaxed) {
        thread::sleep(Duration::from_millis(20));
    }
    drop(stream);
}

fn run_dictation_session(
    shared: Arc<Shared>,
    stop: Arc<AtomicBool>,
    cancel: Arc<AtomicBool>,
    cfg: DictationConfig,
) {
    // 1. Load Parakeet before opening the microphone so the user never speaks into a model
    //    that is still waking up.
    let lease = match shared.model_mgr.acquire_parakeet() {
        Ok(model) => ModelLease {
            mgr: Arc::clone(&shared.model_mgr),
            model,
        },
        Err(e) => {
            finish_cleanup(&shared);
            report_error(&shared, e);
            return;
        }
    };
    if cancel.load(Ordering::SeqCst) || stop.load(Ordering::Relaxed) {
        drop(lease);
        finish_cleanup(&shared);
        return;
    }

    // 2. Capture the microphone on its own thread; it signals `done_rx` when it has closed.
    let capture = Arc::new(Capture {
        buf: Mutex::new(Vec::with_capacity(16_000 * 10)),
        error: Mutex::new(None),
        ready: AtomicBool::new(false),
    });
    let (done_tx, done_rx) = mpsc::channel::<()>();
    {
        let (wanted, lang_es) = (cfg.microphone_id.clone(), cfg.lang_es);
        let (capture, stop) = (Arc::clone(&capture), Arc::clone(&stop));
        thread::spawn(move || {
            capture_microphone(wanted, lang_es, capture, stop);
            let _ = done_tx.send(());
        });
    }
    let ready_deadline = Instant::now() + CAPTURE_READY_TIMEOUT;
    while !capture.ready.load(Ordering::SeqCst) && Instant::now() < ready_deadline {
        thread::sleep(Duration::from_millis(10));
    }
    if !stop.load(Ordering::Relaxed) && capture.error.lock().unwrap().is_none() {
        notify(
            "Cronista",
            &msg(&cfg, "Escuchando… hablá ahora", "Listening… speak now"),
        );
    }
    while !stop.load(Ordering::Relaxed) {
        if capture.error.lock().unwrap().is_some() {
            stop.store(true, Ordering::SeqCst);
            break;
        }
        thread::sleep(Duration::from_millis(45));
    }
    // A wedged audio backend must not keep the session (and every later dictation) alive:
    // wait a bounded time, then detach the thread and recover.
    if let Err(RecvTimeoutError::Timeout) = done_rx.recv_timeout(CAPTURE_STOP_TIMEOUT) {
        drop(lease);
        finish_cleanup(&shared);
        report_error(
            &shared,
            msg(
                &cfg,
                "El micrófono no se detuvo a tiempo; se descartó el dictado",
                "The microphone did not stop in time; the dictation was discarded",
            ),
        );
        return;
    }
    if cancel.load(Ordering::SeqCst) {
        drop(lease);
        finish_cleanup(&shared);
        return;
    }

    let all_samples = capture.buf.lock().unwrap().clone();
    let speech = has_speech(&all_samples);
    // A device error mid-dictation keeps what was already captured.
    if let Some(err) = capture.error.lock().unwrap().clone() {
        if !speech {
            drop(lease);
            finish_cleanup(&shared);
            report_error(&shared, err);
            return;
        }
        eprintln!("cronista: dictation: {err}");
        notify("Cronista", &err);
    }
    if !speech {
        drop(lease);
        finish_cleanup(&shared);
        notify("Cronista", &msg(&cfg, "No se detectó voz", "No speech detected"));
        return;
    }

    // 3. Final pass, shared with the Windows host.
    let padded = prepare_stt_audio(&all_samples);
    let raw_text = final_pass(lease, &padded, cfg.lang_es);
    finish_cleanup(&shared);

    let txt = match raw_text {
        Ok(t) => t,
        Err(e) => return report_error(&shared, e),
    };
    let clean = sanitize_dictation_text(&txt);
    if clean.is_empty() {
        notify("Cronista", &msg(&cfg, "No se detectó voz", "No speech detected"));
        return;
    }
    match inject_text(&clean) {
        Ok(via) => {
            (shared.on_event)(DictationEvent::Transcribed(clean.clone()));
            // Never put the dictated text in a notification: daemons keep a history.
            let chars = clean.chars().count();
            if via.unconfirmed_on(SessionKind::current()) {
                notify(
                    &msg(&cfg, "Enviado por X11", "Sent through X11"),
                    &msg(
                        &cfg,
                        &format!(
                            "{chars} caracteres enviados con el método X11. Si no apareció nada, \
                             instalá kwtype, ydotool o dotool."
                        ),
                        &format!(
                            "{chars} characters sent through the X11 fallback. If nothing \
                             appeared, install kwtype, ydotool or dotool."
                        ),
                    ),
                );
            } else {
                notify(
                    &msg(&cfg, "Escrito ✓", "Typed ✓"),
                    &msg(
                        &cfg,
                        &format!("{chars} caracteres"),
                        &format!("{chars} characters"),
                    ),
                );
            }
        }
        Err(e) => report_error(
            &shared,
            format!(
                "{}: {e}",
                msg(&cfg, "No se pudo escribir el texto", "Could not type the text")
            ),
        ),
    }
}

/// Owns the X11 hotkey grabs. `GlobalHotKeyManager` is created and used on this thread only.
fn hotkey_thread(shared: Arc<Shared>, rx: Receiver<HotkeyMsg>) {
    let manager = match GlobalHotKeyManager::new() {
        Ok(m) => Some(m),
        Err(e) => {
            eprintln!(
                "cronista: dictation: global hotkey unavailable ({e}); use `cronista --toggle-dictation`"
            );
            None
        }
    };
    let cancel_key = HotKey::new(None, Code::Escape);
    let mut main_key: Option<HotKey> = None;
    let mut cancel_registered = false;

    let register_main = |main_key: &mut Option<HotKey>| {
        if let (Some(m), Some(old)) = (manager.as_ref(), main_key.take()) {
            let _ = m.unregister(old);
        }
        let cfg = shared.config.lock().unwrap().clone();
        let label = cfg.hotkey.label().to_string();
        if !cfg.enabled {
            (shared.on_event)(DictationEvent::HotkeyStatus { ok: true, label });
            return;
        }
        let Some(m) = manager.as_ref() else {
            (shared.on_event)(DictationEvent::HotkeyUnavailable);
            return;
        };
        let hk = hotkey_for(cfg.hotkey);
        let ok = match m.register(hk) {
            Ok(()) => {
                *main_key = Some(hk);
                true
            }
            Err(e) => {
                eprintln!("cronista: dictation: could not register {label}: {e}");
                false
            }
        };
        (shared.on_event)(DictationEvent::HotkeyStatus { ok, label });
    };

    register_main(&mut main_key);

    loop {
        match rx.recv_timeout(Duration::from_millis(40)) {
            Ok(HotkeyMsg::Reconfigure) => register_main(&mut main_key),
            Ok(HotkeyMsg::CancelKey(want)) => {
                if let Some(m) = manager.as_ref() {
                    if want && !cancel_registered {
                        cancel_registered = m.register(cancel_key).is_ok();
                    } else if !want && cancel_registered {
                        let _ = m.unregister(cancel_key);
                        cancel_registered = false;
                    }
                }
            }
            Ok(HotkeyMsg::Shutdown) | Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }

        while let Ok(ev) = GlobalHotKeyEvent::receiver().try_recv() {
            let trigger = if cancel_registered && ev.id() == cancel_key.id() {
                match ev.state() {
                    HotKeyState::Pressed => Trigger::Cancel,
                    HotKeyState::Released => continue,
                }
            } else if main_key.is_some_and(|k| k.id() == ev.id()) {
                match ev.state() {
                    HotKeyState::Pressed => Trigger::Pressed,
                    HotKeyState::Released => Trigger::Released,
                }
            } else {
                continue;
            };
            let mode = shared.config.lock().unwrap().mode;
            handle_trigger(&shared, trigger, mode);
        }
    }

    if let Some(m) = manager.as_ref() {
        if let Some(k) = main_key {
            let _ = m.unregister(k);
        }
        if cancel_registered {
            let _ = m.unregister(cancel_key);
        }
    }
}

pub struct DictationHost {
    shared: Arc<Shared>,
    ipc: Mutex<Option<IpcServer>>,
    signals: Option<signal_hook::iterator::Handle>,
}

impl DictationHost {
    pub fn start(
        initial: DictationConfig,
        model_mgr: Arc<LazyModelManager>,
        can_dictate: Arc<dyn Fn() -> bool + Send + Sync>,
        on_event: Arc<dyn Fn(DictationEvent) + Send + Sync>,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let shared = Arc::new(Shared {
            config: Mutex::new(initial),
            active: Mutex::new(None),
            model_mgr,
            can_dictate,
            on_event,
            hotkey_tx: Mutex::new(Some(tx)),
        });

        let hk_shared = Arc::clone(&shared);
        if let Err(e) = thread::Builder::new()
            .name("cronista-hotkey".into())
            .spawn(move || hotkey_thread(hk_shared, rx))
        {
            eprintln!("cronista: dictation: hotkey thread failed to start: {e}");
        }

        let weak = Arc::downgrade(&shared);
        let ipc = match IpcServer::start(Arc::new(move |cmd| match cmd {
            IpcCommand::ToggleDictation => {
                eprintln!("cronista: dictation: toggle requested via --toggle-dictation");
                if let Some(s) = weak.upgrade() {
                    toggle(&s);
                }
            }
        })) {
            Ok(server) => Some(server),
            Err(e) => {
                eprintln!("cronista: dictation: `--toggle-dictation` listener disabled: {e}");
                None
            }
        };

        let signals = match signal_hook::iterator::Signals::new([signal_hook::consts::SIGUSR2]) {
            Ok(mut signals) => {
                let handle = signals.handle();
                let weak = Arc::downgrade(&shared);
                thread::spawn(move || {
                    for _ in signals.forever() {
                        eprintln!("cronista: dictation: toggle requested via SIGUSR2");
                        match weak.upgrade() {
                            Some(s) => toggle(&s),
                            None => break,
                        }
                    }
                });
                Some(handle)
            }
            Err(e) => {
                eprintln!("cronista: dictation: SIGUSR2 handler unavailable: {e}");
                None
            }
        };

        Self {
            shared,
            ipc: Mutex::new(ipc),
            signals,
        }
    }

    pub fn update_config(&self, cfg: DictationConfig) {
        *self.shared.config.lock().unwrap() = cfg;
        self.shared.send_hotkey(HotkeyMsg::Reconfigure);
    }

    pub fn trigger_toggle(&self) {
        toggle(&self.shared);
    }

    /// No floating HUD on Linux; kept for API parity with Windows.
    pub fn set_hud_theme(&self, _theme_id: &str, _system_dark: bool) {}

    /// No floating HUD on Linux; kept for API parity with Windows.
    pub fn set_pinned_hud(&self, _pinned: bool) {}

    pub fn shutdown(&self) {
        stop_active_dictation(&self.shared, true);
        if let Some(tx) = self.shared.hotkey_tx.lock().unwrap().take() {
            let _ = tx.send(HotkeyMsg::Shutdown);
        }
        if let Some(handle) = &self.signals {
            handle.close();
        }
        self.ipc.lock().unwrap().take();
    }
}

impl Drop for DictationHost {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use DictationMode::{PushToTalk, Toggle};
    use SessionPhase::{Idle, Recording, Transcribing};

    #[test]
    fn every_hotkey_maps_to_a_distinct_grab() {
        let ids: std::collections::HashSet<u32> = DictationHotkey::ALL
            .iter()
            .map(|&hk| hotkey_for(hk).id())
            .collect();
        assert_eq!(ids.len(), DictationHotkey::ALL.len());
        assert_ne!(hotkey_for(DictationHotkey::F8).id(), HotKey::new(None, Code::Escape).id());
    }

    #[test]
    fn trigger_table() {
        let cases = [
            // (trigger, mode, phase) -> action
            (Trigger::Pressed, Toggle, Idle, Action::Start),
            (Trigger::Pressed, PushToTalk, Idle, Action::Start),
            (Trigger::Pressed, Toggle, Recording, Action::Stop),
            (Trigger::Pressed, PushToTalk, Recording, Action::Ignore),
            (Trigger::Pressed, Toggle, Transcribing, Action::Busy),
            (Trigger::Pressed, PushToTalk, Transcribing, Action::Busy),
            (Trigger::Released, Toggle, Idle, Action::Ignore),
            (Trigger::Released, Toggle, Recording, Action::Ignore),
            (Trigger::Released, PushToTalk, Idle, Action::Ignore),
            (Trigger::Released, PushToTalk, Recording, Action::Stop),
            (Trigger::Released, PushToTalk, Transcribing, Action::Ignore),
            (Trigger::Released, Toggle, Transcribing, Action::Ignore),
            (Trigger::Cancel, Toggle, Idle, Action::Ignore),
            (Trigger::Cancel, Toggle, Recording, Action::Cancel),
            (Trigger::Cancel, PushToTalk, Recording, Action::Cancel),
            (Trigger::Cancel, Toggle, Transcribing, Action::Busy),
        ];
        for (trigger, mode, phase, expected) in cases {
            assert_eq!(
                decide(trigger, mode, phase, true),
                expected,
                "{trigger:?} in {mode:?} while {phase:?}"
            );
        }
    }

    #[test]
    fn disabled_dictation_never_starts_but_can_still_stop() {
        for mode in [Toggle, PushToTalk] {
            assert_eq!(decide(Trigger::Pressed, mode, Idle, false), Action::Ignore);
            assert_eq!(decide(Trigger::Cancel, mode, Recording, false), Action::Cancel);
        }
        assert_eq!(decide(Trigger::Pressed, Toggle, Recording, false), Action::Stop);
        assert_eq!(decide(Trigger::Released, PushToTalk, Recording, false), Action::Stop);
    }
}
