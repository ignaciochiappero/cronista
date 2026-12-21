//! Single-instance control channel for Linux (`cronista --toggle-dictation`).
//!
//! Wayland compositors do not let regular clients grab global shortcuts, so the
//! Wayland-native way to start dictation is a desktop shortcut (KDE / GNOME custom
//! shortcut) that runs `cronista --toggle-dictation`. That short-lived process connects to
//! the running instance over a per-user Unix domain socket and asks it to toggle.
//!
//! Security properties:
//! - The socket lives in `$XDG_RUNTIME_DIR` (a per-user `0700` tmpfs managed by logind).
//!   When that is unavailable it falls back to `<data_dir>/run`, created with mode `0700`.
//! - The socket file itself is set to `0600`, so only the owning user can connect.
//! - The protocol is a single fixed ASCII command per connection; anything else is
//!   rejected. No paths, arguments, or text are ever accepted from the socket.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

const SOCKET_NAME: &str = "cronista.sock";
const TOGGLE_DICTATION: &str = "toggle-dictation";
const REPLY_OK: &str = "ok";
const MAX_MESSAGE_BYTES: u64 = 64;
const ACCEPT_ERROR_BACKOFF: Duration = Duration::from_millis(100);

/// A command another Cronista process can send to the running instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IpcCommand {
    ToggleDictation,
}

impl IpcCommand {
    fn wire_name(self) -> &'static str {
        match self {
            IpcCommand::ToggleDictation => TOGGLE_DICTATION,
        }
    }
}

/// Parses one request line. Surrounding whitespace is ignored; anything unknown is rejected.
pub fn parse_message(line: &str) -> Option<IpcCommand> {
    match line.trim() {
        TOGGLE_DICTATION => Some(IpcCommand::ToggleDictation),
        _ => None,
    }
}

/// Resolves the socket location: `$XDG_RUNTIME_DIR/cronista.sock` when the runtime dir is
/// set to an absolute path, otherwise `<fallback_dir>/cronista.sock`.
pub fn socket_path_from(runtime_dir: Option<&str>, fallback_dir: &Path) -> PathBuf {
    match runtime_dir.map(str::trim) {
        Some(dir) if !dir.is_empty() && Path::new(dir).is_absolute() => Path::new(dir).join(SOCKET_NAME),
        _ => fallback_dir.join(SOCKET_NAME),
    }
}

fn fallback_dir() -> PathBuf {
    crate::paths::data_dir().join("run")
}

/// The socket path for the current user.
pub fn socket_path() -> PathBuf {
    let runtime = std::env::var("XDG_RUNTIME_DIR").ok();
    socket_path_from(runtime.as_deref(), &fallback_dir())
}

/// Sends `cmd` to the running instance and waits for its acknowledgement.
pub fn send_command(cmd: IpcCommand) -> Result<(), String> {
    send_command_to(&socket_path(), cmd)
}

/// Sends `cmd` to the instance listening on `path`.
pub fn send_command_to(path: &Path, cmd: IpcCommand) -> Result<(), String> {
    let mut stream = UnixStream::connect(path).map_err(|e| {
        format!(
            "Cronista is not running (could not connect to {}: {e}). Start Cronista first.",
            path.display()
        )
    })?;
    let timeout = Some(Duration::from_secs(3));
    let _ = stream.set_read_timeout(timeout);
    let _ = stream.set_write_timeout(timeout);
    stream
        .write_all(format!("{}\n", cmd.wire_name()).as_bytes())
        .map_err(|e| format!("Failed to send command to Cronista: {e}"))?;
    let mut reply = String::new();
    BufReader::new((&stream).take(MAX_MESSAGE_BYTES))
        .read_line(&mut reply)
        .map_err(|e| format!("Cronista did not acknowledge the command: {e}"))?;
    if reply.trim() == REPLY_OK {
        Ok(())
    } else {
        Err(format!("Cronista rejected the command: {}", reply.trim()))
    }
}

/// Creates the fallback socket directory with mode `0700`. An existing directory must be
/// owned by the current user and is reset to `0700`, so another account cannot pre-create
/// it and watch or replace the socket.
fn ensure_private_dir(dir: &Path) -> Result<(), String> {
    use std::os::unix::fs::MetadataExt;
    match std::fs::metadata(dir) {
        Ok(meta) if meta.is_dir() => {
            let me = current_uid()?;
            if meta.uid() != me {
                return Err(format!(
                    "{} is owned by another user (uid {}); refusing to use it",
                    dir.display(),
                    meta.uid()
                ));
            }
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
                .map_err(|e| format!("chmod {} failed: {e}", dir.display()))
        }
        Ok(_) => Err(format!("{} exists and is not a directory", dir.display())),
        Err(_) => std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
            .map_err(|e| format!("create {} failed: {e}", dir.display())),
    }
}

