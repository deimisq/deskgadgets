# DeskGadgets

Gadgets de escritorio para Windows, ligeros y de cÃ³digo abierto. El anfitriÃ³n es una aplicaciÃ³n nativa en Rust que dibuja con Direct2D/DirectWrite sobre ventanas con transparencia por pÃ­xel. Los gadgets son plugins de **WebAssembly** aislados en un sandbox: un Ãºnico archivo `.wasm` que se instala, se actualiza y se quita sin tocar el anfitriÃ³n.

Incluye tres gadgets de serie: **Reloj**, **Sistema** (CPU, RAM, discos, red, tiempo encendido) y **Logitech** (baterÃ­a y estado de tus dispositivos vÃ­a G HUB).

## CaracterÃ­sticas

- AnfitriÃ³n nativo y pequeÃ±o (Rust + Direct2D), sin navegador embebido ni runtime pesado.
- Gadgets en WebAssembly (intÃ©rprete `wasmi`) con lÃ­mites de CPU y memoria.
- Interfaz declarativa: el gadget devuelve un Ã¡rbol JSON y el anfitriÃ³n lo dibuja (columnas, filas, texto, iconos, barras, anillos, grÃ¡ficas).
- Escribe gadgets en Rust (con el SDK incluido) o en cualquier lenguaje que compile a Wasm.
- GalerÃ­a en lÃ­nea con descarga solo por HTTPS y verificaciÃ³n SHA-256.
- Permisos declarados en el manifiesto y confirmados por el usuario al instalar.
- Soporte multimonitor, DPI por monitor, color de acento de Windows, posiciÃ³n recordada por gadget.
- Icono en la bandeja, inicio con Windows opcional, instancia Ãºnica.

## Requisitos

- Windows 10 u 11.
- Para el gadget Logitech: Logitech G HUB instalado y en ejecuciÃ³n.
- Para compilar: Rust (rustup) y PowerShell.

## Compilar

```powershell
rustup target add wasm32-unknown-unknown
./build.ps1
```

`build.ps1` compila los gadgets (`gadgets/*`) a Wasm, los incluye en el anfitriÃ³n (`host/bundled/`), compila el anfitriÃ³n y deja todo en `dist/`:

