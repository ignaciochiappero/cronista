# Cronista 1.0 promo: direction

The production bible for the promo. Everyone working on the video reads this first.

## What we are making

- **Title:** "Cronista 1.0: an important announcement".
- **Premise:** a 1950s atomic-age television broadcast is interrupted to announce that Cronista
  was rewritten in Rust. The whole film lives inside an old CRT television. A cheerful period
  announcer presents a Rust rewrite as if it were a miracle appliance.
- **Format:** 1920x1080, 60 fps, about 60-68 s, English and Spanish, voice-over + music + recorded
  sound effects. All key information is also on screen as large kinetic captions, because most
  people on LinkedIn and X watch muted.
- **Order of importance:** (1) the rewrite and its measured gains, (2) what the app does,
  (3) free, open source, local.
- **Reference for pace and clarity:** the old Cronista tour (short headline + one sub line, the app
  large, camera tight on the element in play, animated pointer, hand-drawn marks). The 1.0 promo
  made before this one failed because every shot sat still for ~12 s behind a subtitle bar.

## Hard rules

- Every number on screen comes from `benchmarks/results.json` or from a GitHub release asset. No
  rounding in our favour, no invented figures. Where a comparison is not like-for-like, a small
  on-screen footnote says so.
- No asset, name, logo, character or audio from any game, film or ad. The mood is "atomic-age
  public service film", built from our own designs. No Vault Boy, no Vault-Tec, no Pip-Boy.
- The voice is a designed synthetic voice (no cloning of a real person).
- Sound effects are real recordings from `public/sfx` (see its manifest for licences); none are
  synthesized in code.
- Artifacts (code, comments, file names) in English. The Spanish version uses neutral Spanish with
  "tú", like the app's own Spanish UI.

## Three looks

The film alternates between three looks and never stays in one for more than about 12 s.

1. **BROADCAST** (printed 1950s cards). Ivory paper `#EFE6D2`, ink `#17140F`, brand red
   `#F23B4C` to `#FF5A4E`, mustard `#E2A83A` used sparingly. Halftone dots, atomic starbursts,
   thick rules, rounded badges, slight offset-print misregistration (red plate 2-3 px off).
   Type: **Anton** for headlines (caps), **Yellowtail** for one-word script accents
   ("New!", "Now in Rust!"), Inter for small print.
2. **TERMINAL** (red phosphor). Near-black `#070506`, phosphor red `#FF5A4E` with glow, dimmer
   red `#B5382F` for secondary text. **VT323**. Box-drawing frames, block-character bars, typed
   lines with a block cursor. Used for the build and for the benchmark "lab report".
3. **STUDIO** (the app itself). The real 1.0 UI: bg `#0b0c0f`, surfaces `#111216` / `#17181d`,
   text `#ececef`, accent `#ff5a4e`, ok `#3ddc97`, Inter + JetBrains Mono. The app large, camera
   moves, pointer, hand-drawn marks. Captions as lower-thirds: Anton caps on a red label-tape
   strip, with a one-line sub in Inter.

Pixel art (crisp, limited to four colours, authored on a fixed grid, 2-4 frame loops) appears as
spot illustrations in BROADCAST: a snake hauling crates for the old Python build, a small quick crab
for the Rust one. Both are our own designs.

## The CRT

One WebGL2 post effect over the whole frame, through `<HtmlInCanvas>` and a custom
`createEffect()`. It must read as a real tube, not a filter:

- barrel distortion and a rounded screen mask with soft corner vignette;
- scanlines whose darkness depends on luminance (bright areas bloom through them);
- aperture-grille RGB mask, subtle; horizontal chroma bleed (colour smears right, luma stays
  sharp); halation/bloom around bright type; slight chromatic aberration toward the edges;
- low per-frame snow, a slow 60 Hz hum bar, a tiny interlace flicker;
- scheduled glitch events (deterministic, driven by the frame number): horizontal tear bands
  with displacement, vertical-hold roll, colour drop-out, static bursts, VHS head-switching noise
  along the bottom edge.

Strength per look: BROADCAST and TERMINAL strong (distortion ~0.08); STUDIO light (distortion
~0.03, low noise) so the UI stays perfectly readable. Every change of look is a **channel change**:
4-8 frames of static, tear and roll, landing on a real "clunk" sound.

