<#
.SYNOPSIS
  Builds a Microsoft Store-ready MSIX package for Cronista (x64).

.DESCRIPTION
  1. Compiles Cronista in release mode (`cargo build --release`).
  2. Stages Cronista.exe, legal/privacy notices, a vetted LGPL `ffmpeg.exe`, and
     the SHA-256 verified ONNX Runtime DLLs inside `msix\layout\` so the Store
     package runs out-of-the-box on a clean Windows machine with zero runtime
     executable/DLL downloads.
  3. Injects your Partner Center Identity Name and Publisher into AppxManifest.xml.
  4. Packs an unsigned `.msix` using Windows SDK `MakeAppx.exe` (ready for direct
     upload to Microsoft Partner Center, which signs it for free).
  5. With `-TestSign`, creates/uses a local self-signed dev certificate and signs
     the `.msix` so you can sideload and run the Windows App Certification Kit (WACK).

.EXAMPLE
  .\msix\build-msix.ps1 `
    -IdentityName "12345IgnacioChiappero.Cronista" `
    -Publisher "CN=XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX" `
    -FfmpegExe "C:\path\to\ffmpeg-lgpl\bin\ffmpeg.exe" `
    -FfmpegLicense "C:\path\to\ffmpeg-lgpl\LICENSE.txt"
#>
param(
    [string]$IdentityName = "IgnacioChiappero.CronistaLocalTranscriber",

    [string]$Publisher = "CN=DEE870D0-8BAD-4976-A381-11C73D0B2022",

    [string]$Version = "1.5.0.0",

    [Parameter(Mandatory = $true)]
    [string]$FfmpegExe,

    [string]$FfmpegLicense = "",

    [string]$OrtDir = "$env:LOCALAPPDATA\Cronista\runtime",

    [string]$TinyAsrDir = "$env:LOCALAPPDATA\Cronista\models\tinyasr",

    [string]$SdkToolsDir = "",

    [switch]$SkipCargoBuild,

    [switch]$TestSign
)

$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot
Set-Location $RepoRoot

function Find-WinSdkTool([string]$ToolName) {
    if ($SdkToolsDir -and (Test-Path (Join-Path $SdkToolsDir $ToolName))) {
        return (Join-Path $SdkToolsDir $ToolName)
    }
    $kits = "C:\Program Files (x86)\Windows Kits\10\bin"
    if (Test-Path $kits) {
        $found = Get-ChildItem -Path $kits -Recurse -Filter $ToolName -ErrorAction SilentlyContinue |
            Where-Object { $_.FullName -match "\\x64\\" } |
            Sort-Object FullName -Descending |
            Select-Object -First 1
        if ($found) { return $found.FullName }
    }
    $cmd = Get-Command $ToolName -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    throw "$ToolName not found. Install the Windows 10/11 SDK or pass -SdkToolsDir pointing to Microsoft.Windows.SDK.BuildTools\bin\<ver>\x64."
}

# 1. Verify FFmpeg is an LGPL build (no --enable-gpl or --enable-nonfree) and supports gfxcapture + h264_mf
if (-not (Test-Path $FfmpegExe)) { throw "FFmpeg not found at: $FfmpegExe" }
$ffVer = (& $FfmpegExe -version 2>&1) -join "`n"
if ($ffVer -match "--enable-gpl" -or $ffVer -match "--enable-nonfree") {
    throw "Refusing to bundle a GPL/nonfree FFmpeg build into the Store MSIX. Use an LGPL build (e.g. BtbN win64-lgpl)."
}
$ffFilters = (& $FfmpegExe -hide_banner -filters 2>&1) -join "`n"
if ($ffFilters -notmatch "\bgfxcapture\b") {
    throw "The provided ffmpeg.exe does not include the 'gfxcapture' filter required by Cronista."
}
$ffEncoders = (& $FfmpegExe -hide_banner -encoders 2>&1) -join "`n"
if ($ffEncoders -notmatch "\bh264_mf\b") {
    throw "The provided ffmpeg.exe does not include the 'h264_mf' encoder required by Cronista."
}

# 2. Verify ONNX Runtime DLLs exist
$ortDll = Join-Path $OrtDir "onnxruntime.dll"
$ortShared = Join-Path $OrtDir "onnxruntime_providers_shared.dll"
if (-not (Test-Path $ortDll)) {
    throw "onnxruntime.dll not found in $OrtDir. Run Cronista once or extract onnxruntime-1.32.0-cp312-cp312-win_amd64.whl first."
}

# 3. Build Rust release binary
if (-not $SkipCargoBuild) {
    Write-Host "Building Cronista release binary..."
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw "cargo build --release failed" }
}
$exePath = Join-Path $RepoRoot "target\release\cronista.exe"
if (-not (Test-Path $exePath)) { throw "Missing $exePath" }

# 4. Stage MSIX layout
$layout = Join-Path $PSScriptRoot "layout"
$outDir = Join-Path $PSScriptRoot "out"
if (Test-Path $layout) { Remove-Item -Recurse -Force $layout }
New-Item -ItemType Directory -Force -Path $layout, (Join-Path $layout "Assets"), (Join-Path $layout "ffmpeg"), (Join-Path $layout "runtime"), $outDir | Out-Null

