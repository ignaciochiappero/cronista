# Third-party notices

Cronista's own source code is licensed under the **MIT License** (see [LICENSE](LICENSE)), except two files ported from Google's gemma-translator that stay under the Apache License 2.0 (see [LICENSES/Apache-2.0.txt](LICENSES/Apache-2.0.txt) and [NOTICE](NOTICE)). Cronista 1.6.0 is a standalone native Rust application that links the crates below and bundles or optionally downloads/invokes the external runtime, models, and tools listed here, each under its own license.

## Speech models

### TinyASR (`en-es-it-pt` + `tinylid`) & Silero VAD (instant default engine)

- **Author & license:** Telegram Messenger / `dkaraush`, licensed under the [Apache License 2.0](https://www.apache.org/licenses/LICENSE-2.0) ([TelegramMessenger/TinyASR](https://huggingface.co/TelegramMessenger/TinyASR), Rust inference crate [dkaraush/tinyasr](https://github.com/dkaraush/tinyasr)). Voice activity detection uses **Silero VAD** ([snakers4/silero-vad](https://github.com/snakers4/silero-vad)), licensed under the **MIT License**.
- **Format used:** Unmodified INT4 Zipformer weights (`en-es-it-pt.tzf.gz`), `tinylid.bin.gz` spoken language identifier, and `silero_vad.onnx.gz` (~36.25 MiB total), pinned to revision `0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239`, mirrored on Cronista's immutable `models-v1` release with automatic failover to Hugging Face and SHA-256 verification. Bundled directly inside the Microsoft Store MSIX package (`models\tinyasr\`) for zero-download first launch, and downloaded on demand into `%LOCALAPPDATA%\Cronista\models\tinyasr\` (or `~/.local/share/cronista/models/tinyasr/` on Linux) for standalone installs.

### Parakeet TDT 0.6B v3 (optional Standard tier)

- **Author & license:** NVIDIA, licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) ([nvidia/parakeet-tdt-0.6b-v3](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3)).
- **Format used:** Unmodified int8 ONNX conversion by [istupakov](https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx), pinned to revision `96a516af41686ac16739edcdf3f3292d8cab5789` (tag `onnx-asr-v0.13`), mirrored on Cronista's immutable `models-v1` release with automatic failover to Hugging Face and SHA-256 verification, downloaded once on user request into `%LOCALAPPDATA%\Cronista\models\parakeet-tdt-0.6b-v3\`.

### Canary 1B v2

