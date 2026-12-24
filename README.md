<div align="center">
  <img src="host/assets/icon.png" alt="Logo de DeskGadgets" width="128">
  <h1>DeskGadgets</h1>
  <p><b>Gadgets de escritorio para Windows, ligeros, nativos y de código abierto.</b><br>
  La batería de tus Logitech, el estado de tu PC, la hora y tu música, siempre a la vista.</p>

  <a href="https://github.com/deimisq/deskgadgets/releases/latest"><img alt="Última versión" src="https://img.shields.io/github/v/release/deimisq/deskgadgets?style=flat-square&label=versi%C3%B3n&color=4cc2ff"></a>
  <a href="https://github.com/deimisq/deskgadgets/actions/workflows/ci.yml"><img alt="CI" src="https://img.shields.io/github/actions/workflow/status/deimisq/deskgadgets/ci.yml?branch=main&style=flat-square&label=CI"></a>
  <a href="https://github.com/deimisq/deskgadgets/releases"><img alt="descargas" src="https://img.shields.io/github/downloads/deimisq/deskgadgets/total?style=flat-square&label=descargas&color=4cd97b"></a>
  <a href="LICENSE"><img alt="licencia MIT" src="https://img.shields.io/github/license/deimisq/deskgadgets?style=flat-square&label=licencia&color=ffb830"></a>
  <a href="https://github.com/deimisq/deskgadgets"><img alt="estrellas" src="https://img.shields.io/github/stars/deimisq/deskgadgets?style=flat-square&label=estrellas&color=ffb830"></a>
  <br>
  <img alt="Rust" src="https://img.shields.io/badge/Rust-000000?style=for-the-badge&logo=rust&logoColor=white">
  <img alt="WebAssembly" src="https://img.shields.io/badge/WebAssembly-654FF0?style=for-the-badge&logo=webassembly&logoColor=white">
  <img alt="Direct2D" src="https://img.shields.io/badge/Direct2D-5C2D91?style=for-the-badge">
  <img alt="Windows 10 / 11" src="https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4?style=for-the-badge">

  <p>
    <a href="https://github.com/deimisq/deskgadgets/releases/latest"><img alt="Descargar" src="https://img.shields.io/badge/Descargar-0078D4?style=for-the-badge" height="36"></a>
    <a href="docs/crear-gadgets.md"><img alt="Crea tu gadget" src="https://img.shields.io/badge/Crea_tu_gadget-2ea043?style=for-the-badge" height="36"></a>
  </p>
  <p>
    <a href="docs/uso.md">Guía de uso</a> ·
    <a href="https://github.com/deimisq/deskgadgets/issues/new/choose">Reportar un error</a> ·
    <a href="README.en.md">English</a>
  </p>

  <img src="docs/assets/portada.png" alt="Los gadgets Reloj, Reproductor, Sistema y Logitech junto al Centro de gadgets">
</div>

## Gadgets incluidos

<table>
  <tr>
    <td align="center" width="50%"><img src="docs/assets/reloj.png" alt="Reloj" width="280"><br><b>Reloj</b><br>Hora, semana, progreso del día y del año, y cronómetro</td>
    <td align="center" width="50%"><img src="docs/assets/sistema.png" alt="Sistema" width="280"><br><b>Sistema</b><br>CPU, GPU, RAM, batería del portátil, discos, red y tiempo encendido</td>
  </tr>
  <tr>
    <td align="center" width="50%"><img src="docs/assets/logitech.png" alt="Logitech" width="280"><br><b>Logitech</b><br>Batería y autonomía, con aviso de batería baja</td>
    <td align="center" width="50%"><img src="docs/assets/reproductor.png" alt="Reproductor" width="280"><br><b>Reproductor</b><br>Controla lo que suena en Spotify, el navegador u otra app</td>
  </tr>
  <tr>
    <td align="center" colspan="2"><img src="docs/assets/clima.png" alt="Clima" width="280"><br><b>Clima</b><br>Tiempo actual y próximos días de tu ciudad. Se instala desde la galería</td>
  </tr>
</table>

## Por qué DeskGadgets

- **Ligero de verdad.** App nativa en Rust que dibuja con Direct2D, sin navegador embebido.
- **Gadgets aislados.** Cada uno es un único archivo WebAssembly en un sandbox, con límites de CPU y memoria, y te pide permiso al instalarlo. Si usa internet, te muestra a qué sitios se conecta.
- **Galería integrada.** Instala y actualiza gadgets con un clic, con verificación SHA-256.
- **Se colocan solos.** Acople automático, varios monitores, tamaño ajustable y bloqueo de posición.
- **No molesta al jugar.** Se oculta en el monitor donde hay un juego o vídeo a pantalla completa. **Ctrl+Alt+G** oculta o muestra todo.
- **Siempre al día.** Busca versiones nuevas y te avisa con una notificación de Windows.

## Instalación

1. Descarga **`DeskGadgets-Setup-<versión>.exe`** de la [última versión](https://github.com/deimisq/deskgadgets/releases/latest).
2. Ejecútalo y elige instalar solo para ti (sin permisos de administrador) o para todos los usuarios.
3. Se abre el **Centro de gadgets**, donde los activas, colocas y configuras.

> [!NOTE]
> El instalador todavía no está firmado, así que Windows SmartScreen puede avisar: *Más información → Ejecutar de todas formas*.

**Requisitos:** Windows 10 u 11. El gadget Logitech necesita [Logitech G HUB](https://www.logitechg.com/innovation/g-hub.html) abierto.

Todos los detalles están en la [guía de uso](docs/uso.md).

## Crea tu propio gadget

Un gadget es una función que devuelve su interfaz. Este muestra la hora:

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

Puedes usar Rust con el SDK incluido, o cualquier lenguaje que compile a WebAssembly. La [guía para crear gadgets](docs/crear-gadgets.md) explica el SDK, los permisos, los componentes de interfaz y cómo publicar en la galería.

### Cómo funciona

```mermaid
flowchart LR
  G["Gadget (.wasm)"] <-->|"host.call"| H["DeskGadgets (Rust)"]
  G -->|"UI (JSON)"| H
  H --> S["Windows · G HUB"]
  H --> D["Direct2D"]
```

El gadget no tiene acceso propio a archivos, red ni procesos: solo puede pedir datos a la app, y solo los que permitiste.

## Compilar

```powershell
rustup target add wasm32-unknown-unknown
./build.ps1
```

El resultado queda en `dist/`. Más detalles en [CONTRIBUTING.md](CONTRIBUTING.md).

## Contribuir

Los errores, las ideas y los gadgets nuevos son bienvenidos. Lee [cómo contribuir](CONTRIBUTING.md) o abre un [issue](https://github.com/deimisq/deskgadgets/issues/new/choose). Si DeskGadgets te sirve, una ⭐ ayuda a que más gente lo encuentre.

## Licencia

[MIT](LICENSE). DeskGadgets es un proyecto independiente, sin relación con Logitech ni con Microsoft.
