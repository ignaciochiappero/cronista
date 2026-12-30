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
2. Double-click `msix\out\Cronista_1.6.0.0_x64.msix` to install and verify recording, audio-only mode, file transcription, export, and Play work cleanly even with `ffmpeg` removed from `PATH`.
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

Upload `msix\out\Cronista_1.6.0.0_x64.msix` in Partner Center under **Packages**.

---

## 4. Partner Center Submission Fields (Ready to Paste)

- **Privacy Policy URL:**
  `https://github.com/ignaciochiappero/cronista/blob/main/PRIVACY.md`
- **Security & Audit Documentation:**
  `https://github.com/ignaciochiappero/cronista/blob/main/SECURITY.md`
- **Category:** Productivity / Utilities & tools
- **Age Rating (IARC):** All ages (E / 3+) — no user-generated online content, no purchases, no ads, no tracking.
- **Screenshots:** Upload the six 1920x1080 images in `msix/store-screenshots/en` to the English listing and the six in `msix/store-screenshots/es` to the Spanish one, in file-name order.

### Restricted Capability Justification (`runFullTrust`) — Paste into Partner Center

The field takes at most 500 characters; this text has 423.

> Cronista is a native Rust Win32 screen and audio recorder with offline speech-to-text. It needs runFullTrust to: (1) capture the display with Windows Graphics Capture and encode H.264 through the bundled LGPL ffmpeg.exe; (2) capture system audio with WASAPI loopback and pass it over owner-only local named pipes; (3) open the user's recordings and exports with Win32 Shell APIs (ShellExecuteW, SHOpenFolderAndSelectItems).

### Notes for Certification Reviewers

> - No account or login is required.
> - The LGPL `ffmpeg.exe` binary, `onnxruntime.dll`, and the instant pure-Rust **TinyASR** speech weights (`models\tinyasr\`, ~36 MB, Apache-2.0) are all bundled inside the MSIX package — live recording, file transcription, subtitles, and voice dictation work 100% offline immediately on first launch with zero downloads.
> - Optional larger ONNX models (**Standard**: NVIDIA Parakeet TDT 0.6B v3 ~650 MB; **High**: NVIDIA Canary 1B v2 ~1 GB) can be downloaded on demand over HTTPS with mandatory SHA-256 verification.
> - Cronista collects zero telemetry, zero analytics, and transmits no recordings or transcripts over the network.