- **Author & license:** NVIDIA, licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) ([nvidia/canary-1b-v2](https://huggingface.co/nvidia/canary-1b-v2)).
- **Format used:** Unmodified int8 ONNX conversion by [istupakov](https://huggingface.co/istupakov/canary-1b-v2-onnx), pinned to revision `5ebc1520cef7b6b318b3526ad17adbfe00bc1bfc`, mirrored on Cronista's immutable `models-v1` release with automatic failover to Hugging Face and SHA-256 verification, downloaded once when the user chooses **High** transcription quality into `%LOCALAPPDATA%\Cronista\models\canary-1b-v2\`.

## External runtime & tools

### ONNX Runtime

- **License:** MIT License ([microsoft/onnxruntime](https://github.com/microsoft/onnxruntime)).
- **Usage:** Loaded dynamically (`onnxruntime.dll`) via the Rust `ort` crate for CPU speech inference. If not already present locally, Cronista can download `onnxruntime-1.32.0-cp312-cp312-win_amd64.whl` from Cronista's immutable `models-v1` mirror (with automatic failover to PyPI `files.pythonhosted.org`) with SHA-256 verification and extract `onnxruntime.dll` and `onnxruntime_providers_shared.dll` into `%LOCALAPPDATA%\Cronista\runtime\`. On Linux x86_64 it uses a system `libonnxruntime.so` when installed (`/usr/lib`, `/usr/lib64`, `/usr/local/lib`), or downloads `onnxruntime-1.32.0-cp312-cp312-manylinux_2_28_x86_64.whl` from PyPI with the same size and SHA-256 checks and extracts `libonnxruntime.so` and `libonnxruntime_providers_shared.so` into `~/.local/share/cronista/runtime/`.

### FFmpeg

- **License:** GNU Lesser General Public License v3 or later (when using an LGPL build such as [BtbN/FFmpeg-Builds](https://github.com/BtbN/FFmpeg-Builds) `win64-lgpl`) or GPL (depending on the user's installed build).
- **Usage:** Cronista 1.0.0 does **not** bundle `ffmpeg.exe` in the 6.4 MB installer; it invokes the user's installed `ffmpeg.exe` (e.g. via `winget install ffmpeg`) or an `ffmpeg.exe` placed beside `Cronista.exe` as a separate process for `gfxcapture` screen capture, H.264 encoding (hardware `h264_mf`, with Media Foundation software or OpenH264 as fallbacks), audio mixing, subtitle burning, file decoding, and preview frames. The Microsoft Store MSIX package bundles an LGPL `win64-lgpl` FFmpeg build (with its `LICENSE.txt` and build configuration in `ffmpeg\`), which includes the OpenH264 encoder by Cisco Systems under the BSD 2-Clause License.
- *(Historical note: installers for legacy Python versions `0.5.0`–`0.8.0` bundled BtbN's static `win64-lgpl` FFmpeg 9.0 build and Python 3.11 / pywebview / PyInstaller; versions `<= 0.4.0` bundled gyan.dev's GPL full build. The notices shipped inside those releases document their exact bundled components.)*

## Rust crates (statically linked into `Cronista.exe`)

Direct runtime dependencies from `Cargo.toml` (resolved versions in `Cargo.lock`):

| Crate | Version | License |
|---|---|---|
| `arboard` | 3.7.0 | MIT OR Apache-2.0 |
| `chrono` | 0.4.45 | MIT OR Apache-2.0 |
| `dirs` | 6.0.0 | MIT OR Apache-2.0 |
| `eframe` | 0.31.1 | MIT OR Apache-2.0 |
| `egui` | 0.31.1 | MIT OR Apache-2.0 |
| `flate2` | 1.1.11 | MIT OR Apache-2.0 |
| `image` | 0.25.10 | MIT OR Apache-2.0 |
| `ndarray` | 0.17.2 | MIT OR Apache-2.0 |
| `ort` | 2.0.0-rc.15 | MIT OR Apache-2.0 |
| `printpdf` | 0.13.1 | MIT AND BSD-3-Clause |
| `regex` | 1.13.2 | MIT OR Apache-2.0 |
| `rfd` | 0.15.4 | MIT OR Apache-2.0 |
| `rusqlite` (with bundled SQLite) | 0.43.0 | MIT (SQLite is Public Domain) |
| `rustfft` | 6.4.1 | MIT OR Apache-2.0 |
| `serde` | 1.0.229 | MIT OR Apache-2.0 |
| `serde_json` | 1.0.154 | MIT OR Apache-2.0 |
| `sha2` | 0.10.9 | MIT OR Apache-2.0 |
| `thiserror` | 2.0.21 | MIT OR Apache-2.0 |
| `tinyasr` | 0.1.0 (`c2e03f26`) | Apache-2.0 |
| `unicode-normalization` | 0.1.26 | (MIT OR Apache-2.0) AND Unicode-3.0 |
| `ureq` | 2.12.1 | MIT OR Apache-2.0 |
| `uuid` | 1.29.3 | Apache-2.0 OR MIT |
| `windows` | 0.58.0 | MIT OR Apache-2.0 |
| `zip` | 9.9.0 | MIT |

Linux-only dependencies (voice dictation):

| Crate | Version | License |
|---|---|---|
| `cpal` | 0.18.2 | Apache-2.0 |
| `enigo` | 0.6.1 | MIT |
| `global-hotkey` | 0.11.0 | Apache-2.0 OR MIT |
| `signal-hook` | 0.4.6 | MIT OR Apache-2.0 |

The Linux dictation triggers and text injection (`src/engine/dictation_linux.rs`, `src/engine/linux_typing.rs`) follow the approach of [Handy](https://github.com/cjpais/Handy) (MIT License, Copyright (c) 2025 CJ Pais); see [README.md](README.md#linux).

## Test data

`tests/data/en.wav` and `tests/data/es.wav` are synthetic speech samples generated with Windows built-in voices (`System.Speech`: Microsoft Zira and Microsoft Sabina). They are used only by the automated test suite and are not distributed in the release binaries.
