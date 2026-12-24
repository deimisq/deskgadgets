# Contribuir a DeskGadgets

Gracias por tu interés. Se aceptan errores, ideas, gadgets nuevos y mejoras a la app.

- **¿Encontraste un error o tienes una idea?** Abre un [issue](https://github.com/deimisq/deskgadgets/issues/new/choose).
- **¿Quieres crear un gadget?** Empieza por [Crear y publicar gadgets](docs/crear-gadgets.md).

## Requisitos

- Windows 10 u 11.
- [Rust](https://rustup.rs) estable y reciente, y PowerShell.
- Opcional, para generar el instalador: [Inno Setup 6](https://jrsoftware.org/isinfo.php) (`winget install JRSoftware.InnoSetup`). Sin él, `build.ps1` genera todo lo demás.

## Compilar

```powershell
rustup target add wasm32-unknown-unknown
./build.ps1
```

`build.ps1` compila los gadgets (`gadgets/*`) a Wasm, los incluye en el anfitrión (`host/bundled/`), compila el anfitrión y deja todo en `dist/`:

- `dist/DeskGadgets.exe`
- `dist/DeskGadgets-Setup-<versión>.exe` (instalador, desde `installer/DeskGadgets.iss`, si Inno Setup está instalado)
- `dist/<gadget>.wasm` (uno por gadget)
- `registry/index.json` actualizado (ver [Publicar en la galería](docs/crear-gadgets.md#publicar-en-la-galería))

Parámetro opcional: `./build.ps1 -Owner tu-usuario-github`.

Compila una vez con `build.ps1` antes de usar `cargo` directamente: la app incluye los gadgets que ese script deja en `host/bundled/`.

El icono de la aplicación va incrustado en el `.exe` (`host/app.rc`, `host/assets/icon.ico`; se puede regenerar con `host/assets/gen_icon.py`).

## Estructura

| Carpeta | Contenido |
|---|---|
| `host/` | La app: ventanas, dibujo, motor Wasm, permisos, galería y actualizaciones |
| `sdk/` | SDK en Rust para crear gadgets |
| `gadgets/` | Los gadgets incluidos |
| `registry/` | La galería: índice y paquetes `.wasm` publicados |
| `installer/` | Instalador (Inno Setup) |
| `docs/` | Documentación |

## Enviar un cambio

1. Haz un fork y crea una rama.
2. Comprueba que `./build.ps1` y `cargo test --workspace` terminan bien.
3. Si cambias un gadget, sube **solo** la `version` de su manifiesto, no la de la app. Los `.wasm` ya publicados en `registry/gadgets/` no se modifican.
4. Abre un pull request que explique qué cambia y cómo lo probaste. Si es visual, agrega una captura.

Al contribuir aceptas que tu aportación se publique bajo la [licencia MIT](LICENSE).