## Bookends

A photoreal 3D television in a dim mid-century room (`public/tv`: plates, spill pass, screen matte,
glass reflection, `plate.json`). Opening: the set clicks on (a horizontal line opens into the
picture, the room picks up the screen's glow) and the camera pushes in until the screen fills the
frame. Closing: pull back, the picture collapses to a line, then a dot, afterglow, dark.

## Motion

- A new visual idea every 1.5-3.5 s. A headline may stay for a whole voice line (4-7 s) while the
  picture under it keeps changing.
- Cuts land on the stressed word of the voice line and on the music's beats. The voice is the
  clock: scene lengths come from `public/vo/timing.json`, never hard-coded.
- Springs, not linear eases: damping ratio 1.0 for type slams (dry), 0.8 for UI pops (one small
  overshoot). No fade longer than 8 frames.
- Numbers are always animated (odometer roll, bar shrinking) and land with a sound.
- Nothing is ever fully still: phosphor flicker, drift, grain, a slow camera move.
- Things turn into other things: crates collapse into one file, a long bar shrinks to a sliver, a
  recording becomes a transcript, a transcript becomes pages.

## Sound

Vintage swing bed ducked about 10 dB under the voice. A sound on every cut (static, clunk), real
typewriter keys under typed text, mechanical counter clicks under number rolls, a bell on the final
figure, projector and room tone under BROADCAST, TV on/off at the bookends. Voice chain: band-limit
(about 150 Hz-5.5 kHz), gentle tube saturation, compression, mono, a touch of room. Master:
-14 LUFS integrated, true peak at most -1.5 dBTP.

## Storyboard

Times are targets; real lengths follow the voice. Script lines are in `script/script.json`.

| # | Line | Look | What happens |
|---|---|---|---|
| S0 | A0 | Bookend, BROADCAST | Dark room. The TV clicks on. Test card "PLEASE STAND BY" with the Cronista mark at its centre; push in. Card flips to "WE INTERRUPT THIS PROGRAM". On "rewritten": channel change, then a full-frame slam "REWRITTEN IN RUST" with starburst; the crab pops in. |
| S1 | A1 | BROADCAST to STUDIO | The mark assembles (REC dot and typed words become the red half and the four lines), "Cronista 1.0". Channel change to the app: it is recording, transcript lines type in live with speaker chips. Captions step: "RECORDS YOUR SCREEN", "WRITES EVERY WORD", "LIVE. ON YOUR COMPUTER." |
| S2 | A2a | BROADCAST | "EXHIBIT A: THE OLD MODEL". The real v0.8.0 window as a clipped photograph. The snake hauls a tall stack of crates (Python runtime, a web browser, libraries). A process list scrolls beside it. |
| S3 | A2b | TERMINAL | `cargo build --release` is typed, crates compile, "Finished". The crate stack collapses into one small file, `Cronista.exe`. Captions: "ONE SMALL PROGRAM", "NOTHING HIDING". |
| S4 | A2c, A2d | TERMINAL | "LAB REPORT". Three or four measured figures, one at a time: long bar for the old build, the bar shrinks, the counter rolls down, a rubber stamp lands with the ratio. Footnote with the method. |
| S5 | A3a | STUDIO | Two voices: the "Me" and "Sarah" chips, lines landing with who spoke. Hand-drawn circle on a chip. |
| S6 | A3b | STUDIO | The mode switch flips to "Audio only"; the voice orb and LED matrix react; file size shown small. |
| S7 | A3c | STUDIO | A file is dragged from a folder onto the window; the transcript fills in with a progress line. |
| S8 | A3d | STUDIO | Search box types a word, results highlight. Then Word, PDF and subtitled video fly out as pages and a small player. |
| S9 | A3e | STUDIO | Themes snap through four or five palettes on the beat; EN/ES toggle flips the UI language. |
| S10 | A4 | BROADCAST, Bookend | Badges "FREE", "OPEN SOURCE", "100% LOCAL". The GitHub address types into a terminal box. The mark. Pull back to the room; the set switches off. |
