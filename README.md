<p align="center">
  <img src="static/piano.svg" width="84" alt="">
</p>

<h1 align="center">Transkun UI</h1>

<p align="center">
  Turn a solo piano recording into an editable MIDI file on your computer.
</p>

<p align="center">
  <a href="https://github.com/Thomasgsn/Transkunui/releases/download/v0.2.0/TranskunUI-0.2.0-Windows-x64.exe"><b>Download for Windows x64</b></a> &nbsp;·&nbsp;
  <a href="#your-first-transcription">Walkthrough</a> &nbsp;·&nbsp;
  <a href="#troubleshooting">Troubleshooting</a> &nbsp;·&nbsp;
  <a href="#development">Development</a>
</p>

![Transkun UI showing the audio drop area and file picker](docs/screenshots/home.png)

Transkun UI runs the **Transkun 2.0** model locally on your CPU or NVIDIA GPU.
Drop in a recording, listen to it, and export the detected notes, velocities,
and pedal events to your DAW or notation editor.

## Installation

**[Download Transkun UI for Windows x64](https://github.com/Thomasgsn/Transkunui/releases/download/v0.2.0/TranskunUI-0.2.0-Windows-x64.exe)**

1. Run the installer on 64-bit Windows 10 or 11. The CPU engine and piano model are included.
2. Optionally select **NVIDIA acceleration** if your driver supports CUDA 12.8. This downloads an additional 2.7 GiB. Allow 8 GB of free space during setup.
3. Open **Transkun UI** from the Start menu or desktop. Closing the window stops the app.

The desktop app runs offline in its own window. It needs no compiler, external browser or local server. The window uses [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/).

<details>
<summary>Extract without creating shortcuts or registering an uninstaller</summary>

Run this in PowerShell from the download folder. Choose a new destination folder and keep the path last.

```powershell
Start-Process .\TranskunUI-0.2.0-Windows-x64.exe -Wait -ArgumentList "/S /PORTABLE /D=$env:USERPROFILE\TranskunUI"
& "$env:USERPROFILE\TranskunUI\cpu\TranskunUI.exe"
```

Keep the extracted files together. History and WebView2 data still live in your Windows profile.
</details>

The installer is unsigned. You can compare the SHA-256 printed by PowerShell with the checksum on the [release page](https://github.com/Thomasgsn/Transkunui/releases/tag/v0.2.0).

```powershell
Get-FileHash .\TranskunUI-0.2.0-Windows-x64.exe -Algorithm SHA256
```

## Your first transcription

1. Drag a solo piano recording onto the page or select **Choose a file**.
2. Listen to the preview. Leave **Automatic** selected or choose a processing device.
3. Select **Transcribe to MIDI**. The first run loads the model into memory.
4. Select **Download MIDI** and choose where to save the `.mid` file. Open it in your music software.

| Preview and device selection | Download and local history |
| :---: | :---: |
| ![Audio preview with the NVIDIA GPU selected](docs/screenshots/preview.png) | ![Three notes detected in a C major chord, with a MIDI download button](docs/screenshots/result.png) |

**Input** · WAV, MP3, FLAC or Ogg Vorbis. Mono or stereo, 1–192 kHz,
0.1 seconds to 30 minutes, up to 200 MB per file. One transcription runs at a time.
Preview playback depends on browser codec support.

**Output** · Standard MIDI with 960 ticks per quarter note. The model
estimates performance timing, key velocities, and sustain and soft pedal changes.
Review the result by ear, especially when other instruments are present.

**Privacy** · The desktop app opens no listening port. Audio is processed
in memory. The app saves MIDI files and metadata, including original filenames,
under `%LOCALAPPDATA%\Transkun UI\history`. Uninstalling keeps this folder. Deleting an entry leaves your original recording and any
downloaded copies intact.

## Troubleshooting

| Symptom | What to try |
| --- | --- |
| `cargo` or `link.exe` is missing | Check the Rust and Visual Studio prerequisites, then reopen PowerShell. |
| GPU is missing or runs out of memory | Choose **CPU**. For acceleration, check your NVIDIA driver and CUDA build. |
| Setup reports a different LibTorch build | Close the app, rename `.native\torch` to a backup folder, run `cargo clean`, then rerun setup with `cpu` or `cuda`. |
| No notes detected | Try a clearer piano-only recording or export a short section as a PCM WAV. |

## Development

### Build from source

Install these tools once, then open a new PowerShell window.

- [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with **Desktop development with C++**, the MSVC x64 toolchain and a Windows SDK.
- [Rust via rustup](https://rustup.rs/) with the default stable MSVC toolchain.
- [Git for Windows](https://git-scm.com/download/win) for cloning. You can also [download the ZIP](https://github.com/Thomasgsn/Transkunui/archive/refs/heads/main.zip) and extract it.

```powershell
git clone https://github.com/Thomasgsn/Transkunui.git
cd Transkunui
.\setup.cmd
.\Start.cmd
```

If you downloaded the ZIP, run the last two commands from the extracted folder.

Setup downloads the checkpoint, LibTorch 2.9 and wasm-bindgen, verifies the
archive checksums, and compiles the app. **The first build takes several minutes.**
Allow extra disk space for the build tools, archives and extracted libraries.

| Build | Command | When to use it |
| --- | --- | --- |
| Automatic | `.\setup.cmd` | Selects CUDA when `nvidia-smi` is on PATH, otherwise CPU |
| CPU | `.\setup.cmd cpu` | Smaller download, about 110 MB for LibTorch |
| NVIDIA | `.\setup.cmd cuda` | CUDA 12.8 compatible driver, about 2.7 GiB for LibTorch |

Start.cmd launches the desktop window and keeps the source checkout's history in `history/`.
To rebuild, close the app and rerun the same setup command. For browser development only,
launch the binary with `--serve --open` to explicitly enable loopback HTTP.

### Tests

The following PowerShell commands run the
Rust tests, including inference on a synthetic chord held across a segment boundary.

```powershell
$env:LIBTORCH = "$PWD\.native\torch"
$env:PATH = "$env:LIBTORCH\lib;$env:PATH"
cargo test --locked --release -- --include-ignored
```

- [Audio decoding and resampling](src/audio.rs) uses Symphonia and Rubato.
- [Model inference](src/model.rs) uses tch and LibTorch. A [tensor manifest](src/weights.json) maps the pinned checkpoint to its float32 tensors.
- [Transcription](src/transcribe.rs) decodes overlapping windows, merges sustained notes and writes MIDI with midly.
- [Desktop shell](src/desktop.rs) hosts the [WebAssembly UI](web/src/lib.rs) and routes requests to Rust in memory. Set `TRANSKUN_HISTORY` to use a separate history directory.

### Windows packaging

After building the UI, [build.ps1](packaging/build.ps1) compiles both native binaries and runs [NSIS](packaging/windows.nsi).
Supply `-CpuTorch` and `-CudaTorch` pointing to extracted LibTorch 2.9 roots, `-CpuArchive` pointing to the verified CPU wheel,
`-Crt` pointing to the x64 MSVC redistributable DLL folder and `-MakeNsis` pointing to NSIS 3.13's `makensis.exe`.

## Credits

The inference implementation is based on [Transkun by Yujia Yan](https://github.com/Yujia-Yan/Skipping-The-Frame-Level)
and the work of Yujia Yan and Zhiyao Duan on
[automatic piano transcription](https://arxiv.org/abs/2404.09466).
Setup extracts the original model from [Transkun 2.0.1](https://pypi.org/project/transkun/2.0.1/).
See the [upstream MIT notice](TRANSKUN-LICENSE.txt).
