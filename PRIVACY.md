# Privacy Policy — Cronista

*Last updated: December 4, 2026*

Cronista is a 100% local, open-source screen and audio recorder with offline speech-to-text transcription. **We do not collect, transmit, store, sell, or share any personal data.**

## 1. Data Cronista processes locally

All processing happens exclusively on your own Windows device:

- **Screen & audio capture:** Only when you explicitly press **Record**, Cronista captures your primary screen (in **Screen + Audio** mode), your selected microphone, and optionally your system audio output (**Computer sound**). Recording stops immediately when you press **Stop** (or at the 4-hour safety limit).
- **Local files you transcribe:** When you drop or select an audio/video file, Cronista reads it in place to generate a transcript and never modifies, uploads, or copies the original file.
- **Local storage:** Recordings and exports are saved under `Videos\Cronista\`. Your recording history (`library.db`) and preferences (`settings.json`) are saved under `%LOCALAPPDATA%\Cronista\`. When you delete a recording inside Cronista, its folder is removed and its SQLite database pages are overwritten (`PRAGMA secure_delete = ON`).

## 2. Network connections

Cronista includes **zero** telemetry, **zero** analytics, **zero** crash reporting, **zero** advertisements, **zero** user accounts, and **zero** cloud transcription APIs.

The **only** outbound network connections Cronista can make are user-initiated, one-time HTTPS downloads of open-source local speech-recognition components (verified by exact byte size and hardcoded SHA-256 digests):

- **NVIDIA Parakeet TDT 0.6B v3** (default model) from `huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx`
- **NVIDIA Canary 1B v2** (optional **High** quality model) from `huggingface.co/istupakov/canary-1b-v2-onnx`
- **ONNX Runtime** (non-Store standalone builds only, if not already bundled) from `files.pythonhosted.org`

No personal information, device identifiers, audio, video, or transcripts are sent in these requests.

## 3. Permissions

- **Microphone:** Used strictly to record your voice during an active recording session you initiate.
- **Screen capture & system audio loopback:** Used strictly to record your screen and system playback during an active recording session you initiate.
- **File system:** Used strictly to save your recordings/exports and read media files you explicitly choose to transcribe.

## 4. Security & source transparency

Cronista's full source code and security architecture are publicly auditable in this repository—see [SECURITY.md](SECURITY.md) for full details.

## 5. Contact

For privacy or security questions, open a private report via the repository's **Security** tab or contact the maintainer at `https://github.com/ignaciochiappero/cronista`.

---

# Política de Privacidad — Cronista (Español)

*Última actualización: 4 de diciembre de 2026*

Cronista es una aplicación de código abierto 100% local para grabar pantalla y audio con transcripción offline. **No recopilamos, transmitimos, almacenamos, vendemos ni compartimos ningún dato personal.**

- **Procesamiento 100% local:** La captura de pantalla, micrófono, sonido del sistema y transcripción por IA se ejecutan únicamente en tu computadora.
- **Sin telemetría ni nube:** No hay cuentas, anuncios, analíticas, reportes automáticos de errores ni servidores propios.
- **Única conexión saliente:** Descargas opcionales bajo demanda (iniciadas por el usuario por HTTPS y verificadas con SHA-256) de los modelos de voz locales de NVIDIA (Parakeet TDT y, opcionalmente, Canary) y ONNX Runtime cuando no viene incluido en el paquete.
- **Control total:** Tus archivos se guardan únicamente en `Videos\Cronista\` y `%LOCALAPPDATA%\Cronista\`. Al eliminar una grabación desde la app, se elimina su carpeta y se sobreescriben con ceros las páginas borradas de SQLite (`PRAGMA secure_delete = ON`). Ver [SECURITY.md](SECURITY.md) para el detalle técnico completo.
