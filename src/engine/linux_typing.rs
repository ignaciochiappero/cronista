//! Types dictated text into the focused window on Linux.
//!
//! The tool order mirrors Handy's `try_direct_typing_linux`
//! (<https://github.com/cjpais/Handy>, `src-tauri/src/clipboard.rs`, MIT licensed):
//! - Wayland on KDE Plasma: `kwtype` (KDE Fake Input protocol).
//! - Wayland elsewhere: `wtype` (not on KDE/GNOME, which lack `virtual-keyboard-v1`),
//!   then `dotool`, then `ydotool`.
//! - X11: `xdotool`, then `ydotool`.
//!
//! When none of those tools is installed (or all of them fail), the text is typed with
//! `enigo`, and as a last resort it is put on the clipboard and pasted with Ctrl+Shift+V,
//! which works in terminals as well as most editors. Both fallbacks use X11 XTest, so on
//! Wayland they only reach X11 (XWayland) windows.
//!
//! Security properties: external tools are spawned directly with an argument array (never
//! through a shell), the text always comes after `--`, and the caller passes text that was
//! already cleaned by `sanitize_dictation_text`, so no Enter or control key is ever sent.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

/// Time given to the user to let go of the hotkey modifiers before keystrokes are sent.
const MODIFIER_RELEASE_DELAY: Duration = Duration::from_millis(150);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypingTool {
    Kwtype,
    Wtype,
    Dotool,
    Ydotool,
    Xdotool,
}

impl TypingTool {
    pub fn binary(self) -> &'static str {
        match self {
            TypingTool::Kwtype => "kwtype",
            TypingTool::Wtype => "wtype",
            TypingTool::Dotool => "dotool",
            TypingTool::Ydotool => "ydotool",
            TypingTool::Xdotool => "xdotool",
        }
    }
}

/// The parts of the desktop session that decide which typing tool can work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SessionKind {
    pub wayland: bool,
    pub kde: bool,
    pub gnome: bool,
}

impl SessionKind {
    /// Reads `WAYLAND_DISPLAY`, `XDG_SESSION_TYPE`, `XDG_CURRENT_DESKTOP` and
    /// `KDE_SESSION_VERSION` through `var` (injectable for tests).
    pub fn from_vars(var: impl Fn(&str) -> Option<String>) -> Self {
        let wayland = var("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
            || var("XDG_SESSION_TYPE").is_some_and(|v| v.eq_ignore_ascii_case("wayland"));
        let desktop = var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_uppercase();
        let kde = desktop.contains("KDE") || var("KDE_SESSION_VERSION").is_some();
        let gnome = desktop.contains("GNOME");
        Self { wayland, kde, gnome }
    }

    pub fn current() -> Self {
        Self::from_vars(|name| std::env::var(name).ok())
    }
}

/// Returns the typing tools to try, in order, for `session`, keeping only those for which
/// `available` is true.
pub fn typing_candidates(
    session: SessionKind,
    available: impl Fn(TypingTool) -> bool,
) -> Vec<TypingTool> {
    let order: &[TypingTool] = if session.wayland {
        if session.kde {
            &[TypingTool::Kwtype, TypingTool::Dotool, TypingTool::Ydotool]
        } else if session.gnome {
            &[TypingTool::Dotool, TypingTool::Ydotool]
        } else {
            &[TypingTool::Wtype, TypingTool::Dotool, TypingTool::Ydotool]
        }
    } else {
        &[TypingTool::Xdotool, TypingTool::Ydotool]
    };
    order.iter().copied().filter(|&t| available(t)).collect()
}

/// Looks for an executable named `name` in the directories of a `PATH`-style string.
pub fn find_in_path(name: &str, path_var: &str) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    std::env::split_paths(path_var)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(name))
        .find(|candidate| {
            candidate
                .metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
}

fn installed_path(tool: TypingTool) -> Option<PathBuf> {
    find_in_path(tool.binary(), &std::env::var("PATH").unwrap_or_default())
}

/// Builds the stdin script dotool reads (one command per line). The text is already
/// sanitized to a single line, but line breaks are still guarded so a stray newline can
/// never turn the rest of the text into dotool commands.
pub fn dotool_script(text: &str) -> String {
    let line: String = text.chars().filter(|c| *c != '\n' && *c != '\r').collect();
    if line.is_empty() {
        String::new()
    } else {
        format!("type {line}\n")
    }
}

/// Time a typing tool always gets, whatever the text length (startup, short commands).
const TOOL_TIMEOUT: Duration = Duration::from_secs(5);
/// Extra time per typed character: the tools send one key event pair per character with a
/// small delay (ydotool defaults to 12 ms per key event), so long dictations take a while.
const PER_CHAR_TIMEOUT: Duration = Duration::from_millis(30);
/// Upper bound so a stuck tool is still killed in reasonable time.
const MAX_TOOL_TIMEOUT: Duration = Duration::from_secs(60);

/// How long a tool that types `text` one character at a time may run before it is killed.
fn typing_timeout(text: &str) -> Duration {
    let chars = u32::try_from(text.chars().count()).unwrap_or(u32::MAX);
    PER_CHAR_TIMEOUT
        .checked_mul(chars)
        .and_then(|extra| TOOL_TIMEOUT.checked_add(extra))
        .map_or(MAX_TOOL_TIMEOUT, |t| t.min(MAX_TOOL_TIMEOUT))
}
/// How long the clipboard keeps the dictated text before the previous content is restored.
const CLIPBOARD_RESTORE_DELAY: Duration = Duration::from_millis(500);

/// Why running an external typing tool did not succeed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolError {
    /// The tool never started, so nothing was typed and another method can be tried.
    NotStarted(String),
    /// The tool ran and then failed or timed out; it may have typed part of the text, so
    /// trying another method could type it twice.
    Failed(String),
}

