<img src="docs/banner-es.webp" alt="" />

# Cronista

**Graba tu pantalla y escribe lo que se dice, en vivo.**

Cronista graba tu pantalla principal, tu micrófono y el sonido de tu computadora, y escribe lo que se dice mientras hablas, en español o en inglés, distinguiéndote de quienes están en la llamada. Al detener, una pasada final sobre toda la grabación escribe la transcripción que se guarda junto al video y, si quieres, una copia del video con subtítulos. Si sueltas sobre ella un archivo de audio o video, en cualquier formato, también escribe su transcripción. Todo ocurre en tu computadora: los modelos de voz corren en ella y nada se envía a ningún lado.

[Read in English](README.md)

<picture>
  <source srcset="docs/tour-es.avif" type="image/avif" />
  <img src="docs/screenshot-es.png" alt="El video de Cronista 1.0, dentro de un televisor antiguo: la versión en Python al lado de la reescrita en Rust, las mejoras medidas (arranque, memoria en reposo, procesos, tamaño del instalador) y después la app grabando, distinguiendo voces, grabando solo audio, transcribiendo un archivo arrastrado, buscando, exportando y cambiando de tema." />
</picture>

▶ **[Míralo con sonido](docs/promo-es.mp4)** (1 min) · [in English](docs/promo.mp4)

![Cronista con una grabación abierta: su transcripción, los controles de grabación y el historial](docs/screenshot-es.png)

## Instalación

