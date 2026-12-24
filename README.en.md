<div align="center">
  <img src="host/assets/icon.png" alt="DeskGadgets logo" width="128">
  <h1>DeskGadgets</h1>
  <p><b>Lightweight, native, open-source desktop gadgets for Windows.</b><br>
  Your Logitech battery, PC stats, the time and your music, always in view.</p>

  <a href="https://github.com/deimisq/deskgadgets/releases/latest"><img alt="Latest version" src="https://img.shields.io/github/v/release/deimisq/deskgadgets?style=flat-square&label=version&color=4cc2ff"></a>
  <a href="https://github.com/deimisq/deskgadgets/actions/workflows/ci.yml"><img alt="CI" src="https://img.shields.io/github/actions/workflow/status/deimisq/deskgadgets/ci.yml?branch=main&style=flat-square&label=CI"></a>
  <a href="https://github.com/deimisq/deskgadgets/releases"><img alt="downloads" src="https://img.shields.io/github/downloads/deimisq/deskgadgets/total?style=flat-square&label=downloads&color=4cd97b"></a>
  <a href="LICENSE"><img alt="license MIT" src="https://img.shields.io/github/license/deimisq/deskgadgets?style=flat-square&label=license&color=ffb830"></a>
  <a href="https://github.com/deimisq/deskgadgets"><img alt="stars" src="https://img.shields.io/github/stars/deimisq/deskgadgets?style=flat-square&label=stars&color=ffb830"></a>
  <br>
  <img alt="Rust" src="https://img.shields.io/badge/Rust-000000?style=for-the-badge&logo=rust&logoColor=white">
  <img alt="WebAssembly" src="https://img.shields.io/badge/WebAssembly-654FF0?style=for-the-badge&logo=webassembly&logoColor=white">
  <img alt="Direct2D" src="https://img.shields.io/badge/Direct2D-5C2D91?style=for-the-badge">
  <img alt="Windows 10 / 11" src="https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4?style=for-the-badge">

  <p>
    <a href="https://github.com/deimisq/deskgadgets/releases/latest"><img alt="Download" src="https://img.shields.io/badge/Download-0078D4?style=for-the-badge" height="36"></a>
    <a href="docs/crear-gadgets.md"><img alt="Create a gadget" src="https://img.shields.io/badge/Create_a_gadget-2ea043?style=for-the-badge" height="36"></a>
  </p>
  <p>
    <a href="https://github.com/deimisq/deskgadgets/issues/new/choose">Report a bug</a> ·
    <a href="README.md">Español</a>
  </p>

  <img src="docs/assets/portada.png" alt="The Clock, Media player, System and Logitech gadgets next to the gadget center">
</div>

## Included gadgets

<table>
  <tr>
    <td align="center" width="50%"><img src="docs/assets/reloj.png" alt="Clock" width="280"><br><b>Clock</b><br>Time, week, day and year progress, and a stopwatch</td>
    <td align="center" width="50%"><img src="docs/assets/sistema.png" alt="System" width="280"><br><b>System</b><br>CPU, GPU, RAM, laptop battery, disks, network and uptime</td>
  </tr>
  <tr>
    <td align="center" width="50%"><img src="docs/assets/logitech.png" alt="Logitech" width="280"><br><b>Logitech</b><br>Battery and time left, with a low-battery warning</td>
    <td align="center" width="50%"><img src="docs/assets/reproductor.png" alt="Media player" width="280"><br><b>Media player</b><br>Controls what plays in Spotify, the browser or any other app</td>
  </tr>
  <tr>
    <td align="center" colspan="2"><img src="docs/assets/clima.png" alt="Weather" width="280"><br><b>Weather</b><br>Current weather and the next days for your city. Install it from the gallery</td>
  </tr>
</table>

The app's interface is in Spanish for now.

## Why DeskGadgets

- **Truly light.** A native Rust app that draws with Direct2D, with no embedded browser.
- **Sandboxed gadgets.** Each one is a single WebAssembly file with CPU and memory limits, and asks for permission when installed. If it uses the internet, you see which sites it connects to.
- **Built-in gallery.** Install and update gadgets in one click, verified with SHA-256.
- **Easy to place.** Snapping, multiple monitors, resizing and position lock.
- **Stays out of your games.** Hides on the monitor where a game or video is full screen. **Ctrl+Alt+G** hides or shows everything.
- **Always up to date.** Checks for new versions and tells you with a Windows notification.

## Install

1. Download **`DeskGadgets-Setup-<version>.exe`** from the [latest release](https://github.com/deimisq/deskgadgets/releases/latest).
2. Run it and choose to install just for you (no administrator rights) or for all users.
3. The gadget center opens: turn gadgets on, place them and set them up there.

> [!NOTE]
> The installer is not signed yet, so Windows SmartScreen may warn you: *More info → Run anyway*.

**Requirements:** Windows 10 or 11. The Logitech gadget needs [Logitech G HUB](https://www.logitechg.com/innovation/g-hub.html) running.

## Write your own gadget

A gadget is a function that returns its interface. This one shows the time:

```rust
use gadget_sdk::{host, json, ui::*, Value};

gadget_sdk::gadget!(r#"{"id":"hola","name":"Hola","version":"0.1.0","author":"yo",
  "description":"Hora actual","interval_ms":1000,"width":260,"permissions":[]}"#, update);

fn update() -> Value {
    let t = host::call("time.now", &json!({}));
    col(4.0, vec![
        styled("Hola", 14.0, 600, "dim"),
        styled(t["time"].as_str().unwrap_or("--:--"), 40.0, 300, "fg"),
    ])
}
```

Use Rust with the included SDK, or any language that compiles to WebAssembly. The [gadget guide](docs/crear-gadgets.md) (in Spanish) covers the SDK, permissions, UI components and publishing to the gallery.

### How it works

```mermaid
flowchart LR
  G["Gadget (.wasm)"] <-->|"host.call"| H["DeskGadgets (Rust)"]
  G -->|"UI (JSON)"| H
  H --> S["Windows · G HUB"]
  H --> D["Direct2D"]
```

A gadget has no file, network or process access of its own: it can only ask the app for data, and only for what you allowed.

## Build

```powershell
rustup target add wasm32-unknown-unknown
./build.ps1
```

The output goes to `dist/`. The installer also needs [Inno Setup 6](https://jrsoftware.org/isinfo.php).

## Contributing

Bugs, ideas and new gadgets are welcome, in Spanish or English. Open an [issue](https://github.com/deimisq/deskgadgets/issues/new/choose) or a pull request.

## License

[MIT](LICENSE). DeskGadgets is an independent project, not affiliated with Logitech or Microsoft.
