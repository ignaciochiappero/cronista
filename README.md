<img src="docs/banner.webp" alt="" />

# Cronista

**Records your screen and writes down what is said, live.**

Cronista records your main screen, your microphone and the sound of your computer, and writes down what is said while you speak, in English or Spanish, telling you apart from the people on the call. When you stop, a final pass over the whole recording writes the transcript that is saved next to the video, and, if you want, a copy of the video with subtitles. Drop an audio or video file on it, in any format, and it writes that file's transcript too. It all happens on your computer: the speech models run on it, and nothing is sent anywhere.

[Leer en español](README.es.md)

<picture>
  <source srcset="docs/tour.avif" type="image/avif" />
  <img src="docs/screenshot.png" alt="The Cronista 1.0 promo, set inside an old television: the Python version next to the Rust rewrite, the measured gains (start-up, memory at rest, processes, installer size), then the app recording, telling voices apart, recording audio only, transcribing a dropped file, searching, exporting and switching themes." />
</picture>

▶ **[Watch it with sound](docs/promo.mp4)** (1 min) · [en español](docs/promo-es.mp4)

![Cronista with a recording open: its transcript, the recording controls, and the history](docs/screenshot.png)

## Install

Download **Cronista-Setup-1.3.0.exe** (or the portable zip) from the [Releases page](https://github.com/ignaciochiappero/cronista/releases/latest) and run it. It installs for your user only, without administrator rights, and adds a Start menu shortcut.

On Arch Linux and derivatives, add the Cronista pacman repository to `/etc/pacman.conf`:

```ini
[cronista]
SigLevel = Optional TrustAll
Server = https://github.com/ignaciochiappero/cronista/releases/download/pacman
```

then run `sudo pacman -Syu cronista` (updates arrive with every `pacman -Syu` or `yay`). The package is unsigned; it is served over HTTPS from this repository's releases. Other distributions can download the `x86_64` Linux tarball from the Releases page or build from source (see [Linux](#linux)).

Starting in **v1.0.0**, Cronista is a **native Rust application** (`egui`/`eframe`, single ~12 MB executable, ~150 MB idle RAM, zero Chromium/WebView2). On first launch, a 1-click setup downloads the speech model (Parakeet TDT 0.6B v3 int8) and ONNX Runtime to `%LOCALAPPDATA%\Cronista` (both pinned and SHA-256 verified); FFmpeg is discovered automatically on `PATH` (`winget install ffmpeg`).

The GitHub installer is not code-signed yet, so Windows SmartScreen warns about it: choose **More info**, then **Run anyway**. See [SECURITY.md](SECURITY.md) for the full security & audit specification, [PRIVACY.md](PRIVACY.md) for the privacy policy, and [msix/STORE-SUBMISSION.md](msix/STORE-SUBMISSION.md) for Microsoft Store MSIX packaging.

## First steps

1. Pick your microphone and the video quality.
2. Leave **Computer sound** on to also record what plays on the computer: a call, a video, music.
3. Name the voices if you like: click **Me** or **Others** under the controls (say, **Ana** for the person on the call).
4. Press the red button and talk. The transcript appears as you speak, each line with who said it.
5. Press it again to stop. A few seconds later the recording is first in the history, with its final transcript.

The first time, a short guide shows you around. **Guide** brings it back.

### What you can do

| | |
|---|---|
| **Record** | Your whole main screen at its own resolution, your microphone, and the computer's sound, mixed together. Up to four hours per recording. |
| **Read it live** | The words show up as they are said. The saved transcript comes from a final pass over the whole recording, which is more accurate. |
| **Choose the quality** | **Transcription: Medium-low** is fast, the one Cronista always used (Parakeet, by NVIDIA). **High** is more accurate and slower: Canary, also by NVIDIA, writes the final transcript again, of recordings and of files. The first time you choose it, it downloads its model, about 1 GB, from Hugging Face; after that it works offline too. On two minutes of a real meeting in Spanish it heard 14 words Parakeet had missed and fixed terms it got wrong, taking a little over twice as long. |
| **Transcribe a file** | Drop audio or video anywhere on the window, in any format FFmpeg reads (MP3, WAV, M4A, OGG, FLAC, MP4, MKV, MOV, WebM and more), or click **Transcribe a file**. Its transcript shows up as it is written, and it joins the history like a recording; files dropped together wait their turn. The file is not copied: **Play** and **Show in folder** open it where it is, and **Delete** removes only its transcript. |
| **Know who said it** | Your microphone and the computer's sound are transcribed apart, so every line says whether it was you or the call. Name each with a click on its label; a recording's labels can be renamed later from its transcript. |
| **Subtitle it** | **Subtitled video** makes `recording-subtitled.mp4`, with the transcript and who said each line on screen. While it is made, the button fills up and says how long is left. Turn on **Subtitled copy** to get it every time a recording stops. |
| **Find it** | Search the history by anything that was said. Results come as you type. |
| **Rename it** | Click a recording's title (or **Rename**, or double-click it in the history). Enter saves, Esc cancels. |
| **Export it** | **Word** and **PDF** write the transcript with its timestamps and who spoke, next to the video. |
| **Watch it** | **Play** opens the video in your usual player; **Show in folder** opens its folder. |
| **Your way** | English or Spanish, with **EN / ES** at the top. Ten themes in **Theme**: System (light or dark, as Windows is), Dark, Light, Midnight, Ocean, Forest, Grape, Sunset, Paper and High contrast. |

Each recording has its own folder in `Videos\Cronista`:

| File | What it is |
|---|---|
| `recording.mp4` | The screen and the sound (H.264 and AAC) |
| `transcript.srt` | The transcript as subtitles, with timestamps |
| `transcript.txt` | The transcript as plain text, one phrase per line |
| `transcript.docx`, `transcript.pdf` | Once you export them |
| `recording-subtitled.mp4` | The video with subtitles, once you make it |
| `recorder.log` | What FFmpeg reported while recording, for when something goes wrong |

A transcribed file gets a folder there too, with its `transcript.srt` and `transcript.txt`, and its Word, PDF or subtitled copy (`<file name>-subtitled.mp4`) once you make them. The file itself stays where it was.

**Computer sound** follows Windows' default playback device, so plugging in headphones mid-recording is fine. With speakers instead of headphones, the microphone also picks up that sound about 40 ms later, which sounds like an echo in the video; the transcript leaves out the lines where the microphone only repeated the call, but headphones keep both clean.

### Requirements

| | |
|---|---|
| Windows 11, 64-bit | Developed and tested on it. Windows 10 is untested. |
| A graphics card that encodes H.264 | The screen is encoded by the graphics card, through Media Foundation. |
| About 1 GB of disk | For the app, its speech model and FFmpeg; 1 GB more with **High** quality, whose model also takes about 1 GB of memory while it writes. Recordings take more. |

## How it is put together

| Module | What it does |
|---|---|
| `src/engine/recorders.rs`, `ffmpeg_locator.rs` | Screen + Audio (`gfxcapture` + hardware `h264_mf` + audio mux into `recording.mp4`) and Audio-only (`recording.m4a`) via direct `Command::new` FFmpeg invocations (`CREATE_NO_WINDOW`, no shell) |
| `src/engine/audio_sources.rs`, `wasapi.rs` | Native Win32 WASAPI microphone + system loopback audio kept gapless on the QPC clock and streamed over owner-only local named pipes (`D:(A;;GA;;;OW)(A;;GA;;;SY)`) |
| `src/engine/session.rs` | Orchestrates recording processes, QPC start gate, live VAD/STT while recording, and the sequential low-RAM final pass when stopping |
| `src/engine/stt.rs`, `canary_pass.rs`, `final_pass.rs` | Native ONNX Runtime (`ort`) inference for Parakeet TDT 0.6B v3 and optional Canary 1B v2 with pure-Rust Mel extraction (`rustfft`) and lazy idle RAM unloading |
| `src/engine/voice_activity.rs`, `local_agreement.rs`, `voices.rs`, `transcript.rs` | Voice activity segmentation, steady live text stabilization, speaker echo suppression, and SRT/text formatting |
| `src/importer.rs`, `downloads.rs` | Dropped/selected media decoding (`-protocol_whitelist file` / `file,pipe`) and resumable HTTPS-only model downloads with mandatory SHA-256 verification |
| `src/library.rs`, `settings.rs`, `paths.rs` | SQLite + FTS5 history (`PRAGMA secure_delete = ON`, parameterized queries), atomic `settings.json`, and standard Windows/MSIX storage paths |
| `src/export.rs`, `subtitles.rs`, `language.rs` | Pure-Rust `.srt`, `.txt`, `.docx` (OOXML XML-escaped), `.pdf` (embedded Segoe UI), and burned-in ASS subtitled copies |
| `src/controller.rs`, `src/ui/*`, `src/main.rs` | Native GPU UI (`eframe`/`egui`), Win32 Shell APIs (`ShellExecuteW`, `SHOpenFolderAndSelectItems`), DLL search-order hardening (`SetDefaultDllDirectories`), and path-containment guards |
| `msix/`, `installer/cronista.iss` | Microsoft Store MSIX packaging kit (`AppxManifest.xml`, Store PNG assets, `build-msix.ps1`) and Inno Setup per-user installer |

### Sound and picture together

Everything is timed on one clock, QPC: Windows stamps the screen's frames and every WASAPI audio packet with it. FFmpeg logs the screen's first frame (showinfo), and both audio streams start at the moment that line arrives, so sound and picture share their time zero; each packet then goes where its stamp says. Measured with a box flashing on screen while a beep played, the computer's sound sat within about 15 ms of the picture in 7 of 8 runs (the first run measured was 40-80 ms off). The same beep reached the microphone 40 ms after the loopback copy, every time: the speaker's, the air's and the microphone's own delay.

The screen and the audio are separate FFmpeg processes because in one, a still screen held the audio back: FFmpeg paces its inputs to the stream that lags most, and the screen capture sends frames only when something changes (20 s of still screen let 1 s of audio through). For the same reason, a still screen made FFmpeg ignore "q": the session shows a one-pixel window for a moment when it stops, which also gives the video a last frame at the end.

## Development

### Native Rust (v1.0.0+)

```powershell
cargo test
cargo build --release
.\target\release\cronista.exe
```

Requires Rust (`stable-x86_64-pc-windows-gnu` + MinGW-w64 or `stable-x86_64-pc-windows-msvc`) and FFmpeg on `PATH` (`winget install ffmpeg`).

### Linux

Voice dictation runs on Linux (X11 and Wayland) with the same models and the same flow: press the shortcut, speak, and the text is typed into the focused window.

```sh
cargo build --release
./target/release/cronista
```

Build requirements: Rust stable, a C compiler, `pkg-config`, and the ALSA development files (`alsa-lib` on Arch; on Debian/Ubuntu: `sudo apt install build-essential pkg-config libasound2-dev`). Runtime pieces:

| | |
|---|---|
| ONNX Runtime | Downloaded with the speech model (x86_64), or use your distribution's package (`onnxruntime-cpu` on Arch provides `/usr/lib/libonnxruntime.so`). |
| A typing tool | Tried in this order. KDE Wayland: `kwtype`, `dotool`, `ydotool`. GNOME Wayland: `dotool`, `ydotool`. Other Wayland: `wtype`, `dotool`, `ydotool`. X11: `xdotool`, `ydotool`. `dotool`/`ydotool` need `/dev/uinput` access. A tool that runs and fails is not followed by another method, so text is never typed twice. With none installed, Cronista falls back to `enigo` typing and then a clipboard paste (Ctrl+Shift+V, previous clipboard restored), which on Wayland only reach X11 (XWayland) windows. |
| `notify-send` (optional) | Shows "Listening…", how many characters were typed, and errors, since there is no floating HUD or tray icon on Linux. |
| FFmpeg | Only for recording and importing files, not for dictation. |

Triggers:

- **Global shortcut** (the one chosen in Cronista's dictation settings) is an X11 key grab. It works on X11 sessions, including push-to-talk; on Wayland it only fires while an X11 (XWayland) window has focus, so use the command below instead.
- **`cronista --toggle-dictation`** starts or stops dictation in the running instance. On Wayland, bind it to a custom shortcut: on KDE, *System Settings → Keyboard → Shortcuts → Add New → Command or Script*.
- **`pkill -USR2 cronista`** also toggles dictation.

Desktop integration: Wayland compositors take the window icon from a desktop entry, not from the app. Install `packaging/linux/cronista.desktop` and the icon so the launcher, taskbar and window show it:

```sh
install -Dm755 target/release/cronista ~/.local/bin/cronista
install -Dm644 packaging/linux/cronista.desktop ~/.local/share/applications/cronista.desktop
install -Dm644 assets/logo.svg ~/.local/share/icons/hicolor/scalable/apps/cronista.svg
```

The entry also has a *Toggle Dictation* action (right-click the launcher icon).

Files can't be dragged onto the window in a native Wayland session yet: the windowing library eframe uses (winit 0.30) doesn't deliver dropped files on Wayland, and support is pending upstream (winit 0.31+ and an eframe release on it). *Transcribe a file* works: click it and pick the file in the system file dialog (the XDG portal). On X11, dragging works.

### Build the installer

```powershell
cargo build --release
New-Item -ItemType Directory -Force dist\Cronista | Out-Null
Copy-Item target\release\cronista.exe dist\Cronista\Cronista.exe
Copy-Item LICENSE, NOTICE, THIRD-PARTY-NOTICES.md dist\Cronista\
Copy-Item -Recurse -Force LICENSES dist\Cronista\
& "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe" installer\cronista.iss
```

Inno Setup packs `dist\Cronista` (about 12 MB uncompressed) into `dist\Cronista-Setup-<version>.exe` (~6.4 MB). The installer installs per-user into `%LOCALAPPDATA%\Programs\Cronista` with no administrator rights required and adds an uninstaller that removes downloaded models while keeping your recordings and history.

FFmpeg is not bundled in the v1.0.0 installer: Cronista uses `ffmpeg.exe` from `PATH` (for example `winget install ffmpeg`) or an `ffmpeg.exe` placed alongside `Cronista.exe` (such as BtbN's static `win64-lgpl` build). See [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) and [SECURITY.md](SECURITY.md) for full component and audit details.

## Limits

- Only the main screen is recorded, all of it: not another monitor, a single window or a region.
- Spanish and English are the languages it is made and tested for.
- On Linux, voice dictation works (see [Linux](#linux)); the recorder (microphone only) has only been tried in WSL. macOS has neither.
- On Linux, Cronista uses the system default microphone: the device list isn't read yet, so change the microphone in your system sound settings.
- There is no automatic update: a new version is a new download.

## License

Cronista is open source under the [MIT License](LICENSE). Copyright 2026 Ignacio Chiappero. Two files ported from Google's gemma-translator, `src/engine/local_agreement.rs` and `src/engine/voice_activity.rs`, stay under the [Apache License 2.0](LICENSES/Apache-2.0.txt). See [NOTICE](NOTICE).

Cronista statically links the open-source Rust crates listed in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md), invokes an external FFmpeg installation, and on user request downloads ONNX Runtime (MIT), the Parakeet TDT 0.6B v3 speech model by NVIDIA (CC BY 4.0), and optionally the Canary 1B v2 speech model by NVIDIA (CC BY 4.0).

The promo video uses "Malt Shop Bop" by Kevin MacLeod ([incompetech.com](https://incompetech.com)), licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/), and sound effects from [freesound.org](https://freesound.org) credited in [video/public/sfx/CREDITS.md](video/public/sfx/CREDITS.md). Its source, and the scripts behind every figure it shows, are in [video/](video/).