Descarga **Cronista-Setup-1.0.3.exe** (o el zip portátil) desde la [página de versiones](https://github.com/ignaciochiappero/cronista/releases/latest) y ejecútalo. Se instala solo para tu usuario, sin permisos de administrador, y agrega un acceso en el menú Inicio.

Desde **v1.0.0**, Cronista es una **app nativa en Rust** (`egui`/`eframe`, ejecutable único de ~12 MB, ~150 MB en reposo, sin WebView2/Chromium), con soporte de grabación de **Pantalla + Audio** y **Solo audio**. Al abrirla por primera vez, un botón de 1 clic descarga el modelo de voz (Parakeet TDT 0.6B v3 int8) y ONNX Runtime en `%LOCALAPPDATA%\Cronista` (pineados y verificados con SHA-256); FFmpeg se detecta automáticamente desde el `PATH` (`winget install ffmpeg`).

El instalador de GitHub todavía no está firmado, así que Windows SmartScreen muestra un aviso: elige **Más información** y después **Ejecutar de todas formas**. Consulta [SECURITY.md](SECURITY.md) (seguridad y auditoría), [PRIVACY.md](PRIVACY.md) (política de privacidad) y [msix/STORE-SUBMISSION.md](msix/STORE-SUBMISSION.md) (empaquetado MSIX para Microsoft Store).

## Primeros pasos

1. Elige tu micrófono y la calidad del video.
2. Deja activado **Sonido de la PC** para grabar también lo que suena en la computadora: una llamada, un video, música.
3. Si quieres, ponle nombre a cada voz: haz clic en **Yo** u **Otros**, debajo de los controles (por ejemplo, **Ana** para quien está en la llamada).
4. Pulsa el botón rojo y habla. La transcripción aparece mientras hablas, cada línea con quién la dijo.
5. Vuelve a pulsarlo para detener. Unos segundos después, la grabación aparece primera en el historial, con su transcripción final.

La primera vez, una guía corta te muestra la app. El botón **Guía** la vuelve a abrir.

### Qué puedes hacer

| | |
|---|---|
| **Grabar** | Toda tu pantalla principal en su resolución, tu micrófono y el sonido de la computadora, mezclados. Hasta cuatro horas por grabación. |
| **Leer en vivo** | Las palabras aparecen a medida que se dicen. La transcripción que se guarda sale de una pasada final sobre toda la grabación, que es más precisa. |
| **Elegir la calidad** | **Transcripción: Media-baja** es rápida, la de siempre (Parakeet, de NVIDIA). **Alta** es más precisa y más lenta: Canary, también de NVIDIA, vuelve a escribir la transcripción final, de grabaciones y de archivos. La primera vez que la eliges descarga su modelo, de alrededor de 1 GB, desde Hugging Face; después funciona sin conexión también. En dos minutos de una reunión real en español escuchó 14 palabras que Parakeet se había perdido y corrigió términos que escribía mal, en poco más del doble de tiempo. |
| **Transcribir un archivo** | Suelta un audio o video en cualquier parte de la ventana, en cualquier formato que lea FFmpeg (MP3, WAV, M4A, OGG, FLAC, MP4, MKV, MOV, WebM y más), o haz clic en **Transcribir un archivo**. La transcripción aparece a medida que se escribe y queda en el historial como una grabación; si sueltas varios, esperan su turno. El archivo no se copia: **Reproducir** y **Carpeta** lo abren donde está, y **Eliminar** quita solo su transcripción. |
| **Saber quién habló** | Tu micrófono y el sonido de la computadora se transcriben por separado, así cada línea dice si fuiste tú o la llamada. Ponle nombre a cada uno con un clic en su etiqueta; las etiquetas de una grabación se pueden cambiar después desde su transcripción. |
| **Subtitular** | **Video subtitulado** hace `recording-subtitled.mp4`, con la transcripción y quién dijo cada línea en pantalla. Mientras se hace, el botón se va llenando y dice cuánto falta. Activa **Copia subtitulada** para que se haga cada vez que termina una grabación. |
| **Encontrar** | Busca en el historial por cualquier cosa que se dijo. Los resultados aparecen mientras escribes. |
| **Renombrar** | Haz clic en el título de una grabación (o en **Renombrar**, o doble clic en el historial). Enter guarda, Esc cancela. |
| **Exportar** | **Word** y **PDF** escriben la transcripción con sus marcas de tiempo y quién habló, junto al video. |
| **Ver** | **Reproducir** abre el video en tu reproductor; **Carpeta** abre su carpeta. |
| **A tu manera** | Español o inglés, con **EN / ES** arriba. Diez temas en **Tema**: Sistema (claro u oscuro, según Windows), Oscuro, Claro, Medianoche, Océano, Bosque, Uva, Atardecer, Papel y Alto contraste. |

Cada grabación tiene su carpeta en `Videos\Cronista`:

| Archivo | Qué es |
|---|---|
| `recording.mp4` | La pantalla y el sonido (H.264 y AAC) |
| `transcript.srt` | La transcripción como subtítulos, con marcas de tiempo |
| `transcript.txt` | La transcripción como texto plano, una frase por línea |
| `transcript.docx`, `transcript.pdf` | Cuando los exportas |
| `recording-subtitled.mp4` | El video con subtítulos, cuando lo haces |
| `recorder.log` | Lo que informó FFmpeg durante la grabación, por si algo falla |

Un archivo transcrito también tiene su carpeta ahí, con su `transcript.srt` y su `transcript.txt`, y su Word, su PDF o su copia subtitulada (`<nombre del archivo>-subtitled.mp4`) cuando los haces. El archivo en sí queda donde estaba.

**Sonido de la PC** sigue al dispositivo de reproducción predeterminado de Windows, así que puedes conectar auriculares en medio de una grabación. Con altavoces en lugar de auriculares, el micrófono también capta ese sonido unos 40 ms después, y en el video se oye como un eco; la transcripción deja afuera las líneas en que el micrófono solo repitió la llamada, pero con auriculares las dos fuentes quedan limpias.

### Requisitos

| | |
|---|---|
| Windows 11, 64 bits | Se desarrolló y probó en él. Windows 10 no está probado. |
| Una tarjeta gráfica que codifique H.264 | La pantalla la codifica la tarjeta gráfica, a través de Media Foundation. |
| Alrededor de 1 GB de disco | Para la app, su modelo de voz y FFmpeg; 1 GB más con la calidad **Alta**, cuyo modelo además ocupa alrededor de 1 GB de memoria mientras escribe. Las grabaciones ocupan más. |

## Cómo está hecha

La descripción técnica completa (las piezas, y cómo se sincronizan el sonido y la imagen) está en el [README en inglés](README.md#how-it-is-put-together).

## Desarrollo

### Nativo en Rust (v1.0.0+)

```powershell
cargo test
cargo build --release
.\target\release\cronista.exe
```

Requiere Rust y FFmpeg en el `PATH` (`winget install ffmpeg`). Al iniciar por primera vez sin modelo local, la app ofrece descargarlo con 1 clic en `%LOCALAPPDATA%\Cronista\models\parakeet-tdt-0.6b-v3`.

Para armar el instalador, sigue los pasos de [Build the installer](README.md#build-the-installer).

## Límites

- Solo se graba la pantalla principal, completa: no otro monitor, una ventana o una región.
- Español e inglés son los idiomas para los que está hecha y probada.
- En Linux hay un grabador (solo micrófono) que solo se probó en WSL; en macOS no hay.
- No hay actualización automática: una versión nueva es una descarga nueva.

## Licencia

Cronista es de código abierto, bajo la [Licencia MIT](LICENSE). Copyright 2026 Ignacio Chiappero. Dos archivos adaptados de gemma-translator de Google, `src/engine/local_agreement.rs` y `src/engine/voice_activity.rs`, siguen bajo la [Licencia Apache 2.0](LICENSES/Apache-2.0.txt). Ver [NOTICE](NOTICE).

Cronista enlaza estáticamente las bibliotecas de Rust de código abierto listadas en [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md), ejecuta una instalación externa de FFmpeg y, cuando el usuario lo solicita, descarga ONNX Runtime (MIT), el modelo de voz Parakeet TDT 0.6B v3 de NVIDIA (CC BY 4.0) y opcionalmente Canary 1B v2 de NVIDIA (CC BY 4.0). Consulta [SECURITY.md](SECURITY.md) para el detalle completo de seguridad y auditoría.

El video de presentación usa "Malt Shop Bop" de Kevin MacLeod ([incompetech.com](https://incompetech.com)), con licencia [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/), y efectos de sonido de [freesound.org](https://freesound.org) acreditados en [video/public/sfx/CREDITS.md](video/public/sfx/CREDITS.md). Su código, y los scripts detrás de cada cifra que muestra, están en [video/](video/).