- `dist/DeskGadgets.exe`
- `dist/<gadget>.wasm` (uno por gadget)
- `registry/index.json` actualizado (ver [Publicar](#publicar-en-la-galerÃ­a))

ParÃ¡metros opcionales: `./build.ps1 -Owner tu-usuario-github -Tag v0.1.0`.

## Uso

1. Ejecuta `DeskGadgets.exe`. En el primer arranque se instalan los gadgets incluidos.
2. Aparece un icono en la bandeja del sistema. Clic izquierdo: ocultar/mostrar todos los gadgets. Clic derecho: menÃº general.
3. Clic derecho sobre un gadget: menÃº del gadget. **Arrastra** desde cualquier punto del gadget para moverlo; la posiciÃ³n se guarda por monitor.

MenÃº de un gadget:

- **Siempre encima**: activado, el gadget queda sobre las demÃ¡s ventanas. Desactivado (modo escritorio), queda al fondo, bajo todas las ventanas.
- **Mostrar en**: elige el monitor.
- **Quitar del escritorio**: lo desactiva (se puede reactivar desde *Gadgets*).

MenÃº de la bandeja:

- **Gadgets**: activar/desactivar cada gadget instalado.
- **GalerÃ­a en lÃ­nea**: cargar el Ã­ndice, instalar o actualizar.
- **Instalar desde archivoâ€¦**: instala un `.wasm` local.
- **Desinstalar**, **Abrir carpeta de gadgets**, **Actualizar ahora**, **Ocultar/Mostrar gadgets**, **Iniciar con Windows**, **Salir**.

Archivos de datos en `%APPDATA%\DeskGadgets\`:

| Ruta | Contenido |
|------|-----------|
| `gadgets\*.wasm` | Gadgets instalados (`<id>.wasm`) |
| `config.json` | `registry_url`, y por gadget: `enabled`, `topmost`, `monitor`, `x`, `y` |
| `log.txt` | Registro del anfitriÃ³n (errores de dibujo), Ãºtil al desarrollar |

Para usar tu propia galerÃ­a, cambia `registry_url` en `config.json`. El valor por defecto apunta a `https://raw.githubusercontent.com/deimisq/deskgadgets/main/registry/index.json`; sustituye `OWNER` por el usuario/organizaciÃ³n de tu repositorio (compilado en `host/src/main.rs`).

## Crear tu propio gadget

Un gadget es un mÃ³dulo Wasm que exporta `update()`. El anfitriÃ³n lo llama cada `interval_ms`; el gadget pide datos al anfitriÃ³n y devuelve un Ã¡rbol de UI en JSON.

### Ejemplo mÃ­nimo en Rust

`Cargo.toml`:

```toml
[package]
name = "gadget-hola"
version = "0.1.0"
edition = "2024"

[lib]
crate-type = ["cdylib"]

[dependencies]
gadget-sdk = { path = "../../sdk" }   # ajusta la ruta al SDK del repositorio

[profile.release]
opt-level = "s"
lto = true
```

`src/lib.rs`:

```rust
use gadget_sdk::{host, json, ui::*, Value};

gadget_sdk::gadget!(r#"{"id":"hola","name":"Hola","version":"0.1.0","author":"yo",
  "description":"Hora actual","interval_ms":1000,"width":260,"permissions":[]}"#, update);

fn update() -> Value {
    let t = host::call("time.now", &json!({}));
    col(4.0, vec![
        styled("Hola", 14.0, 600, "dim"),
        styled(t["time"].as_str().unwrap_or("--:--"), 40.0, 300, "fg"),
        with(bar(t["seconds"].as_f64().unwrap_or(0.0) / 59.0, "accent"), "h", 2),
    ])
}
```

Compilar e instalar:

```powershell
cargo build --release --target wasm32-unknown-unknown
# resultado: target/wasm32-unknown-unknown/release/gadget_hola.wasm
```

InstÃ¡lalo con **Instalar desde archivoâ€¦** o copiÃ¡ndolo a `%APPDATA%\DeskGadgets\gadgets\` (el id del manifiesto da el nombre del archivo al instalar desde el menÃº). Para que `build.ps1` lo incluya, colÃ³calo en `gadgets/<nombre>/` como paquete `gadget-<nombre>`.

La macro `gadget!` incrusta el manifiesto en la secciÃ³n personalizada `gadget` del Wasm y exporta `update`. El SDK ofrece `host::call`, `host::log` y los constructores `ui::{col, row, text, styled, icon, bar, ring, spark, divider, with, level_color}`. Los nodos son JSON plano: tambiÃ©n puedes escribirlos a mano.

### Referencia de la ABI

Para implementar gadgets en otros lenguajes. El mÃ³dulo debe **exportar** `memory` y `update`, e **importar** del mÃ³dulo `host`:

| Import (`host`) | Firma Wasm | DescripciÃ³n |
|-----------------|-----------|-------------|
| `call` | `(method_ptr, method_len, args_ptr, args_len) -> result_len` (i32) | Invoca una capacidad. `method` es texto UTF-8, `args` es JSON (si no es vÃ¡lido se toma como `null`). El resultado JSON queda pendiente; devuelve su longitud en bytes. |
| `take` | `(dst_ptr)` | Copia el resultado pendiente a `dst_ptr` y lo descarta. Reserva `result_len` bytes antes de llamar. |
| `ui` | `(ptr, len)` | EnvÃ­a el Ã¡rbol de UI (JSON UTF-8). MÃ¡ximo 1 MiB; si excede, se ignora. |

| Export | Firma | DescripciÃ³n |
|--------|-------|-------------|
| `update` | `() -> ()` | Se llama cada `interval_ms`; debe llamar a `host.ui` una vez. |
| `memory` | memoria | Necesaria para que el anfitriÃ³n lea y escriba. |

Flujo tÃ­pico en `update`: `call` â†’ reservar `result_len` bytes â†’ `take` â†’ analizar JSON â†’ construir el Ã¡rbol â†’ `ui`.

LÃ­mites por instancia:

- **Combustible**: 200 000 000 unidades por llamada a `update` (corta bucles infinitos).
- **Memoria**: 64 MiB.
- Si `update` falla (trap, combustible agotado), el gadget se marca como roto, se muestra un error y no se vuelve a llamar hasta recargar. Si no se llama a `ui`, se muestra Â«El gadget no devolviÃ³ nadaÂ»; si el JSON es invÃ¡lido, Â«UI invÃ¡lidaÂ».

### Manifiesto

JSON en la secciÃ³n personalizada `gadget` del archivo `.wasm`.

| Campo | Tipo | Por defecto | DescripciÃ³n |
|-------|------|-------------|-------------|
| `id` | texto | (obligatorio) | 1â€“64 caracteres: `a-z`, `0-9`, `-`, `_`. Nombre de archivo al instalar. |
| `name` | texto | (obligatorio) | Nombre visible. |
| `version` | texto | (obligatorio) | VersiÃ³n (se compara con la galerÃ­a). |
| `author` | texto | `""` | Autor. |
| `description` | texto | `""` | Se muestra al instalar. |
| `interval_ms` | entero | `2000` | Periodo de `update`; se limita a 250â€“3 600 000. |
| `width` | nÃºmero | `280` | Ancho en DIPs; se limita a 120â€“640. |
| `permissions` | lista | `[]` | Permisos solicitados; uno desconocido invalida el paquete. |

### MÃ©todos del anfitriÃ³n (`host.call`)

Los errores devuelven `{"error": "..."}`.

**`time.now`** (sin permiso). Resultado:

```json
{"time":"14:05","date":"domingo, 13 de diciembre de 2026","hour":14,"minute":5,
 "seconds":9,"year":2026,"month":12,"day":13,"weekday":0}
```

`time` y `date` usan el formato regional del sistema; `weekday` va de 0 (domingo) a 6.

**`system.stats`** (permiso `system`). Se comparte una muestra entre gadgets durante ~0,9 s.

```json
{"cpu":12.5,"ram_used":8589934592,"ram_total":34359738368,
 "disks":[{"name":"C:","free":123456789,"total":512110190592}],
 "net_down":10240.0,"net_up":2048.0,"uptime_s":90061}
```

`cpu` en 0â€“100; memoria y discos en bytes (solo discos fijos); `net_down`/`net_up` en bytes por segundo (solo adaptadores fÃ­sicos); la primera muestra de red/CPU puede dar 0.

**`logitech.get`** (permiso `logitech`). Argumento `{"path": "/..."}` (debe empezar por `/`, menos de 200 caracteres). Hace un GET de solo lectura al agente local de G HUB y devuelve su `payload`; `null` si la ruta no existe para ese dispositivo; `{"error":"G HUB no disponible"}` si no se puede conectar. Rutas usadas por el gadget incluido: `/devices/list` y `/battery/<id>/state`.

**`log`** (sin permiso). Acepta un texto; actualmente el anfitriÃ³n lo descarta.

### Permisos

| Permiso | Se muestra al instalar | Habilita |
|---------|------------------------|----------|
| `system` | Leer uso de CPU, memoria, discos y red | `system.stats` |
| `logitech` | Leer tus dispositivos Logitech desde G HUB | `logitech.get` |

`time.*` y `log` no requieren permiso. Llamar a un mÃ©todo sin su permiso devuelve un error.

### Nodos de UI

Todo nodo es un objeto con `"t"` (tipo). El gadget se dibuja con 16 de margen interior. El nodo raÃ­z suele ser `col`.

| Tipo | Propiedades | Notas |
|------|-------------|-------|
| `col` | `children`, `gap` (6) | Apila en vertical. `margin_top` de un hijo aÃ±ade espacio previo. |
| `row` | `children`, `gap` (8) | Horizontal, centrado vertical. Los hijos con `flex` reparten el espacio libre; `bar`, `spark` y `col` tienen `flex` 1 por defecto. |
| `text` | `v`, `size` (13), `weight` (400; 100â€“900), `color` (`fg`), `align` (`left`/`center`/`right`), `wrap` (false) | Sin `wrap`, el texto largo se recorta con Â«â€¦Â». |
| `icon` | igual que `text`, `size` 16 | Glifo de Segoe Fluent Icons (o Segoe MDL2 Assets), p. ej. `"î¥¢"`. Con `w` fijo se centra. |
| `bar` | `v` (0â€“1), `h` (6), `color` (`accent`) | Barra de progreso. |
| `ring` | `v` (0â€“1), `size` (56), `color` (`accent`), `label`, `sub`, `label_color` (`fg`) | Anillo con texto central y texto secundario. |
| `spark` | `values` (lista de 0â€“1, mÃ¡s antiguo primero), `h` (32), `color` (`accent`) | GrÃ¡fica de lÃ­nea con relleno; necesita 2 valores o mÃ¡s. |
| `divider` | â€” | LÃ­nea fina de 1 px. |

Propiedades comunes: `w` (ancho fijo), `flex` (peso dentro de `row`), `margin_top` (dentro de `col`).

Colores: `fg`, `dim`, `faint`, `accent` (color de acento de Windows), `good`, `warn`, `bad`, `track`, o `#RRGGBB` / `#RRGGBBAA`.

## Publicar en la galerÃ­a

1. Compila (`./build.ps1 -Owner tu-usuario -Tag v0.1.0`) y adjunta cada `.wasm` de `dist/` a una release de GitHub con ese tag.
2. `registry/index.json` es una lista de entradas (el script lo genera):

```json
[
  {
    "id": "hola",
    "name": "Hola",
    "version": "0.1.0",
    "author": "yo",
    "url": "https://github.com/tu-usuario/deskgadgets/releases/download/v0.1.0/hola.wasm",
    "sha256": "<hash SHA-256 del .wasm en minÃºsculas>"
  }
]
```

3. Calcula el hash con `Get-FileHash dist/hola.wasm -Algorithm SHA256` y confirma el Ã­ndice en el repositorio. El anfitriÃ³n comprueba que el hash coincide y que el `id` del paquete es el de la entrada; si la versiÃ³n de la galerÃ­a difiere de la instalada, ofrece **actualizar**.

## Seguridad

- **Sandbox**: los gadgets solo acceden al exterior mediante `host.call`; no tienen archivos, red ni procesos propios.
- **LÃ­mites**: combustible por llamada (200 M) y memoria mÃ¡xima (64 MiB); UI limitada a 1 MiB.
- **Permisos**: se declaran en el manifiesto y el anfitriÃ³n muestra autor y permisos para confirmar antes de instalar. Un mÃ©todo sin permiso declarado devuelve error.
- **ValidaciÃ³n**: el manifiesto se valida (id restringido, permisos conocidos, lÃ­mites de intervalo y ancho) antes de usar el paquete.
- **Descargas**: solo `https://`, con verificaciÃ³n de SHA-256 e id frente al Ã­ndice.
- Instala Ãºnicamente gadgets de fuentes en las que confÃ­es.

## Limitaciones conocidas

- **Win+D** oculta los gadgets en modo escritorio (sin Â«Siempre encimaÂ»).
- Logitech: solo ve dispositivos visibles para **G HUB**, no para Logi Options+.
- La API websocket de G HUB no estÃ¡ documentada y puede cambiar sin aviso.
- Los gadgets aÃºn no admiten interacciÃ³n con clics (clic derecho abre el menÃº y arrastrar mueve la ventana).

## Licencia

MIT.

---

## English summary

**DeskGadgets** is a lightweight, open-source desktop-gadgets project for Windows 10/11. The host is a native Rust app that renders with Direct2D; gadgets are sandboxed WebAssembly plugins: a single `.wasm` file with a JSON manifest in a custom section named `gadget`. Bundled gadgets: Clock, System (CPU/RAM/disks/network/uptime) and Logitech (battery and status through G HUB, which must be installed).

- **Build**: `rustup target add wasm32-unknown-unknown`, then `./build.ps1`. Output goes to `dist/`.
- **Use**: tray icon (left click toggles gadgets, right click opens the menu); right-click a gadget for "Siempre encima" (always on top vs. desktop mode) and "Mostrar en" (monitor); drag to move. Config lives in `%APPDATA%\DeskGadgets\config.json`.
- **Write a gadget**: export `update()` and import `host.call`, `host.take`, `host.ui`; return a JSON UI tree (`col`, `row`, `text`, `icon`, `bar`, `ring`, `spark`, `divider`). In Rust, use `gadget_sdk::gadget!`; build with `--target wasm32-unknown-unknown --release` (crate type `cdylib`). Capabilities: `time.now`, `system.stats` (permission `system`), `logitech.get` (permission `logitech`), `log`.
- **Gallery**: attach the `.wasm` to a GitHub release and add `{id, name, version, author, url, sha256}` to `registry/index.json`.
- **Security**: Wasm sandbox, 200M fuel per update, 64 MiB memory cap, install-time permission prompt, HTTPS-only downloads with SHA-256 check.
- **Known limitations**: Win+D hides gadgets in desktop mode; only devices visible to G HUB (not Logi Options+); the G HUB websocket API is undocumented and may change; gadgets have no click interaction yet.
- **License**: MIT.