/// The real uid of this process (owner of `/proc/self`), without a libc dependency.
fn current_uid() -> Result<u32, String> {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata("/proc/self")
        .map(|m| m.uid())
        .map_err(|e| format!("could not determine the current user: {e}"))
}

/// Identity of the socket file this server created, so `Drop` never deletes a socket that
/// a newer instance bound at the same path.
fn file_identity(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    std::fs::symlink_metadata(path).ok().map(|m| (m.dev(), m.ino()))
}

/// Listens on the per-user socket and forwards valid commands to a handler.
/// The socket file is removed when the server is dropped.
pub struct IpcServer {
    path: PathBuf,
    identity: Option<(u64, u64)>,
    stopped: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}

impl IpcServer {
    /// Listens on the per-user socket (see [`socket_path`]); the fallback directory is
    /// created privately when `$XDG_RUNTIME_DIR` is unavailable.
    pub fn start(handler: Arc<dyn Fn(IpcCommand) + Send + Sync>) -> Result<Self, String> {
        let path = socket_path();
        if path.parent() == Some(fallback_dir().as_path()) {
            ensure_private_dir(&fallback_dir())?;
        }
        Self::start_at(path, handler)
    }

    /// Listens on `path`. Refuses when another instance is listening there; a stale socket
    /// file left by a crashed instance is replaced.
    pub fn start_at(
        path: PathBuf,
        handler: Arc<dyn Fn(IpcCommand) + Send + Sync>,
    ) -> Result<Self, String> {
        if std::fs::symlink_metadata(&path).is_ok() {
            // A live socket means another instance owns it; never steal it.
            if UnixStream::connect(&path).is_ok() {
                return Err(format!(
                    "another Cronista instance is already listening on {}",
                    path.display()
                ));
            }
            std::fs::remove_file(&path)
                .map_err(|e| format!("remove stale socket {} failed: {e}", path.display()))?;
        }
        let listener =
            UnixListener::bind(&path).map_err(|e| format!("bind {} failed: {e}", path.display()))?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
            .map_err(|e| format!("chmod {} failed: {e}", path.display()))?;
        let identity = file_identity(&path);

        let stopped = Arc::new(AtomicBool::new(false));
        let stopped_thread = Arc::clone(&stopped);
        let thread = thread::Builder::new()
            .name("cronista-ipc".into())
            .spawn(move || {
                for conn in listener.incoming() {
                    if stopped_thread.load(Ordering::SeqCst) {
                        break;
                    }
                    match conn {
                        Ok(stream) => handle_connection(stream, &handler),
                        // e.g. EMFILE: back off instead of spinning on the error.
                        Err(_) => thread::sleep(ACCEPT_ERROR_BACKOFF),
                    }
                }
            })
            .map_err(|e| format!("spawn ipc thread failed: {e}"))?;
        Ok(Self {
            path,
            identity,
            stopped,
            thread: Some(thread),
        })
    }
}

fn handle_connection(stream: UnixStream, handler: &Arc<dyn Fn(IpcCommand) + Send + Sync>) {
    let timeout = Some(Duration::from_secs(2));
    let _ = stream.set_read_timeout(timeout);
    let _ = stream.set_write_timeout(timeout);
    let mut line = String::new();
    if BufReader::new((&stream).take(MAX_MESSAGE_BYTES))
        .read_line(&mut line)
        .is_err()
    {
        return;
    }
    match parse_message(&line) {
        Some(cmd) => {
            let _ = (&stream).write_all(format!("{REPLY_OK}\n").as_bytes());
            handler(cmd);
        }
        None => {
            let _ = (&stream).write_all(b"unknown command\n");
        }
    }
}

