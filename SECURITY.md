# Security

Cronista records your screen and what is said. This document describes its architecture, threat model, network activity, local storage, external processes, and known limits as implemented in **Cronista 1.0.1** (native Rust), so users and security auditors can verify every claim directly against the source code.

## Supported versions & reporting a vulnerability

| Version | Status |
|---------|--------|
| `1.0.x` (native Rust) | Supported — security fixes are released for the latest version only (`1.0.1+` recommended) |
| `<= 0.8.x` (legacy Python / WebView2) | End of life — no longer maintained |

Please report vulnerabilities privately rather than opening a public issue: use **Report a vulnerability** in the **Security** tab of this repository.

## In short

| Question | Answer |
|----------|--------|
| Does it send anything over the network? | No audio, video, transcripts, telemetry, crash reports, update checks, or analytics ever leave your machine. There are no accounts and no cloud APIs. The only outbound HTTPS requests are optional, user-initiated one-time downloads of the local speech runtime/models, all pinned and SHA-256 verified (see [Network activity & downloaded components](#network-activity--downloaded-components)). |
| What does it record? | Only between pressing **Record** and **Stop** (max 4 hours per session): in **Screen + Audio** mode, your entire primary monitor, your chosen microphone, and—when **Computer sound** is enabled—all system audio output; in **Audio only** mode, only microphone and optional system audio (no screen capture). |
| Does it read other files? | Only audio/video files you explicitly drop onto the window or select in the native Windows file dialog (**Transcribe a file**). Cronista reads those files in place with FFmpeg restricted to local files (`-protocol_whitelist file`), and never modifies, moves, copies, or deletes them. |
| Does it open network ports, run a web browser, or spawn a shell (`cmd.exe`)? | No. Cronista 1.0.1 is a standalone native Rust desktop executable (`eframe`/`egui`). It embeds no web browser/WebView2, listens on no TCP/UDP ports, and never invokes `cmd.exe` or PowerShell. |
| Does it need administrator rights? | No. The Inno Setup installer (`PrivilegesRequired=lowest`) installs per-user into `%LOCALAPPDATA%\Programs\Cronista`. |
| Is the installer or executable code-signed? | Not yet. Windows SmartScreen displays a warning on first run. Verify the SHA-256 checksum before running, or build from source. |

## Architecture & attack surface

Cronista 1.0 was rewritten from scratch as a single native Rust binary (`Cronista.exe`), eliminating the legacy Python runtime, PyInstaller bootloader, pywebview bridge, and Microsoft Edge WebView2 surface.

- **UI & rendering:** Native GPU-accelerated immediate-mode UI (`eframe` / `egui` over `glow`). No HTML/DOM parsing, no JavaScript execution, no IPC bridge from web content, and no external resources loaded by the UI.
- **No shell command execution (`src/controller.rs`):** Opening a recorded/imported media file (**Play**), opening the recordings folder, and revealing files in Explorer (**Show in folder**) use native Win32 Shell APIs directly (`ShellExecuteW` and `SHOpenFolderAndSelectItems`)—never `cmd.exe` or `explorer.exe` CLI parsing. Filenames containing shell metacharacters (`&`, `|`, `^`, `%`, `,`, `;`, quotes, spaces, or Unicode) cannot inject commands or arguments. Furthermore, `is_allowed_media_path` enforces an audio/video extension allowlist (`MEDIA_EXTENSIONS`) and regular-file check on both import and **Play**, so executables, scripts, shortcuts, or URIs are never launched.
- **FFmpeg isolation & option-injection defense (`src/importer.rs`, `src/subtitles.rs`):** All FFmpeg invocations pass arguments directly via `argv` (`Command::new`) with `CREATE_NO_WINDOW` and no shell. Media probing, decoding, and subtitle burning restrict FFmpeg to `-protocol_whitelist file` / `file,pipe` (blocking SSRF or external file reads from crafted playlists/containers), canonicalize input paths so leading `-` or protocol-like prefixes cannot be misparsed, and sanitize subtitle output filenames (`safe_subtitled_filename`).
- **Database safety (`src/library.rs`):** Local history uses bundled SQLite (`rusqlite`) with FTS5 full-text search. All queries use parameterized bindings (`params!`), and every FTS5 search token is quoted and escaped (`sanitize_fts_query`) so punctuation and operators are treated as literals.
- **Deletion safeguard (`src/controller.rs`):** Deleting a recording canonicalizes both the recording folder and the `Videos\Cronista` root (`fs::canonicalize`) and only invokes recursive deletion when `folder.parent() == Some(root)`. Imported external media (`kind = 'audio' | 'video'`) is never deleted; only Cronista's own transcript folder is removed.
- **Document & subtitle escaping (`src/export.rs`, `src/subtitles.rs`, `src/settings.rs`):** Word (`.docx`) exports XML-escape all titles, dates, speaker labels, and transcript text (`xml_escape`); ASS subtitle generation strips ASS override/control characters (`{`, `}`, `\`); speaker labels are whitespace-collapsed and capped at 40 characters.
- **Memory safety & `unsafe` FFI boundary:** All parsing, HTTP transfers, SHA-256 hashing, SQLite access, ZIP/OOXML/PDF export, audio DSP/FFT, and UI code are written in safe Rust. `unsafe` blocks are strictly confined to six Win32 OS interop modules:
  - `src/controller.rs` — `ShellExecuteW` and `ILCreateFromPathW` / `SHOpenFolderAndSelectItems` / `ILFree` (opening validated media/folders and selecting files in Explorer without spawning `cmd.exe` or parsing CLI flags).
  - `src/engine/wasapi.rs` — Windows COM / WASAPI microphone and loopback audio capture.
  - `src/engine/audio_sources.rs` — Win32 named pipes (`CreateNamedPipeW`, overlapped I/O) and `QueryPerformanceCounter`.
  - `src/engine/recorders.rs` — `EnumDisplayMonitors` and a temporary 1×1 pixel window used to flush `gfxcapture` on a static screen when stopping.
  - `src/engine/stt.rs` — `GetProcessMemoryInfo` to display local process working-set RAM in the status bar.
  - `src/ui/app.rs` — `DwmSetWindowAttribute` (Windows 11 rounded corners) and `GetMonitorInfoW` / `SetWindowPos` (centering the window inside the monitor work area).

## Network activity & downloaded components

Cronista makes **zero** network connections on startup, during recording, during local transcription, or during export. All outbound HTTP requests in the codebase pass through `src/downloads.rs` (`ureq` over HTTPS with `User-Agent: Cronista`) and occur **only** when the user explicitly initiates a one-time setup or quality download. Every single downloaded file is pinned to an immutable URL/commit and **must match both its exact byte size and hardcoded SHA-256 digest** before it is promoted into place; any file that fails verification (or lacks a digest) is deleted immediately.

| Component | Trigger | Pinned Source URL | Files & Size | Destination | Integrity check (`src/engine/stt.rs`, `src/downloads.rs`) |
|-----------|---------|-------------------|--------------|-------------|-----------------------------------------------------------|
| **ONNX Runtime** (`onnxruntime.dll`, `onnxruntime_providers_shared.dll`) | Clicking the speech-engine download button (only if no local `onnxruntime.dll` is found) | `https://files.pythonhosted.org/packages/a9/3e/.../onnxruntime-1.32.0-cp312-cp312-win_amd64.whl` | 1 wheel (`16,698,767` bytes); only the two DLLs are extracted (Zip-Slip-safe) and the wheel is deleted | `%LOCALAPPDATA%\Cronista\runtime\` | HTTPS + immutable PyPI URL + **exact byte size & hardcoded SHA-256** |
| **Parakeet TDT 0.6B v3** (int8 ONNX, default **Medium-low** / live STT) | Clicking the speech-engine download button (only if not already present locally) | `https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx/resolve/8f23f0c03c8761650bdb5b40aaf3e40d2c15f1ce` (pinned commit `8f23f0c0`) | 5 files (`config.json`, `vocab.txt`, `nemo128.onnx`, `decoder_joint-model.int8.onnx`, `encoder-model.int8.onnx`; `670,619,803` bytes total) | `%LOCALAPPDATA%\Cronista\models\parakeet-tdt-0.6b-v3\` | HTTPS + pinned commit + **exact byte size & hardcoded SHA-256** per file |
| **Canary 1B v2** (int8 ONNX, optional **High** transcription quality) | Selecting **High** transcription quality | `https://huggingface.co/istupakov/canary-1b-v2-onnx/resolve/5ebc1520cef7b6b318b3526ad17adbfe00bc1bfc` (pinned commit `5ebc1520`) | 4 files (`config.json`, `vocab.txt`, `decoder-model.int8.onnx`, `encoder-model.int8.onnx`; `1,029,326,602` bytes total) | `%LOCALAPPDATA%\Cronista\models\canary-1b-v2\` | HTTPS + pinned commit + **exact byte size & hardcoded SHA-256** per file |

Downloads stream to `<filename>.part` (supporting HTTP `Range` resume on interruption) and are only renamed into place after size and SHA-256 verification succeed. Canceling a download—or switching back to **Medium-low** during a Canary download—stops the transfer immediately.

## What it stores (data at rest)

| Location | Contents | Lifecycle & Retention |
|----------|----------|-----------------------|
| `Videos\Cronista\<YYYY-MM-DD_HH-MM-SS>\` | One folder per recording or imported file: `recording.mp4` (**Screen + Audio**) or `recording.m4a` (**Audio only**), `transcript.srt`, `transcript.txt`, `recorder.log` (FFmpeg technical diagnostics only, never spoken words), plus on-demand exports (`transcript.docx`, `transcript.pdf`, `recording-subtitled.mp4`, or `<name>-subtitled.mp4`). While active, temporary intermediates (`screen.mp4`, `audio.m4a`, `audio-16k*.f32`, `subtitles.ass`) live in the same folder and are deleted automatically when the step finishes or is canceled. | Kept until deleted via **Delete** in the app or removed manually. Preserved across app uninstall. |
| `%LOCALAPPDATA%\Cronista\library.db` | SQLite database (+ FTS5 index) storing each entry's UUID, title, timestamp, duration, byte size, folder path, media path, speaker labels, `kind`, full transcript, and timestamped segments (`segments_json`). | Preserved across app uninstall so user history is not lost. Delete manually to wipe history. |
| `%LOCALAPPDATA%\Cronista\settings.json` | User preferences only: selected microphone Windows device ID, video quality, system-audio toggle, UI language, guide-seen flag, speaker labels, auto-subtitle flag, theme, transcription quality, record mode (`screen` / `audio`), live-transcription toggle, and idle model-unload timeout (`model_idle_unload_secs`). | Preserved across app uninstall. |
| `%LOCALAPPDATA%\Cronista\models\` | Downloaded local ONNX speech models (`parakeet-tdt-0.6b-v3\` and optional `canary-1b-v2\`). Interrupted downloads leave `<file>.part` for resume. | Deleted automatically by the uninstaller (`[UninstallDelete]` in `installer/cronista.iss`). |
| `%LOCALAPPDATA%\Cronista\runtime\` | Extracted ONNX Runtime DLLs (`onnxruntime.dll`, `onnxruntime_providers_shared.dll`), if downloaded by the app. | Deleted automatically by the uninstaller (`[UninstallDelete]` in `installer/cronista.iss`). |

- **Encryption at rest:** Cronista does not encrypt recordings, transcripts, `library.db`, or `settings.json`. Access control relies on Windows user-profile NTFS permissions and OS disk encryption (e.g., BitLocker). Anyone who can read your Windows user profile can read your recordings and transcripts.
- **In-memory model lifecycle:** Speech models load lazily on demand and are automatically unloaded from RAM after idle timeout (default 60 s) or immediately after a recording/import finishes; in **High** quality mode, Parakeet is dropped from RAM before Canary is loaded.

## External programs, IPC & dynamic libraries

| Component | Purpose | Invocation / Isolation | Network |
|-----------|---------|------------------------|---------|
| `ffmpeg.exe` | Capturing the primary display (`gfxcapture` + `h264_mf`), mixing/encoding audio, muxing `recording.mp4`, burning ASS subtitles, and probing/decoding imported media | Resolved from `<exe_dir>\ffmpeg\ffmpeg.exe`, `<exe_dir>\ffmpeg.exe`, `PATH`, or standard Windows install paths (`C:\ffmpeg`, `Program Files\ffmpeg`, WinGet, Scoop). Launched directly via `Command::new` (`argv`, no shell) with `CREATE_NO_WINDOW`; media import & subtitle passes enforce `-protocol_whitelist file` / `file,pipe`. | None |
| Windows Named Pipes | Streaming raw 48 kHz WASAPI microphone and loopback audio from Cronista to `ffmpeg.exe` | Per-session pipe `\\.\pipe\cronista-<pid>-<12-hex-chars>` created with `PIPE_ACCESS_OUTBOUND \| FILE_FLAG_FIRST_PIPE_INSTANCE \| PIPE_REJECT_REMOTE_CLIENTS` (single instance, local clients only, closed when recording stops). | None |
| `onnxruntime.dll` | Local CPU inference for Parakeet TDT and Canary ONNX models | Loaded dynamically (`ort` `load-dynamic`) from the first match in: `ORT_DYLIB_PATH` env var, `<exe_dir>`, `<exe_dir>\runtime`, or `%LOCALAPPDATA%\Cronista\runtime`. In release builds, the current working directory is never searched (preventing CWD DLL hijacking). | None |
| Windows Shell (`ShellExecuteW` / `SHOpenFolderAndSelectItems`) | **Play** validated media files, **Show in folder**, and **Open recordings folder** | Direct Win32 Shell API calls in-process with zero `cmd.exe` or CLI argument parsing; **Play** validates `is_allowed_media_path` first. | Whatever the user's chosen media player does |
| Windows Clipboard & File Dialog | **Copy text** and **Transcribe a file** | Native Win32 APIs in-process via `arboard` and `rfd` (no `clip.exe` subprocess). | None |

## Verify a download

Every GitHub Release publishes `SHA256SUMS.txt` alongside `Cronista-Setup-<version>.exe` and `Cronista-<version>-win64-portable.zip`. Verify the file hash before running it:

```powershell
Get-FileHash .\Cronista-Setup-*.exe, .\Cronista-*-win64-portable.zip -Algorithm SHA256
```

You can also audit and build the binary and installer yourself from source—see [Build the installer](README.md#build-the-installer) and [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

## Known limits & audit notes

- **Unsigned binaries:** Neither `Cronista.exe` nor `Cronista-Setup-*.exe` is Authenticode code-signed yet. Windows SmartScreen warns on first launch; verify the release SHA-256 checksum or compile from source.
- **Unencrypted local storage:** Recordings, exports, `library.db`, and `settings.json` are stored in plaintext under your user profile. Enable BitLocker or OS-level disk encryption for sensitive environments.
- **Full-screen and full-system-audio capture:** In **Screen + Audio** mode, the entire primary monitor is captured (including pop-up notifications and overlapping windows). When **Computer sound** is enabled, all system playback is captured (including notification chimes). Use **Audio only** mode when video is not needed.
- **External `ffmpeg.exe` & `ORT_DYLIB_PATH`:** Because `ffmpeg.exe` is resolved from the executable directory or `PATH` (and `onnxruntime.dll` honors `ORT_DYLIB_PATH`), ensure `PATH` and the installation directory are trusted, or place vetted binaries directly alongside `Cronista.exe`.
- **No automatic updates:** Updates require manually downloading and verifying a new release.
- **Platform support:** Only Windows 11 (x64) is regularly tested.
