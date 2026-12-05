# Microsoft Store Submission Guide (MSIX)

This directory contains everything required to package and certify **Cronista** for the Microsoft Store as a **packaged Win32 MSIX** (`x64`).

> **Why MSIX?** Microsoft signs Store MSIX packages **for free** (no commercial Authenticode certificate required, zero Windows SmartScreen warnings), hosts downloads on Microsoft's CDN, and delivers automatic updates.

---

## 1. Prerequisites

1. Register a free Individual Developer account at **[storedeveloper.microsoft.com](https://storedeveloper.microsoft.com)** (identity verification via government ID + selfie).
2. In **Partner Center**, reserve the app name **Cronista** and open **Product management → Product identity** to copy:
   - `Package/Identity/Name` (e.g., `12345IgnacioChiappero.Cronista`)
   - `Package/Identity/Publisher` (e.g., `CN=XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX`)
3. Install the Windows 10/11 SDK (`MakeAppx.exe`, `SignTool.exe`, and **Windows App Certification Kit**):
   ```powershell
   winget install Microsoft.WindowsSDK.10.0.26100
   ```
4. Download BtbN's static **LGPL** FFmpeg 9.0 Windows build (`ffmpeg-n9.0-latest-win64-lgpl-9.0.zip` from [BtbN/FFmpeg-Builds](https://github.com/BtbN/FFmpeg-Builds/releases)) and extract it outside the repo.

---

## 2. Build & Validate Locally (WACK)

First, build a locally test-signed MSIX to sideload and run the **Windows App Certification Kit**:

```powershell
.\msix\build-msix.ps1 `
  -IdentityName "YOUR_IDENTITY_NAME" `
  -Publisher "CN=YOUR_PUBLISHER_GUID" `
  -FfmpegExe "C:\tools\ffmpeg-lgpl\bin\ffmpeg.exe" `
  -FfmpegLicense "C:\tools\ffmpeg-lgpl\LICENSE.txt" `
  -TestSign
```

Then:
1. Trust the temporary `msix\out\dev-test.pfx` certificate under `CurrentUser\TrustedPeople` (local testing only).
2. Double-click `msix\out\Cronista_1.1.0.0_x64.msix` to install and verify recording, audio-only mode, file transcription, export, and Play work cleanly even with `ffmpeg` removed from `PATH`.
3. Open **Windows App Cert Kit** → **Validate a Windows App** → select **Cronista** and confirm all tests pass.

---

## 3. Build Final Store Package (Unsigned)

Rebuild **without `-TestSign`** so Microsoft applies its official Store signature upon ingestion:

```powershell
.\msix\build-msix.ps1 `
  -IdentityName "YOUR_IDENTITY_NAME" `
  -Publisher "CN=YOUR_PUBLISHER_GUID" `
  -FfmpegExe "C:\tools\ffmpeg-lgpl\bin\ffmpeg.exe" `
  -FfmpegLicense "C:\tools\ffmpeg-lgpl\LICENSE.txt"
```

Upload `msix\out\Cronista_1.1.0.0_x64.msix` in Partner Center under **Packages**.

---

## 4. Partner Center Submission Fields (Ready to Paste)

- **Privacy Policy URL:**
  `https://github.com/ignaciochiappero/cronista/blob/main/PRIVACY.md`
- **Security & Audit Documentation:**
  `https://github.com/ignaciochiappero/cronista/blob/main/SECURITY.md`
- **Category:** Productivity / Utilities & tools
- **Age Rating (IARC):** All ages (E / 3+) — no user-generated online content, no purchases, no ads, no tracking.
- **Screenshots:** Use `docs/screenshot.png` (EN) and `docs/screenshot-es.png` (ES).

### Restricted Capability Justification (`runFullTrust`) — Paste into Partner Center

> Cronista is a native Rust Win32 screen and audio recording application with offline speech-to-text transcription. It requires `runFullTrust` to: (1) capture the primary display via Windows Graphics Capture (`gfxcapture`) and H.264 encoding (hardware Media Foundation `h264_mf`, falling back to a software encoder on PCs where it fails) through the bundled LGPL `ffmpeg.exe` process; (2) capture system playback audio via Windows WASAPI loopback and stream audio over owner-only local named pipes; and (3) open user-selected recordings and exports via native Win32 Shell APIs (`ShellExecuteW` / `SHOpenFolderAndSelectItems`).

### Notes for Certification Reviewers

> - No account or login is required.
> - Both the LGPL `ffmpeg.exe` binary and `onnxruntime.dll` are bundled inside the MSIX package.
> - To transcribe speech, click the one-time speech-model download prompt on first launch; Cronista downloads NVIDIA Parakeet TDT 0.6B v3 (int8 ONNX, ~640 MB) over HTTPS from a pinned Hugging Face commit with mandatory SHA-256 verification. Recording video/audio also works offline without downloading the model.
> - Cronista collects zero telemetry, zero analytics, and transmits no recordings or transcripts over the network.