impl ToolError {
    fn message(&self) -> &str {
        match self {
            ToolError::NotStarted(m) | ToolError::Failed(m) => m,
        }
    }
}

/// Runs `cmd` with optional `stdin` data, killing it after `timeout`. The child is always
/// reaped, whatever happens.
fn run_with_timeout(
    cmd: &mut Command,
    tool: &str,
    stdin: Option<&[u8]>,
    timeout: Duration,
) -> Result<(), ToolError> {
    use std::io::{Read, Write};
    let mut child = cmd
        .stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| ToolError::NotStarted(format!("failed to run {tool}: {e}")))?;
    let kill = |child: &mut std::process::Child| {
        let _ = child.kill();
        let _ = child.wait();
    };
    if let Some(data) = stdin {
        if let Some(mut pipe) = child.stdin.take() {
            if let Err(e) = pipe.write_all(data) {
                kill(&mut child);
                return Err(ToolError::Failed(format!("failed to write to {tool}: {e}")));
            }
        }
    }
    let deadline = std::time::Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if std::time::Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(20))
            }
            Ok(None) => {
                kill(&mut child);
                return Err(ToolError::Failed(format!(
                    "{tool} did not finish within {} s",
                    timeout.as_secs()
                )));
            }
            Err(e) => {
                kill(&mut child);
                return Err(ToolError::Failed(format!("failed to wait for {tool}: {e}")));
            }
        }
    };
    if status.success() {
        return Ok(());
    }
    // stderr can echo the dictated text, and `ToolError` messages are shown in desktop
    // notifications, so the details only go to the log.
    let mut stderr = String::new();
    if let Some(pipe) = child.stderr.take() {
        let _ = pipe.take(4096).read_to_string(&mut stderr);
    }
    eprintln!("cronista: dictation: {tool} failed ({status}): {}", stderr.trim());
    Err(ToolError::Failed(format!("{tool} could not type the text")))
}