impl Drop for IpcServer {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::SeqCst);
        // Wake the blocking accept loop first (the path must still exist to connect), so
        // the thread observes `stopped`, exits and closes the listener.
        let woke = UnixStream::connect(&self.path).is_ok();
        if self.identity.is_some() && file_identity(&self.path) == self.identity {
            let _ = std::fs::remove_file(&self.path);
        }
        if let Some(handle) = self.thread.take() {
            if woke {
                let _ = handle.join();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_toggle_command_with_whitespace() {
        assert_eq!(parse_message("toggle-dictation\n"), Some(IpcCommand::ToggleDictation));
        assert_eq!(parse_message("  toggle-dictation\r\n"), Some(IpcCommand::ToggleDictation));
    }

    #[test]
    fn rejects_unknown_or_empty_commands() {
        assert_eq!(parse_message(""), None);
        assert_eq!(parse_message("toggle"), None);
        assert_eq!(parse_message("toggle-dictation extra"), None);
        assert_eq!(parse_message("TOGGLE-DICTATION"), None);
    }

    #[test]
    fn socket_path_prefers_absolute_runtime_dir() {
        let fallback = Path::new("/home/u/.local/share/cronista/run");
        assert_eq!(
            socket_path_from(Some("/run/user/1000"), fallback),
            PathBuf::from("/run/user/1000/cronista.sock")
        );
    }

    #[test]
    fn socket_path_falls_back_when_runtime_dir_missing_or_relative() {
        let fallback = Path::new("/home/u/.local/share/cronista/run");
        let expected = PathBuf::from("/home/u/.local/share/cronista/run/cronista.sock");
        assert_eq!(socket_path_from(None, fallback), expected);
        assert_eq!(socket_path_from(Some(""), fallback), expected);
        assert_eq!(socket_path_from(Some("relative/dir"), fallback), expected);
    }

    #[test]
    fn wire_name_round_trips() {
        assert_eq!(
            parse_message(IpcCommand::ToggleDictation.wire_name()),
            Some(IpcCommand::ToggleDictation)
        );
    }

    use std::sync::Mutex;

    type Handler = Arc<dyn Fn(IpcCommand) + Send + Sync>;

    fn recording_handler() -> (Arc<Mutex<Vec<IpcCommand>>>, Handler) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&seen);
        (seen, Arc::new(move |cmd| sink.lock().unwrap().push(cmd)))
    }

    /// The server acknowledges before it runs the handler, so a slow handler never delays
    /// the CLI; a command can therefore land a moment after `send_command_to` returns.
    fn wait_for_commands(seen: &Mutex<Vec<IpcCommand>>, count: usize) {
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while seen.lock().unwrap().len() < count && std::time::Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn round_trip_delivers_the_command_over_a_private_socket() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SOCKET_NAME);
        let (seen, handler) = recording_handler();
        let server = IpcServer::start_at(path.clone(), handler).unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        send_command_to(&path, IpcCommand::ToggleDictation).unwrap();
        wait_for_commands(&seen, 1);
        assert_eq!(*seen.lock().unwrap(), vec![IpcCommand::ToggleDictation]);
        drop(server);
    }

    #[test]
    fn unknown_commands_are_rejected_and_not_forwarded() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SOCKET_NAME);
        let (seen, handler) = recording_handler();
        let _server = IpcServer::start_at(path.clone(), handler).unwrap();
        let mut stream = UnixStream::connect(&path).unwrap();
        stream.write_all(b"rm -rf /\n").unwrap();
        let mut reply = String::new();
        BufReader::new(&stream).read_line(&mut reply).unwrap();
        assert_eq!(reply.trim(), "unknown command");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[test]
    fn a_stale_socket_is_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SOCKET_NAME);
        drop(UnixListener::bind(&path).unwrap()); // leaves a socket file nobody listens on
        assert!(path.exists());
        let (seen, handler) = recording_handler();
        let _server = IpcServer::start_at(path.clone(), handler).unwrap();
        send_command_to(&path, IpcCommand::ToggleDictation).unwrap();
        wait_for_commands(&seen, 1);
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[test]
    fn a_live_socket_is_never_taken_over() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SOCKET_NAME);
        let (_, first_handler) = recording_handler();
        let _first = IpcServer::start_at(path.clone(), first_handler).unwrap();
        let (_, second_handler) = recording_handler();
        let err = IpcServer::start_at(path.clone(), second_handler).err().unwrap();
        assert!(err.contains("already listening"), "{err}");
    }

    #[test]
    fn dropping_the_server_stops_the_listener_and_removes_the_socket() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SOCKET_NAME);
        let (_, handler) = recording_handler();
        let server = IpcServer::start_at(path.clone(), handler).unwrap();
        drop(server); // joins the accept thread, so this returning proves it woke up
        assert!(!path.exists());
        assert!(send_command_to(&path, IpcCommand::ToggleDictation).is_err());
    }

    #[test]
    fn drop_leaves_a_socket_that_another_instance_rebound() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SOCKET_NAME);
        let (_, handler) = recording_handler();
        let mut old = IpcServer::start_at(path.clone(), handler).unwrap();
        // Simulate a newer instance replacing the file at the same path.
        std::fs::remove_file(&path).unwrap();
        let newer = UnixListener::bind(&path).unwrap();
        old.thread.take(); // the old accept thread can no longer be woken through the path
        drop(old);
        assert!(path.exists(), "the newer instance's socket must survive");
        drop(newer);
    }

    #[test]
    fn private_dir_is_created_with_mode_0700_and_tightened_when_present() {
        let dir = tempfile::tempdir().unwrap();
        let run = dir.path().join("run");
        ensure_private_dir(&run).unwrap();
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&run), 0o700);
        std::fs::set_permissions(&run, std::fs::Permissions::from_mode(0o755)).unwrap();
        ensure_private_dir(&run).unwrap();
        assert_eq!(mode(&run), 0o700);
    }
}
