# Security

Cronista records your screen and what is said. This document describes its architecture, threat model, network activity, local storage, external processes, and known limits as implemented in **Cronista 1.3.0** (native Rust), so users, enterprise security teams, and Microsoft Store reviewers can verify every claim directly against the source code.

## Supported versions & reporting a vulnerability

| Version | Status |
|---------|--------|
| `1.x` (native Rust) | Supported — security fixes are released for the latest version only (`1.3.0+` recommended) |
| `<= 0.8.x` (legacy Python / WebView2) | End of life — no longer maintained |

Please report vulnerabilities privately rather than opening a public issue: use **Report a vulnerability** in the **Security** tab of this repository.

## In short

| Question | Answer |
|----------|--------|
| Does it send anything over the network? | No audio, video, transcripts, telemetry, crash reports, update checks, or analytics ever leave your machine. There are no accounts and no cloud APIs. The only outbound HTTPS requests are optional, user-initiated one-time downloads of the local speech runtime/models, all pinned to immutable URLs/commits and SHA-256 verified (see [Network activity & downloaded components](#network-activity--downloaded-components)). |
| What does it record? | Only between pressing **Record** and **Stop** (max 4 hours per session): in **Screen + Audio** mode, your entire primary monitor, your chosen microphone, and—when **Computer sound** is enabled—all system audio output; in **Audio only** mode, only microphone and optional system audio (no screen capture). |
| Does it read other files? | Only audio/video files you explicitly drop onto the window or select in the native Windows file dialog (**Transcribe a file**). Cronista reads those files in place with FFmpeg restricted to local files (`-protocol_whitelist file`), and never modifies, moves, copies, or deletes them. |
| Does it open network ports, run a web browser, or spawn a shell (`cmd.exe`)? | No. Cronista 1.3.0 is a standalone native Rust desktop executable (`eframe`/`egui`). It embeds no web browser/WebView2, listens on no TCP/UDP ports, and never invokes `cmd.exe` or PowerShell. |
| Does it need administrator rights? | No. Both the Inno Setup installer (`PrivilegesRequired=lowest`) and the Microsoft Store MSIX package install per-user without elevation. |
| Is the installer or executable code-signed? | The GitHub Release `.exe` / `.zip` is not yet Authenticode-signed (verify `SHA256SUMS.txt` or build from source). Microsoft Store MSIX packages (`msix/`) are signed by Microsoft upon Store certification. |

## Architecture & defense-in-depth controls

Cronista 1.0 was rewritten from scratch as a single native Rust binary (`Cronista.exe`), eliminating the legacy Python runtime, PyInstaller bootloader, pywebview bridge, and Microsoft Edge WebView2 surface.

- **UI & rendering:** Native GPU-accelerated immediate-mode UI (`eframe` / `egui` over `glow`). No HTML/DOM parsing, no JavaScript execution, no IPC bridge from web content, and no external resources loaded by the UI.
- **Process DLL search-order hardening (`src/main.rs`):** On startup, `Cronista.exe` calls `SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_DEFAULT_DIRS)` so Windows restricts implicit DLL loading strictly to the application directory and `System32` (closing CWD and `PATH` DLL preloading attacks).
- **No shell command execution (`src/controller.rs`):** Opening a recorded/imported media file (**Play**), opening the recordings folder, and revealing files in Explorer (**Show in folder**) use native Win32 Shell APIs directly (`ShellExecuteW` and `SHOpenFolderAndSelectItems`)—never `cmd.exe` or `explorer.exe` CLI parsing. Filenames containing shell metacharacters (`&`, `|`, `^`, `%`, `,`, `;`, quotes, spaces, or Unicode) cannot inject commands or arguments. Furthermore, `is_allowed_media_path` enforces an audio/video extension allowlist (`MEDIA_EXTENSIONS`), regular-file validation, URI rejection (`://`), and NTFS Alternate Data Stream (`:`) rejection on both import, **Play**, and subtitle burning.
- **Owner-only audio Named Pipes (`src/engine/audio_sources.rs`):** Raw WASAPI microphone and loopback audio streams are transferred to `ffmpeg.exe` over per-session pipes `\\.\pipe\cronista-<pid>-<12-hex-chars>` created with `PIPE_ACCESS_OUTBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE | PIPE_REJECT_REMOTE_CLIENTS` and an explicit Win32 DACL (`D:(A;;GA;;;OW)(A;;GA;;;SY)` via `ConvertStringSecurityDescriptorToSecurityDescriptorW`) granting access strictly to the current user owner and `SYSTEM` (blocking other local users and sandboxed processes from eavesdropping).
- **FFmpeg isolation & option-injection defense (`src/importer.rs`, `src/subtitles.rs`, `src/engine/ffmpeg_locator.rs`):** All FFmpeg invocations pass arguments directly via `argv` (`Command::new`) with `CREATE_NO_WINDOW` and no shell. Media probing, decoding, and subtitle burning restrict FFmpeg to `-protocol_whitelist file` / `file,pipe` (blocking SSRF and external file reads from crafted HLS/container playlists), canonicalize input paths so leading `-` or protocol-like prefixes cannot be misparsed, and sanitize subtitle output filenames (`safe_subtitled_filename`). `PATH` lookup skips relative/non-absolute entries.
- **Database safety & secure deletion (`src/library.rs`):** Local history uses bundled SQLite (`rusqlite`) with FTS5 full-text search, `PRAGMA secure_delete = ON` (overwriting deleted transcript pages with zeros immediately on disk), and `PRAGMA foreign_keys = ON`. All queries use parameterized bindings (`params!`), and every FTS5 search token is quoted and escaped (`sanitize_fts_query`).
- **Path containment safeguards (`src/controller.rs`, `src/downloads.rs`):** Deleting, exporting Word/PDF, burning subtitles, updating speaker labels on disk, and revealing fallback folders all enforce `is_direct_child_dir` (canonicalized `folder.parent() == Some(Videos\Cronista)`), preventing arbitrary file writes or deletions even if `library.db` were tampered with. Imported external media (`kind = 'audio' | 'video'`) is never modified or deleted. Downloads reject any filename containing path separators, `..`, or `:`.
- **Document, subtitle & settings safety (`src/export.rs`, `src/subtitles.rs`, `src/settings.rs`):** Word (`.docx`) exports XML-escape all titles, dates, speaker labels, and transcript text (`xml_escape`); ASS subtitle generation strips override/control characters (`{`, `}`, `\`); speaker labels are whitespace-collapsed and capped at 40 characters; `settings.json` is written atomically via temp file + rename.
- **Automated CI & dependency auditing (`.github/workflows/ci.yml`, `.github/dependabot.yml`):** Every push/PR and a daily scheduled run execute `cargo test` (including security regression tests), live HTTP `HEAD` verification of all model/runtime mirror URLs (checking HTTP `200` + exact `Content-Length`), `cargo clippy`, and `cargo audit` against `Cargo.lock`, alongside Dependabot updates.
- **Global voice dictation safety (`src/engine/dictation.rs`):** System-wide voice typing uses OS-managed `RegisterHotKey` (`MOD_NOREPEAT`) rather than a global `WH_KEYBOARD_LL` keyboard hook (so Cronista never intercepts general typing). The floating pill HUD uses `WS_EX_NOACTIVATE` so it never steals focus from terminals or IDEs, and `sanitize_dictation_text` strips `\r`, `\n`, `\t`, and all control characters before calling `SendInput` (`KEYEVENTF_UNICODE`) so voice input can never accidentally press Enter or submit an unreviewed shell command.
- **Memory safety & `unsafe` FFI boundary:** All parsing, HTTP transfers, SHA-256 hashing, SQLite access, ZIP/OOXML/PDF export, audio DSP/FFT, and UI code are written in safe Rust. `unsafe` blocks are strictly confined to eight Win32 OS interop locations:
  - `src/main.rs` — `SetDefaultDllDirectories` (DLL search-order hardening on startup).
  - `src/controller.rs` — `ShellExecuteW` and `ILCreateFromPathW` / `SHOpenFolderAndSelectItems` / `ILFree`.
  - `src/engine/dictation.rs` — `RegisterHotKey`, `SendInput` (`KEYEVENTF_UNICODE` after stripping control/newline chars), `Shell_NotifyIconW` (system tray icon), and a non-activating GDI/DWM floating pill HUD (`WS_EX_NOACTIVATE`).
  - `src/engine/wasapi.rs` — Windows COM / WASAPI microphone and loopback audio capture.
  - `src/engine/audio_sources.rs` — Win32 named pipes with explicit SDDL DACL (`ConvertStringSecurityDescriptorToSecurityDescriptorW`, `CreateNamedPipeW`, overlapped I/O) and `QueryPerformanceCounter`.
  - `src/engine/recorders.rs` — `EnumDisplayMonitors` and a temporary 1×1 pixel window used to flush `gfxcapture` on a static screen when stopping.
  - `src/engine/stt.rs` — `GetProcessMemoryInfo` to display local process working-set RAM in the status bar.
  - `src/ui/app.rs` — `DwmSetWindowAttribute` (Windows 11 rounded corners) and `GetMonitorInfoW` / `SetWindowPos` (centering the window inside the monitor work area).

## Network activity & downloaded components

Cronista makes **zero** network connections on startup, during recording, during local transcription, or during export. All outbound HTTP requests in the codebase pass through `src/downloads.rs` (`ureq` over HTTPS with `User-Agent: Cronista`) and occur **only** when the user explicitly initiates a one-time setup or quality download. In release builds, `downloads.rs` enforces `https://` on every candidate URL (primary and fallbacks) and on the final post-redirect URL. Every downloaded file is served primarily from this repository's immutable first-party mirror release (`models-v1`) with automatic failover to pinned upstream Hugging Face / PyPI URLs, and **must match both its exact byte size and hardcoded SHA-256 digest** before promotion; mismatched, truncated, or unhashed `.part` files are deleted immediately and trigger fallback to the next mirror. Speech models are hash-checked again the first time they are loaded in each run, so a model file swapped on disk after its download is removed instead of being parsed, and downloaded again on the next start. Models are only read from Cronista's own folders.

| Component | Trigger | Primary Mirror & Pinned Fallbacks | Files & Size | Destination | Integrity check (`src/engine/stt.rs`, `src/downloads.rs`) |
|-----------|---------|-----------------------------------|--------------|-------------|-----------------------------------------------------------|
| **ONNX Runtime** (`onnxruntime.dll`, `onnxruntime_providers_shared.dll`) | Clicking the speech-engine download button (only if not already bundled in the MSIX / install directory) | Primary: `github.com/ignaciochiappero/cronista/releases/download/models-v1/onnxruntime-1.32.0-cp312-cp312-win_amd64.whl`<br>Fallback: `files.pythonhosted.org/packages/a9/3e/.../onnxruntime-1.32.0-cp312-cp312-win_amd64.whl` | 1 wheel (`16,698,767` bytes); only the two DLLs are extracted (Zip-Slip-safe) and the wheel is deleted | `%LOCALAPPDATA%\Cronista\runtime\` | HTTPS-only + multi-mirror failover + **exact byte size & hardcoded SHA-256** |
| **Parakeet TDT 0.6B v3** (int8 ONNX, default **Medium-low** / live STT) | Clicking the speech-engine download button (only if not already present locally) | Primary: `github.com/ignaciochiappero/cronista/releases/download/models-v1/parakeet-v3-*`<br>Fallbacks: `huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx/resolve/onnx-asr-v0.13` and pinned commit `96a516af` | 5 files (`config.json`, `vocab.txt`, `nemo128.onnx`, `decoder_joint-model.int8.onnx`, `encoder-model.int8.onnx`; `670,619,803` bytes total) | `%LOCALAPPDATA%\Cronista\models\parakeet-tdt-0.6b-v3\` | HTTPS-only + multi-mirror failover + **exact byte size & hardcoded SHA-256** per file |
| **Canary 1B v2** (int8 ONNX, optional **High** transcription quality) | Selecting **High** transcription quality | Primary: `github.com/ignaciochiappero/cronista/releases/download/models-v1/canary-1b-v2-*`<br>Fallback: `huggingface.co/istupakov/canary-1b-v2-onnx/resolve/5ebc1520cef7b6b318b3526ad17adbfe00bc1bfc` | 4 files (`config.json`, `vocab.txt`, `decoder-model.int8.onnx`, `encoder-model.int8.onnx`; `1,029,326,602` bytes total) | `%LOCALAPPDATA%\Cronista\models\canary-1b-v2\` | HTTPS-only + multi-mirror failover + **exact byte size & hardcoded SHA-256** per file |

## What it stores (data at rest)

| Location | Contents | Lifecycle & Retention |
|----------|----------|-----------------------|
| `Videos\Cronista\<YYYY-MM-DD_HH-MM-SS>\` | One folder per recording or imported file: `recording.mp4` (**Screen + Audio**) or `recording.m4a` (**Audio only**), `transcript.srt`, `transcript.txt`, `recorder.log` (FFmpeg technical diagnostics only, never spoken words), `speakers.m4a` (when both the microphone and computer sound are recorded: each one's 16 kHz audio as its own AAC stream, so the recording can be transcribed again per speaker), plus on-demand exports (`transcript.docx`, `transcript.pdf`, `recording-subtitled.mp4`, or `<name>-subtitled.mp4`). Temporary intermediates (`screen.mp4`, `audio.m4a`, `audio-16k*.f32`, `subtitles.ass`) are deleted automatically when each step completes or is canceled. | Kept until deleted via **Delete** in the app or removed manually. Preserved across app uninstall. |
| `%LOCALAPPDATA%\Cronista\library.db` | SQLite database (+ FTS5 index, `PRAGMA secure_delete = ON`) storing entry metadata, paths, speaker labels, `kind`, full transcript, and timestamped segments. | Preserved across app uninstall so user history is not lost. Deleted rows are zeroed immediately; delete the file manually to wipe all history. |
| `%LOCALAPPDATA%\Cronista\preview\` | Temporary decoded 16 kHz audio (`*.f32`) of the file open in the **Choose parts first** editor, used for its waveform and playback. The media file itself is never modified. | Deleted when the editor closes. |
| `%LOCALAPPDATA%\Cronista\settings.json` | User preferences only (microphone device ID, video/STT quality, toggles, labels, theme, language, idle unload timeout), written atomically. | Preserved across app uninstall. |
| `%LOCALAPPDATA%\Cronista\models\` | Downloaded local ONNX speech models (`parakeet-tdt-0.6b-v3\` and optional `canary-1b-v2\`). | Deleted automatically by the uninstaller (`[UninstallDelete]` in `installer/cronista.iss`). |
| `%LOCALAPPDATA%\Cronista\runtime\` | Extracted ONNX Runtime DLLs (`onnxruntime.dll`, `onnxruntime_providers_shared.dll`), if downloaded by a non-Store build. | Deleted automatically by the uninstaller (`[UninstallDelete]` in `installer/cronista.iss`). |

- **Encryption at rest:** Cronista does not encrypt recordings, transcripts, `library.db`, or `settings.json`. Access control relies on Windows user-profile NTFS permissions and OS disk encryption (e.g., BitLocker).
- **In-memory model lifecycle:** Speech models load lazily on demand and are unloaded from RAM after idle timeout (default 60 s) or immediately after a recording/import finishes; in **High** quality mode, Parakeet is dropped before Canary is loaded.

## External programs, IPC & dynamic libraries

| Component | Purpose | Invocation / Isolation | Network |
|-----------|---------|------------------------|---------|
| `ffmpeg.exe` | Capturing the primary display (`gfxcapture` + H.264 via hardware `h264_mf`, falling back to Media Foundation software or OpenH264 when a one-frame probe of an encoder fails), mixing/encoding audio, muxing `recording.mp4`, burning ASS subtitles, probing/decoding imported media, and grabbing preview frames and thumbnails for the **Choose parts first** editor | Resolved first from `<exe_dir>\ffmpeg\ffmpeg.exe` / `<exe_dir>\ffmpeg.exe` (used by Microsoft Store MSIX packages), then absolute `PATH` entries and standard Windows install directories. Launched directly via `Command::new` (`argv`, no shell, `CREATE_NO_WINDOW`) with `-protocol_whitelist file` / `file,pipe` on media import and subtitle burning. | None |
| Windows Named Pipes | Streaming raw 48 kHz WASAPI microphone and loopback audio from Cronista to `ffmpeg.exe` | Per-session pipe `\\.\pipe\cronista-<pid>-<12-hex-chars>` with `PIPE_ACCESS_OUTBOUND \| FILE_FLAG_FIRST_PIPE_INSTANCE \| PIPE_REJECT_REMOTE_CLIENTS` and explicit Owner+`SYSTEM` DACL (`D:(A;;GA;;;OW)(A;;GA;;;SY)`). | None |
| `onnxruntime.dll` | Local CPU inference for Parakeet TDT and Canary ONNX models | Loaded dynamically (`ort` `load-dynamic`) strictly from `<exe_dir>`, `<exe_dir>\runtime`, or `%LOCALAPPDATA%\Cronista\runtime` in release builds (never from CWD or environment variables in release). | None |
| Windows Shell (`ShellExecuteW` / `SHOpenFolderAndSelectItems`) | **Play** validated media files, **Show in folder**, and **Open recordings folder** | Direct Win32 Shell API calls in-process with zero `cmd.exe` or CLI parsing; **Play** validates `is_allowed_media_path` first. | Whatever the user's chosen media player does |
| Windows audio output (WASAPI, shared mode) | Playing the decoded preview audio in the **Choose parts first** editor | In-process render client on the default output device; reads only the temporary preview file. | None |
| Windows Clipboard & File Dialog | **Copy text** and **Transcribe a file** | Native Win32 APIs in-process via `arboard` and `rfd` (no `clip.exe` subprocess). | None |
| Linux dictation typing tools and `notify-send` | Typing the dictated text into the focused window; optional notifications (which never contain the dictated text) | Tools and their order are listed in [README.md](README.md#linux). Resolved from absolute `PATH` entries, run via `Command::new` with an argument array (`--` before the text, no shell) and killed after 5 s. | None |
| Linux dictation trigger socket (`$XDG_RUNTIME_DIR/cronista.sock`) | `cronista --toggle-dictation` from a desktop shortcut | Unix socket created with mode `0600` in the per-user runtime directory (fallback: `~/.local/share/cronista/run/`, mode `0700`); it accepts only the literal `toggle-dictation` command. `SIGUSR2` from the same user also toggles dictation. | None |

## Verify a download

Every GitHub Release publishes `SHA256SUMS.txt` alongside `Cronista-Setup-<version>.exe` and `Cronista-<version>-win64-portable.zip`. Verify the hash before running:

```powershell
Get-FileHash .\Cronista-Setup-*.exe, .\Cronista-*-win64-portable.zip -Algorithm SHA256
```

You can also audit and build the binary, Inno Setup installer, or Microsoft Store MSIX package yourself from source—see [README.md](README.md#build-the-installer), [msix/STORE-SUBMISSION.md](msix/STORE-SUBMISSION.md), [PRIVACY.md](PRIVACY.md), and [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

## Known limits & audit notes

- **Unsigned GitHub Release binaries:** `Cronista-Setup-*.exe` and `Cronista.exe` on GitHub Releases are not Authenticode-signed yet; verify `SHA256SUMS.txt`, build from source, or install via the Microsoft Store MSIX package (which Microsoft signs).
- **Unencrypted local storage:** Recordings, exports, `library.db`, and `settings.json` are stored in plaintext under your user profile. Enable BitLocker or OS-level disk encryption for sensitive environments.
- **Full-screen and full-system-audio capture:** In **Screen + Audio** mode, the entire primary monitor is captured (including pop-up notifications and overlapping windows). When **Computer sound** is enabled, all system playback is captured (including notification chimes). Use **Audio only** mode when video is not needed.
- **External `ffmpeg.exe` on standalone GitHub installs:** Non-Store installs resolve `ffmpeg.exe` from `<exe_dir>` or absolute `PATH` entries; ensure `PATH` is trusted, or place a vetted LGPL `ffmpeg.exe` directly alongside `Cronista.exe` (as the MSIX package does).
- **Linux dictation:** any process running as the same user can start or stop a dictation through the trigger socket or `SIGUSR2`, and the typing tools inject text into whatever window has focus. `ydotool`/`dotool` need access to `/dev/uinput`, which grants keyboard injection to the members of that group.
- **Linux clipboard fallback:** when no typing tool works, the text sits on the clipboard for about 0.5 s (readable by any app of the same user, and by clipboard managers that keep a history) before the previous clipboard text is restored.
- **No automatic updates (standalone GitHub install):** Updates require downloading and verifying a new release (Store MSIX installs update automatically via Windows).
- **Platform support:** Only Windows 11 (x64) is regularly tested.