/// Runs `tool` (resolved to the absolute path `bin`) to type `text`.
fn type_with_tool(tool: TypingTool, bin: &Path, text: &str) -> Result<(), ToolError> {
    let name = tool.binary();
    // Every tool types one character at a time, so the timeout scales with the text.
    let timeout = typing_timeout(text);
    match tool {
        TypingTool::Kwtype | TypingTool::Wtype => run_with_timeout(
            Command::new(bin).arg("--").arg(text),
            name,
            None,
            timeout,
        ),
        TypingTool::Ydotool => run_with_timeout(
            Command::new(bin).args(["type", "--"]).arg(text),
            name,
            None,
            timeout,
        ),
        TypingTool::Xdotool => {
            // xdotool waits 12 ms between keys by default; 1 ms keeps long dictations fast.
            let res = run_with_timeout(
                Command::new(bin)
                    .args(["type", "--clearmodifiers", "--delay", "1", "--"])
                    .arg(text),
                name,
                None,
                timeout,
            );
            // `--clearmodifiers` can leave a synthetic modifier latched if the user releases
            // it while xdotool is typing (see Handy #1817); release them unconditionally.
            let _ = run_with_timeout(
                Command::new(bin).arg("keyup").args([
                    "Control_L", "Control_R", "Shift_L", "Shift_R", "Alt_L", "Alt_R", "Super_L",
                    "Super_R",
                ]),
                name,
                None,
                TOOL_TIMEOUT,
            );
            res
        }
        TypingTool::Dotool => run_with_timeout(
            &mut Command::new(bin),
            name,
            Some(dotool_script(text).as_bytes()),
            timeout,
        ),
    }
}

/// How the text reached the focused window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypedVia {
    Tool(TypingTool),
    /// `enigo` keystrokes (X11 XTest).
    Enigo,
    /// Clipboard + Ctrl+Shift+V sent through `enigo` (X11 XTest).
    Clipboard,
}

impl TypedVia {
    /// On Wayland, X11 XTest input only reaches X11 (XWayland) windows, so success cannot be
    /// confirmed for native Wayland windows.
    pub fn unconfirmed_on(self, session: SessionKind) -> bool {
        session.wayland && !matches!(self, TypedVia::Tool(_))
    }
}

fn type_with_enigo(text: &str) -> Result<(), String> {
    use enigo::{Enigo, Keyboard, Settings};
    let mut enigo = Enigo::new(&Settings::default()).map_err(|e| format!("enigo: {e}"))?;
    enigo.text(text).map_err(|e| format!("enigo: {e}"))
}

/// Puts the previous clipboard text back when dropped, so every return path restores it.
///
/// It owns the `Clipboard` on purpose: on X11/Wayland the clipboard is served by the owning
/// process, so dropping it before the paste would empty the clipboard.
struct ClipboardRestore {
    clipboard: arboard::Clipboard,
    previous: Option<String>,
}

impl Drop for ClipboardRestore {
    fn drop(&mut self) {
        let _ = match self.previous.take() {
            Some(prev) => self.clipboard.set_text(prev),
            None => self.clipboard.clear(),
        };
    }
}

/// Pastes `text` through the clipboard, then puts the previous clipboard text back.
fn paste_with_clipboard(text: &str) -> Result<(), String> {
    use enigo::{Direction, Enigo, Key, Keyboard, Settings};
    // Created first, so the clipboard is never touched when keystrokes cannot be sent.
    let mut enigo = Enigo::new(&Settings::default()).map_err(|e| format!("enigo: {e}"))?;
    let mut clipboard = arboard::Clipboard::new().map_err(|e| format!("clipboard: {e}"))?;
    let previous = clipboard.get_text().ok();
    let mut guard = ClipboardRestore { clipboard, previous };
    guard
        .clipboard
        .set_text(text.to_string())
        .map_err(|e| format!("clipboard: {e}"))?;
    let pressed = enigo
        .key(Key::Control, Direction::Press)
        .and_then(|()| enigo.key(Key::Shift, Direction::Press))
        .and_then(|()| enigo.key(Key::Unicode('v'), Direction::Click));
    // Released whatever happened above, so no modifier is left latched.
    let released_shift = enigo.key(Key::Shift, Direction::Release);
    let released_control = enigo.key(Key::Control, Direction::Release);
    let res = pressed
        .and(released_shift)
        .and(released_control)
        .map_err(|e| format!("paste shortcut: {e}"));
    // Give the focused app time to read the clipboard before `guard` restores it.
    thread::sleep(CLIPBOARD_RESTORE_DELAY);
    res
}