Copy-Item -Force $exePath (Join-Path $layout "Cronista.exe")
Copy-Item -Force (Join-Path $RepoRoot "LICENSE") $layout
Copy-Item -Recurse -Force (Join-Path $RepoRoot "LICENSES") $layout
Copy-Item -Force (Join-Path $RepoRoot "NOTICE") $layout
Copy-Item -Force (Join-Path $RepoRoot "THIRD-PARTY-NOTICES.md") $layout
Copy-Item -Force (Join-Path $RepoRoot "PRIVACY.md") $layout
Copy-Item -Force (Join-Path $PSScriptRoot "Assets\*.png") (Join-Path $layout "Assets")

# Bundle vetted LGPL FFmpeg + build/license notices
Copy-Item -Force $FfmpegExe (Join-Path $layout "ffmpeg\ffmpeg.exe")
$ffVer | Set-Content -Path (Join-Path $layout "ffmpeg\BUILD.txt") -Encoding UTF8
if ($FfmpegLicense -and (Test-Path $FfmpegLicense)) {
    Copy-Item -Force $FfmpegLicense (Join-Path $layout "ffmpeg\LICENSE.txt")
}

# Bundle ONNX Runtime DLLs so the Store package never downloads executable code at runtime
Copy-Item -Force $ortDll (Join-Path $layout "runtime\onnxruntime.dll")
if (Test-Path $ortShared) {
    Copy-Item -Force $ortShared (Join-Path $layout "runtime\onnxruntime_providers_shared.dll")
}

# Bundle TinyASR INT4 weights (~36 MB) when present so Store installs transcribe out-of-the-box
if ($TinyAsrDir -and (Test-Path (Join-Path $TinyAsrDir "en-es-it-pt.tzf.gz")) -and (Test-Path (Join-Path $TinyAsrDir "silero_vad.onnx.gz"))) {
    $tinyDest = Join-Path $layout "models\tinyasr"
    New-Item -ItemType Directory -Force -Path $tinyDest | Out-Null
    Copy-Item -Force (Join-Path $TinyAsrDir "en-es-it-pt.tzf.gz") $tinyDest
    Copy-Item -Force (Join-Path $TinyAsrDir "silero_vad.onnx.gz") $tinyDest
    if (Test-Path (Join-Path $TinyAsrDir "tinylid.bin.gz")) {
        Copy-Item -Force (Join-Path $TinyAsrDir "tinylid.bin.gz") $tinyDest
    }
    Write-Host "Bundled TinyASR instant speech weights into MSIX layout."
}

# Render AppxManifest.xml with exact Partner Center identity using XML DOM
[xml]$manifestXml = Get-Content (Join-Path $PSScriptRoot "AppxManifest.xml") -Raw -Encoding UTF8
$manifestXml.Package.Identity.Name = $IdentityName
$manifestXml.Package.Identity.Publisher = $Publisher
$manifestXml.Package.Identity.Version = $Version
$utf8NoBom = New-Object System.Text.UTF8Encoding($false)
$xwSettings = New-Object System.Xml.XmlWriterSettings
$xwSettings.Encoding = $utf8NoBom
$xwSettings.Indent = $true
$xw = [System.Xml.XmlWriter]::Create((Join-Path $layout "AppxManifest.xml"), $xwSettings)
$manifestXml.Save($xw)
$xw.Close()

# 5. Pack MSIX with MakeAppx.exe
$makeAppx = Find-WinSdkTool "makeappx.exe"
$msixPath = Join-Path $outDir "Cronista_${Version}_x64.msix"
Write-Host "Packing $msixPath ..."
& $makeAppx pack /d $layout /p $msixPath /o
if ($LASTEXITCODE -ne 0) { throw "MakeAppx pack failed" }

# 6. Optional self-signed dev signature for local sideloading & WACK testing ONLY
if ($TestSign) {
    $signTool = Find-WinSdkTool "signtool.exe"
    $pfxPath = Join-Path $outDir "dev-test.pfx"
    $pw = ConvertTo-SecureString -String "CronistaDevTestOnly!" -Force -AsPlainText
    if (-not (Test-Path $pfxPath)) {
        Write-Host "Generating local self-signed test certificate for $Publisher..."
        $cert = New-SelfSignedCertificate -Type Custom -Subject $Publisher `
            -KeyUsage DigitalSignature -FriendlyName "Cronista MSIX Local Test" `
            -CertStoreLocation "Cert:\CurrentUser\My" `
            -TextExtension @("2.5.29.37={text}1.3.6.1.5.5.7.3.3", "2.5.29.19={text}")
        Export-PfxCertificate -Cert $cert -FilePath $pfxPath -Password $pw | Out-Null
    }
    & $signTool sign /fd SHA256 /a /f $pfxPath /p "CronistaDevTestOnly!" $msixPath
    if ($LASTEXITCODE -ne 0) { throw "signtool failed" }
    Write-Host "Signed for local testing (DO NOT upload self-signed MSIX to Partner Center; rebuild without -TestSign for Store upload)."
} else {
    Write-Host "Unsigned MSIX ready for Microsoft Partner Center upload: $msixPath"
}

$hash = (Get-FileHash $msixPath -Algorithm SHA256).Hash.ToLower()
$sizeMb = [math]::Round((Get-Item $msixPath).Length / 1MB, 2)
Write-Host "DONE: $msixPath ($sizeMb MB) | SHA-256: $hash"
