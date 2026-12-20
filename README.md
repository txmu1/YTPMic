<div align="center">

<img src="docs/logo-white.png" width="128" alt="YTPMic">

**Live YTP microphone effects for Discord and games. Reverse, stutter, loud mic, autotune, chaos, and a built-in soundboard.**

Single `.exe` · No Python or installation required · Windows 10/11 · 9 languages

[**Download Latest Release**](../../releases/latest) · [Telegram](https://t.me/TamuiSokolov) · [Discord](https://discord.com/users/897960977553825852)

</div>

![YTPMic Effects](docs/screenshots/effects.png)

## Features

- **12 Hotkey Effects.** Hold a key to activate an effect. Hotkeys work globally, even when other windows are focused, including games and Discord. Normal keyboard input is never blocked.
- **Custom Key Bindings.** Assign any keyboard key or mouse button, including the middle and side buttons. Supports both Hold and Toggle modes.
- **Loud Mic.** Turn even a cheap microphone into a loud, heavily distorted, overdriven mic without adding bass. Independent volume control lets you adjust the output level.
- **Chaos Mode.** Randomly switches between reverse, stutter, and vinyl slowdown while the assigned key is held. Customize the speed and intensity.
- **Autotune.** Select a musical key manually or use Auto mode to detect the key from your voice.
- **Built-in Soundboard.** Play WAV, MP3, OGG, and FLAC files up to 60 seconds long. Create playlists, pause playback, reorder sounds with drag and drop, assign individual hotkeys, and adjust each sound's volume. You can also mute your microphone during soundboard playback.
- **Mic Monitoring.** Hear your own voice through a second audio output with independent volume control. Can be enabled while streaming.
- **Presets & Settings.** Settings are saved automatically. Create and manage named presets for different effect configurations.
- **9 Languages.** English, Russian, Ukrainian, German, Spanish, French, Polish, Portuguese, and Turkish.

### Default Hotkeys

| Key | Effect | Key | Effect |
|:---:|---|:---:|---|
| F1 | Reverse Clip | F7 | Autotune |
| F2 | Stutter | F8 | Censor |
| F3 | Loud Mic | F9 | Robot |
| F4 | Random Pitch Shift | F10 | Radio |
| F5 | Vinyl Slowdown | F11 | Demon |
| F6 | Reverb | F12 | Chaos |

## Discord Setup

1. Download and install the free [VB-CABLE](https://vb-audio.com/Cable/), then restart your PC.
2. Download `YTPMic-x.y.z.zip` from [Releases](../../releases/latest).
3. Extract the archive and launch `YTPMic.exe`.
4. Open the **Devices** tab:
   - **Microphone Input:** Select your actual microphone.
   - **Streaming Output:** Select `CABLE Input`.
5. In Discord, open Settings → Voice & Video:
   - Set **Input Device** to `CABLE Output`.
6. If Discord suppresses or removes your effects, disable its noise suppression.
7. Click **Start** in the bottom-right corner of YTPMic.

> **Windows SmartScreen Notice:** YTPMic is currently unsigned. Windows may display "Windows protected your PC" when launching the application. Click **More info** → **Run anyway** if you trust the downloaded release.

## Screenshots

<p align="center">
  <img src="docs/screenshots/soundboard.png" width="49%" alt="YTPMic Soundboard">
  <img src="docs/screenshots/about.png" width="49%" alt="YTPMic About">
</p>

## Configuration

All settings are stored in:

`%APPDATA%\YTP Mic\settings.json`

The configuration includes:

- Audio devices
- Key bindings
- Effect settings
- Soundboard sounds and playlists
- Saved presets

**Corrupted configuration recovery:** If the settings file becomes corrupted, YTPMic automatically renames it to `settings.broken.json` instead of deleting it.

## Building from Source

### Requirements

- [Rust](https://rustup.rs) (stable)
- Windows or Linux with MinGW-w64 for GNU cross-compilation

### Windows (MSYS2 / MinGW)

Build the release version with the application icon embedded:

```sh
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
```

### Linux → Windows (Cross-compilation)

Install MinGW-w64 and build the Windows executable:

```sh
sudo apt install mingw-w64
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
```

### Build Output

The compiled executable will be located at:

```text
target/x86_64-pc-windows-gnu/release/ytp_mic.exe
```

The application icon and version information are embedded by `build.rs` using `windres`.

**MSVC Support:** The project can also be built using the MSVC toolchain, but the resulting executable will not include the application icon.

### Running Tests

```sh
cargo test --release
```

## Technical Details

- **GUI:** [egui / eframe](https://github.com/emilk/egui) with OpenGL rendering and a custom-shader 3D logo.
- **Audio Engine:** Windows MME (`waveIn` / `waveOut`), the same audio API used by applications such as Discord and OBS.
- **Audio Processing:** Custom real-time DSP implementation written in Rust.
- **Soundboard Decoder:** [Symphonia](https://github.com/pdeljanov/Symphonia) for audio file decoding.
- **Global Hotkeys:** Uses Windows `GetAsyncKeyState` polling instead of keyboard hooks.

### Project Structure

| File | Description |
|---|---|
| `src/dsp.rs` | Audio effects, Chaos mode, soundboard mixer, and pitch detection |
| `src/audio.rs` | Windows MME audio devices and audio streaming |
| `src/ui.rs` | Main application window and UI tabs |
| `src/keys.rs` | Global hotkeys and key binding management |
| `src/lang.rs` | Localization for 9 languages |
| `src/logo3d.rs` | 3D logo displayed in the About tab |
| `src/settings.rs` | Configuration management and settings persistence |

## Credits

**Created by txmui**

- [GitHub](https://github.com/txmu1)
- [Telegram](https://t.me/TamuiSokolov)
- [Discord](https://discord.com/users/897960977553825852)

### Licenses

- **Fira Sans:** SIL Open Font License 1.1.
- **Third-party dependencies:** See `THIRD_PARTY_LICENSES.txt` for individual library licenses.