/// Types `text` (already sanitized) into whatever window currently has keyboard focus.
///
/// External tools are tried in order while they fail to start. Once a tool has run and
/// failed, no other method is tried, because it may already have typed part of the text.
pub fn inject_text(text: &str) -> Result<TypedVia, String> {
    if text.is_empty() {
        return Ok(TypedVia::Enigo);
    }
    thread::sleep(MODIFIER_RELEASE_DELAY);

    let mut errors = Vec::new();
    for tool in typing_candidates(SessionKind::current(), |t| installed_path(t).is_some()) {
        let Some(bin) = installed_path(tool) else {
            continue;
        };
        match type_with_tool(tool, &bin, text) {
            Ok(()) => return Ok(TypedVia::Tool(tool)),
            Err(err @ ToolError::Failed(_)) => return Err(err.message().to_string()),
            Err(err) => {
                eprintln!("cronista: dictation: {}", err.message());
                errors.push(err.message().to_string());
            }
        }
    }
    match type_with_enigo(text) {
        Ok(()) => return Ok(TypedVia::Enigo),
        Err(e) => {
            eprintln!("cronista: dictation: {e}");
            errors.push(e);
        }
    }
    paste_with_clipboard(text)
        .map(|()| TypedVia::Clipboard)
        .map_err(|e| {
            errors.push(e);
            format!(
                "no typing method worked; install kwtype, wtype, ydotool, dotool or xdotool ({})",
                errors.join("; ")
            )
        })
}

/// Shows a desktop notification with `notify-send` when it is installed. Never blocks the
/// caller, never steals focus (notifications are non-activating), and is silently skipped
/// when no notification tool is available.
pub fn notify(summary: &str, body: &str) {
    let path = std::env::var("PATH").unwrap_or_default();
    let Some(bin) = find_in_path("notify-send", &path) else {
        return;
    };
    let summary = summary.to_string();
    let body = body.to_string();
    thread::spawn(move || {
        let _ = Command::new(bin)
            .args([
                "--app-name=Cronista",
                "--urgency=low",
                "--expire-time=2500",
                "--hint=boolean:transient:true",
                "--hint=string:x-canonical-private-synchronous:cronista-dictation",
                "--",
            ])
            .arg(summary)
            .arg(body)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env(pairs: &[(&str, &str)]) -> SessionKind {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        SessionKind::from_vars(|k| map.get(k).cloned())
    }

    const ALL: [TypingTool; 5] = [
        TypingTool::Kwtype,
        TypingTool::Wtype,
        TypingTool::Dotool,
        TypingTool::Ydotool,
        TypingTool::Xdotool,
    ];

    #[test]
    fn detects_kde_wayland() {
        let s = env(&[("WAYLAND_DISPLAY", "wayland-0"), ("XDG_CURRENT_DESKTOP", "KDE")]);
        assert_eq!(s, SessionKind { wayland: true, kde: true, gnome: false });
    }

    #[test]
    fn detects_wayland_from_session_type_and_kde_from_session_version() {
        let s = env(&[("XDG_SESSION_TYPE", "Wayland"), ("KDE_SESSION_VERSION", "6")]);
        assert!(s.wayland && s.kde && !s.gnome);
    }

    #[test]
    fn detects_x11_gnome() {
        let s = env(&[("XDG_SESSION_TYPE", "x11"), ("XDG_CURRENT_DESKTOP", "ubuntu:GNOME")]);
        assert_eq!(s, SessionKind { wayland: false, kde: false, gnome: true });
    }

    #[test]
    fn kde_wayland_prefers_kwtype_and_never_uses_wtype_or_xdotool() {
        let s = SessionKind { wayland: true, kde: true, gnome: false };
        assert_eq!(
            typing_candidates(s, |_| true),
            vec![TypingTool::Kwtype, TypingTool::Dotool, TypingTool::Ydotool]
        );
    }

    #[test]
    fn gnome_wayland_skips_wtype() {
        let s = SessionKind { wayland: true, kde: false, gnome: true };
        assert_eq!(
            typing_candidates(s, |_| true),
            vec![TypingTool::Dotool, TypingTool::Ydotool]
        );
    }

    #[test]
    fn other_wayland_prefers_wtype() {
        let s = SessionKind { wayland: true, kde: false, gnome: false };
        assert_eq!(
            typing_candidates(s, |_| true),
            vec![TypingTool::Wtype, TypingTool::Dotool, TypingTool::Ydotool]
        );
    }

    #[test]
    fn x11_prefers_xdotool_then_ydotool() {
        let s = SessionKind::default();
        assert_eq!(
            typing_candidates(s, |_| true),
            vec![TypingTool::Xdotool, TypingTool::Ydotool]
        );
    }

    #[test]
    fn unavailable_tools_are_filtered_out() {
        let s = SessionKind { wayland: true, kde: true, gnome: false };
        assert_eq!(
            typing_candidates(s, |t| t == TypingTool::Ydotool),
            vec![TypingTool::Ydotool]
        );
        assert!(typing_candidates(s, |_| false).is_empty());
        for tool in ALL {
            assert!(!tool.binary().is_empty());
        }
    }

    #[test]
    fn dotool_script_is_a_single_type_command() {
        assert_eq!(dotool_script("hola mundo"), "type hola mundo\n");
        assert_eq!(dotool_script("a\nkey enter\r"), "type akey enter\n");
        assert_eq!(dotool_script(""), "");
    }

    #[test]
    fn find_in_path_requires_an_executable_file() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("faketool");
        std::fs::write(&exe, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o644)).unwrap();
        let path_var = format!("relative/dir:{}", dir.path().display());
        assert_eq!(find_in_path("faketool", &path_var), None);
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(find_in_path("faketool", &path_var), Some(exe));
        assert_eq!(find_in_path("missing", &path_var), None);
    }

    #[test]
    fn a_tool_that_succeeds_is_ok() {
        assert_eq!(
            run_with_timeout(&mut Command::new("true"), "true", None, TOOL_TIMEOUT),
            Ok(())
        );
    }

    #[test]
    fn a_missing_tool_did_not_start_so_fallback_is_safe() {
        let err = run_with_timeout(
            &mut Command::new("/nonexistent/cronista-tool"),
            "tool",
            None,
            TOOL_TIMEOUT,
        )
        .unwrap_err();
        assert!(matches!(err, ToolError::NotStarted(_)), "{err:?}");
    }

    #[test]
    fn a_tool_that_ran_and_failed_reports_a_generic_failure_without_stderr() {
        // Tool stderr can echo the dictated text, and the message ends up in a desktop
        // notification, so it is only logged.
        let err = run_with_timeout(
            Command::new("sh").args(["-c", "echo secret dictation >&2; exit 3"]),
            "sh",
            None,
            TOOL_TIMEOUT,
        )
        .unwrap_err();
        assert!(matches!(&err, ToolError::Failed(m) if m.contains("sh")), "{err:?}");
        assert!(!err.message().contains("secret"), "{err:?}");
    }

    #[test]
    fn typing_timeout_grows_with_text_length_up_to_a_cap() {
        assert_eq!(typing_timeout(""), TOOL_TIMEOUT);
        assert_eq!(typing_timeout("ab"), TOOL_TIMEOUT + PER_CHAR_TIMEOUT * 2);
        // Counted in characters, not bytes.
        assert_eq!(typing_timeout("ñé"), typing_timeout("ab"));
        assert!(typing_timeout(&"a".repeat(1000)) > typing_timeout(&"a".repeat(100)));
        assert_eq!(typing_timeout(&"a".repeat(1_000_000)), MAX_TOOL_TIMEOUT);
    }

    #[test]
    fn a_hung_tool_is_killed_after_the_timeout() {
        let started = std::time::Instant::now();
        let err = run_with_timeout(
            Command::new("sleep").arg("10"),
            "sleep",
            None,
            Duration::from_millis(200),
        )
        .unwrap_err();
        assert!(matches!(&err, ToolError::Failed(m) if m.contains("did not finish")));
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn stdin_is_delivered_to_the_tool() {
        let ok = run_with_timeout(
            Command::new("sh").args(["-c", "read line; [ \"$line\" = \"type hi\" ]"]),
            "sh",
            Some(dotool_script("hi").as_bytes()),
            TOOL_TIMEOUT,
        );
        assert_eq!(ok, Ok(()));
    }

    #[test]
    fn x11_fallbacks_are_unconfirmed_only_on_wayland() {
        let wayland = SessionKind { wayland: true, kde: true, gnome: false };
        let x11 = SessionKind::default();
        assert!(TypedVia::Enigo.unconfirmed_on(wayland));
        assert!(TypedVia::Clipboard.unconfirmed_on(wayland));
        assert!(!TypedVia::Tool(TypingTool::Kwtype).unconfirmed_on(wayland));
        assert!(!TypedVia::Enigo.unconfirmed_on(x11));
    }
}
