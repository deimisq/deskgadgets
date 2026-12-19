# DeskGadgets

Gadgets de escritorio para Windows, ligeros y de código abierto. El anfitrión es una aplicación nativa en Rust que dibuja con Direct2D/DirectWrite sobre ventanas con transparencia por píxel. Los gadgets son plugins de **WebAssembly** aislados en un sandbox: un único archivo `.wasm` que se instala, se actualiza y se quita sin tocar el anfitrión.

Incluye cuatro gadgets de serie: **Reloj** (hora con segundero, fecha, semana actual, número de semana, cuánto queda del día y del año, y cronómetro; con opciones de formato y secciones), **Sistema** (CPU, GPU, RAM, discos, red, tiempo encendido), **Logitech** (batería y estado de tus dispositivos vía G HUB, con aviso de batería baja) y **Reproductor** (lo que suena en Spotify, el navegador u otra app, con anterior, pausa y siguiente).

## Características

- Anfitrión nativo y pequeño (Rust + Direct2D), sin navegador embebido ni runtime pesado.
- Gadgets en WebAssembly (intérprete `wasmi`) con límites de CPU y memoria.
- Interfaz declarativa: el gadget devuelve un árbol JSON y el anfitrión lo dibuja (columnas, filas, texto, iconos, barras, anillos, gráficas).
- Escribe gadgets en Rust (con el SDK incluido) o en cualquier lenguaje que compile a Wasm.
- Galería en línea con descarga solo por HTTPS y verificación SHA-256.
- Permisos declarados en el manifiesto y confirmados por el usuario al instalar.
- Soporte multimonitor, DPI por monitor, color de acento de Windows, posición recordada por gadget.
- Icono en la bandeja, inicio con Windows opcional, instancia única.
- «Centro de gadgets»: ventana de gestión propia (instalar, activar, colocar y desinstalar gadgets) dibujada con el mismo motor que los gadgets.
- Colocación fácil: acople automático con espaciado fijo, «Organizar gadgets», cambio de tamaño y bloqueo global o por gadget.
- No molesta al jugar: se ocultan los gadgets del monitor donde hay un juego o vídeo a pantalla completa, y **Ctrl+Alt+G** los oculta o muestra todos desde cualquier app.

## Instalar

Descarga **`DeskGadgets-Setup-<versión>.exe`** de la [última release](https://github.com/deimisq/deskgadgets/releases/latest) y ejecútalo. El instalador pregunta:

- **Instalar para mí solamente** (recomendado, sin permisos de administrador): se instala en `%LOCALAPPDATA%\Programs\DeskGadgets`.
- **Instalar para todos los usuarios** (pide permisos de administrador): se instala en `C:\Program Files\DeskGadgets`.

Crea el acceso en el menú Inicio, y opcionalmente en el escritorio y el inicio con Windows. Se desinstala desde *Configuración → Aplicaciones*. Si DeskGadgets está abierto, el instalador y el desinstalador lo cierran solos. Tu configuración y tus gadgets (`%APPDATA%\DeskGadgets`) se conservan al desinstalar.

`DeskGadgets.exe` también se publica suelto, por si prefieres usarlo sin instalar (sin instalar no hay notificaciones de Windows: Windows solo las muestra a apps con acceso en el menú Inicio).

### Actualizaciones

Desde la v0.6.0, DeskGadgets busca versiones nuevas en las releases de GitHub un minuto después de arrancar y luego cada 6 horas:

- **App**: descarga el instalador nuevo, comprueba su SHA-256 con el que publica GitHub y te avisa con una notificación de Windows. Al hacer clic (o con **Instalar** en *Ajustes* o en el menú de la bandeja) te pregunta, se cierra, se actualiza y se vuelve a abrir. En una instalación para todos los usuarios Windows pide permiso de administrador.
- **Gadgets**: si la galería tiene una versión más nueva de un gadget instalado, te avisa una vez; al hacer clic se abre la *Galería* para actualizarlo (con la confirmación de permisos habitual).

En *Ajustes → Actualizaciones* puedes buscar al momento o desactivar la búsqueda automática.

## Requisitos

- Windows 10 u 11.
- Para el gadget Logitech: Logitech G HUB instalado y en ejecución.
- Para compilar: Rust (rustup) y PowerShell. Para generar el instalador: [Inno Setup 6](https://jrsoftware.org/isinfo.php) (`winget install JRSoftware.InnoSetup`); sin él, `build.ps1` genera todo lo demás.

## Compilar

```powershell
rustup target add wasm32-unknown-unknown
./build.ps1
```

`build.ps1` compila los gadgets (`gadgets/*`) a Wasm, los incluye en el anfitrión (`host/bundled/`), compila el anfitrión y deja todo en `dist/`:

- `dist/DeskGadgets.exe`
- `dist/DeskGadgets-Setup-<versión>.exe` (instalador, desde `installer/DeskGadgets.iss`, si Inno Setup está instalado)
- `dist/<gadget>.wasm` (uno por gadget)
- `registry/index.json` actualizado (ver [Publicar](#publicar-en-la-galería))

Parámetro opcional: `./build.ps1 -Owner tu-usuario-github`.

## Uso

1. Abre DeskGadgets desde el menú Inicio (o ejecuta `DeskGadgets.exe`). En el primer arranque se instalan los gadgets incluidos y se abre automáticamente el **Centro de gadgets**.
2. Aparece un icono en la bandeja del sistema. **Clic izquierdo**: abre el Centro de gadgets (también con la entrada **Abrir DeskGadgets** del menú de la bandeja, que se abre con clic derecho).
3. Clic derecho sobre un gadget: menú del gadget. **Arrastra** desde cualquier punto del gadget para moverlo; la posición se guarda por monitor.

### Colocar, acoplar y redimensionar

- **Acople automático**: al arrastrar un gadget, se pega a los demás con el espaciado elegido y se alinea con sus bordes; también guarda esa distancia con los bordes de la pantalla. Mantén **Alt** para moverlo libremente. Se puede desactivar en *Ajustes*.
- **Espaciado**: 8, 12, 16 o 24 px (por defecto 12), en *Ajustes*.
- **Organizar gadgets**: pone los gadgets sin bloquear en columna en la esquina superior derecha de su monitor; la columna se mantiene ordenada aunque un gadget cambie de alto.
- **Cambiar el tamaño**: arrastra el borde izquierdo, derecho o inferior. El borde también se acopla al de los otros gadgets, así es fácil dejarlos del mismo ancho. El contenido no se escala: el gadget gana espacio.
- **Bloquear**: todos a la vez (*Ajustes* o menú de la bandeja) o cada uno (*Instalados* o su menú). Un gadget bloqueado no se mueve ni cambia de tamaño; el clic derecho sigue funcionando.
- **Restablecer posición y tamaño**: en el menú del gadget o en *Instalados*.

El icono de la aplicación va incrustado en el `.exe` (`host/app.rc`, `host/assets/icon.ico`; se puede regenerar con `host/assets/gen_icon.py`).

### Centro de gadgets

Ventana de gestión de la propia aplicación. Se cierra con **Esc** o con la **X**; se arrastra desde cualquier zona que no sea clicable. Tiene tres pestañas:

- **Instalados**: una tarjeta por gadget con su nombre, versión, autor, descripción y los **permisos** que solicita. Cada tarjeta ofrece el interruptor de activar/desactivar, el interruptor **Siempre encima**, el interruptor **Bloqueado**, los botones de **monitor** (uno por pantalla, si hay más de una), **Restablecer** y el botón de **desinstalar** (papelera).
- **Galería**: arriba, la versión de DeskGadgets con **Buscar ahora** / **Instalar**; debajo, el índice en línea para **instalar** o **actualizar** gadgets con un clic (con la confirmación de permisos habitual).
- **Ajustes**: sección *Actualizaciones* (versión, **Buscar ahora** / **Instalar**, búsqueda automática), sección *Colocación* (**Bloquear todos los gadgets**, **Acoplar automáticamente**, **Espaciado**, **Organizar**) y sección *General*: **Iniciar con Windows**, **Ocultar gadgets** (también con **Ctrl+Alt+G**), **Ocultar durante juegos y pantalla completa**, **Instalar desde archivo**, **Abrir carpeta de gadgets**, **Actualizar ahora**, enlace a **GitHub** y **Salir**.

Menú de un gadget (clic derecho sobre él):

- **Siempre encima**: activado, el gadget queda sobre las demás ventanas. Desactivado (modo escritorio), queda al fondo, bajo todas las ventanas.
- **Bloquear posición y tamaño** y **Restablecer posición y tamaño**.
- **Mostrar en**: elige el monitor.
- **Quitar del escritorio**: lo desactiva (se puede reactivar desde el Centro de gadgets o *Gadgets*).

Menú de la bandeja:

- **Abrir DeskGadgets**: abre el Centro de gadgets (entrada predeterminada).
- **Gadgets**: activar/desactivar cada gadget instalado.
- **Bloquear todos los gadgets** y **Organizar gadgets**.
- **Galería en línea**: cargar el índice, instalar o actualizar.
- **Instalar desde archivo…**: instala un `.wasm` local.
- **Desinstalar**, **Abrir carpeta de gadgets**, **Actualizar ahora**, **Ocultar/Mostrar gadgets**, **Iniciar con Windows**, **Salir**.

Archivos de datos en `%APPDATA%\DeskGadgets\`:

| Ruta | Contenido |
|------|-----------|
| `gadgets\*.wasm` | Gadgets instalados (`<id>.wasm`) |
| `config.json` | `registry_url`, `lock_all`, `snap`, `gap`, `auto_update`, `hide_fullscreen`, y por gadget: `enabled`, `topmost`, `monitor`, `x`, `y`, `locked`, `width`, `height`, `settings` (valores de las opciones del gadget) |
| `data\<id>.json` | Datos que cada gadget guarda con `storage.set` (se borran al desinstalarlo) |
| `updates\` | Instalador descargado de la última versión (se borra al arrancar) |
| `log.txt` | Registro del anfitrión (errores de dibujo), útil al desarrollar |

Para usar tu propia galería, cambia `registry_url` en `config.json`. El valor por defecto apunta a `https://raw.githubusercontent.com/deimisq/deskgadgets/main/registry/index.json`; sustituye `OWNER` por el usuario/organización de tu repositorio (compilado en `host/src/main.rs`).

## Crear tu propio gadget

Un gadget es un módulo Wasm que exporta `update()`. El anfitrión lo llama cada `interval_ms`; el gadget pide datos al anfitrión y devuelve un árbol de UI en JSON.

### Ejemplo mínimo en Rust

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

Instálalo con **Instalar desde archivo…** o copiándolo a `%APPDATA%\DeskGadgets\gadgets\` (el id del manifiesto da el nombre del archivo al instalar desde el menú). Para que `build.ps1` lo incluya, colócalo en `gadgets/<nombre>/` como paquete `gadget-<nombre>`.

La macro `gadget!` incrusta el manifiesto en la sección personalizada `gadget` del Wasm y exporta `update`. El SDK ofrece `host::call`, `host::log`, `host::action` (último clic), `host::settings` (valores de las opciones), `host::load` / `host::save` (datos guardados) y los constructores `ui::{col, row, text, styled, icon, bar, ring, spark, divider, button, with, level_color}`. Los nodos son JSON plano: también puedes escribirlos a mano.

### Referencia de la ABI

Para implementar gadgets en otros lenguajes. El módulo debe **exportar** `memory` y `update`, e **importar** del módulo `host`:

| Import (`host`) | Firma Wasm | Descripción |
|-----------------|-----------|-------------|
| `call` | `(method_ptr, method_len, args_ptr, args_len) -> result_len` (i32) | Invoca una capacidad. `method` es texto UTF-8, `args` es JSON (si no es válido se toma como `null`). El resultado JSON queda pendiente; devuelve su longitud en bytes. |
| `take` | `(dst_ptr)` | Copia el resultado pendiente a `dst_ptr` y lo descarta. Reserva `result_len` bytes antes de llamar. |
| `ui` | `(ptr, len)` | Envía el árbol de UI (JSON UTF-8). Máximo 1 MiB; si excede, se ignora. |

| Export | Firma | Descripción |
|--------|-------|-------------|
| `update` | `() -> ()` | Se llama cada `interval_ms`; debe llamar a `host.ui` una vez. |
| `memory` | memoria | Necesaria para que el anfitrión lea y escriba. |

Flujo típico en `update`: `call` → reservar `result_len` bytes → `take` → analizar JSON → construir el árbol → `ui`.

Límites por instancia:

- **Combustible**: 200 000 000 unidades por llamada a `update` (corta bucles infinitos).
- **Memoria**: 64 MiB.
- Si `update` falla (trap, combustible agotado), el gadget se marca como roto, se muestra un error y no se vuelve a llamar hasta recargar. Si no se llama a `ui`, se muestra «El gadget no devolvió nada»; si el JSON es inválido, «UI inválida».

### Manifiesto

JSON en la sección personalizada `gadget` del archivo `.wasm`.

| Campo | Tipo | Por defecto | Descripción |
|-------|------|-------------|-------------|
| `id` | texto | (obligatorio) | 1–64 caracteres: `a-z`, `0-9`, `-`, `_`. Nombre de archivo al instalar. |
| `name` | texto | (obligatorio) | Nombre visible. |
| `version` | texto | (obligatorio) | Versión (se compara con la galería). |
| `author` | texto | `""` | Autor. |
| `description` | texto | `""` | Se muestra al instalar. |
| `interval_ms` | entero | `2000` | Periodo de `update`; se limita a 250–3 600 000. |
| `width` | número | `280` | Ancho en DIPs; se limita a 120–640. |
| `permissions` | lista | `[]` | Permisos solicitados; uno desconocido invalida el paquete. |
| `icon` | texto | `""` | Opcional. Glifo de Segoe Fluent Icons (p. ej. `"\uE772"`) que se muestra en el Centro de gadgets y en la galería. |
| `settings` | lista | `[]` | Opciones que el usuario cambia en el Centro de gadgets (*Instalados*), hasta 16. Cada una: `key`, `label`, `type` (`"bool"`, un interruptor, o `"choice"`, con `options`: de 1 a 8 textos) y `default`. Desde la app 0.7. |
| `min_app` | texto | `""` | Opcional. Versión mínima de DeskGadgets que necesita, p. ej. `"0.10.0"`; con una app más vieja la galería pide actualizarla antes y la instalación se rechaza. `build.ps1` la calcula para la galería a partir de los permisos y las opciones. Desde la app 0.10.1. |

Ejemplo de `settings`:

```json
"settings": [
  {"key": "hora", "label": "Formato de hora", "type": "choice", "options": ["Del sistema", "24 horas"], "default": "Del sistema"},
  {"key": "crono", "label": "Mostrar el cronómetro", "type": "bool", "default": true}
]
```

### Métodos del anfitrión (`host.call`)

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
 "net_down":10240.0,"net_up":2048.0,"uptime_s":90061,
 "gpu":{"name":"NVIDIA GeForce RTX 3060","load":34.0,"vram_used":4294967296,"vram_total":12884901888}}
```

`cpu` en 0–100; memoria y discos en bytes (solo discos fijos); `net_down`/`net_up` en bytes por segundo (solo adaptadores físicos); la primera muestra de red/CPU/GPU puede dar 0. `gpu` es la tarjeta con más memoria dedicada: `load` en 0–100 (como el Administrador de tareas: el tipo de motor más ocupado), VRAM dedicada en bytes; `null` si no hay GPU física (desde la v0.5.0; antes no existe).

**`logitech.get`** (permiso `logitech`). Argumento `{"path": "/..."}` (debe empezar por `/`, menos de 200 caracteres). Hace un GET de solo lectura al agente local de G HUB y devuelve su `payload`; `null` si la ruta no existe para ese dispositivo; `{"error":"G HUB no disponible"}` si no se puede conectar. Rutas usadas por el gadget incluido: `/devices/list` y `/battery/<id>/state`.

**`media.get`** (permiso `media`, desde la app 0.8). La sesión multimedia actual de Windows (la del panel de volumen), o `null` si no hay ninguna:

```json
{"title":"Canción","artist":"Artista","album":"Álbum","app":"Spotify","playing":true,
 "position":83.4,"duration":215.0,"can_toggle":true,"can_next":true,"can_prev":true}
```

`position` y `duration` en segundos (0 si la app no los informa); la posición se extrapola mientras suena.

**`media.control`** (permiso `media`). Argumento `{"cmd": "toggle" | "next" | "prev"}`; devuelve `{"ok": true|false}`.

**`notify.show`** (permiso `notify`, desde la app 0.10). Argumento `{"title": "...", "text": "..."}`: muestra una notificación de Windows con el nombre del gadget al pie. Como máximo una cada 30 s por gadget; si no se muestra devuelve `{"error": ...}`, si no `{"ok": true}`. En Rust: `host::notify(title, text)`.

**`log`** (sin permiso). Acepta un texto; actualmente el anfitrión lo descarta.

Métodos propios de cada gadget (sin permiso, desde la app 0.7; las versiones anteriores devuelven `{"error": ...}`, así que usa valores por defecto):

- **`ui.action`**: el siguiente clic pendiente sobre un nodo del gadget con `action` (su texto), o `null`. Tras un clic la app llama a `update` enseguida; lee los clics en un bucle hasta `null`.
- **`settings.get`**: objeto con el valor de cada opción de `settings` (`key` → valor). Un valor guardado inválido se sustituye por el `default`. Tras cambiar una opción, la app llama a `update` enseguida.
- **`storage.get`** / **`storage.set`** (`{"value": ...}`): un valor JSON del gadget que se conserva entre reinicios, hasta 64 KB.

### Permisos

| Permiso | Se muestra al instalar | Habilita |
|---------|------------------------|----------|
| `system` | Leer uso de CPU, GPU, memoria, discos y red | `system.stats` |
| `logitech` | Leer tus dispositivos Logitech desde G HUB | `logitech.get` |
| `notify` | Mostrarte notificaciones de Windows | `notify.show` |
| `media` | Ver lo que se reproduce (música y vídeo) y pausarlo o cambiar de pista | `media.get`, `media.control` |

`time.*` y `log` no requieren permiso. Llamar a un método sin su permiso devuelve un error.

### Nodos de UI

Todo nodo es un objeto con `"t"` (tipo). El gadget se dibuja con 16 de margen interior. El nodo raíz suele ser `col`.

| Tipo | Propiedades | Notas |
|------|-------------|-------|
| `col` | `children`, `gap` (6) | Apila en vertical. `margin_top` de un hijo añade espacio previo. |
| `row` | `children`, `gap` (8) | Horizontal, centrado vertical. Los hijos con `flex` reparten el espacio libre; `bar`, `spark` y `col` tienen `flex` 1 por defecto. |
| `text` | `v`, `size` (13), `weight` (400; 100–900), `color` (`fg`), `align` (`left`/`center`/`right`), `wrap` (false) | Sin `wrap`, el texto largo se recorta con «…». |
| `icon` | igual que `text`, `size` 16 | Glifo de Segoe Fluent Icons (o Segoe MDL2 Assets), p. ej. `""`. Con `w` fijo se centra. |
| `bar` | `v` (0–1), `h` (6), `color` (`accent`) | Barra de progreso. |
| `ring` | `v` (0–1), `size` (56), `color` (`accent`), `label`, `sub`, `label_color` (`fg`) | Anillo con texto central y texto secundario. |
| `spark` | `values` (lista de 0–1, más antiguo primero), `h` (32), `color` (`accent`) | Gráfica de línea con relleno; necesita 2 valores o más. |
| `divider` | — | Línea fina de 1 px. |
| `box` | `children`, `gap` (8), `pad` (14) | Tarjeta con relleno `pad` que apila sus hijos en vertical. |
| `scroll` | `h` (400), `child` | Área con desplazamiento vertical de altura máxima `h` que contiene un único nodo `child`. |
| `button` | `label`, `icon`, `style` (`ghost`), `selected`, `stretch`, `w` | `style`: `primary`, `ghost`, `danger`, `tab` o `disabled`. `stretch` ocupa todo el ancho disponible; `w` fija el ancho. |
| `toggle` | `v` (false) | Interruptor activado/desactivado (40×22). |

Propiedades comunes: `w` (ancho fijo), `flex` (peso dentro de `row`), `margin_top` (dentro de `col`), `action` (texto que hace clicable cualquier nodo).

Desde la app 0.7, los nodos con `action` de un gadget son clicables (cursor de mano y resaltado); el resto del gadget sigue sirviendo para arrastrarlo. El gadget recibe cada clic con `ui.action` (`host::action()` en el SDK); `ui::button(icono, texto, acción)` crea un botón.

Colores: `fg`, `dim`, `faint`, `accent` (color de acento de Windows), `good`, `warn`, `bad`, `track`, o `#RRGGBB` / `#RRGGBBAA`.

## Publicar en la galería

Los gadgets se publican desde el propio repositorio, sin sacar una versión de la app:

1. Sube la `version` del manifiesto del gadget y compila (`./build.ps1 -Owner tu-usuario`). El script guarda el paquete como `registry/gadgets/<id>-<version>.wasm` y regenera `registry/index.json`. Nunca sobrescribe un archivo ya publicado: si cambiaste el código sin subir la versión, te avisa.
2. Haz commit y push de `registry/`. La app verá la versión nueva en la Galería en unos minutos (GitHub guarda en caché el índice hasta 5 minutos).

`registry/index.json` es una lista de entradas:

```json
[
  {
    "id": "hola",
    "name": "Hola",
    "version": "0.1.0",
    "author": "yo",
    "description": "Hora actual",
    "icon": "\uE823",
    "url": "https://raw.githubusercontent.com/tu-usuario/deskgadgets/main/registry/gadgets/hola-0.1.0.wasm",
    "sha256": "<hash SHA-256 del .wasm en minúsculas>"
  }
]
```

Los campos `description` e `icon` son opcionales: se muestran en la pestaña Galería del Centro de gadgets (`icon` es un glifo de Segoe Fluent Icons).

El hash es el de `Get-FileHash registry/gadgets/hola-0.1.0.wasm -Algorithm SHA256`, en minúsculas. El anfitrión comprueba que el hash coincide y que el `id` del paquete es el de la entrada; si la versión de la galería difiere de la instalada, ofrece **actualizar**.

## Seguridad

- **Sandbox**: los gadgets solo acceden al exterior mediante `host.call`; no tienen archivos, red ni procesos propios.
- **Límites**: combustible por llamada (200 M) y memoria máxima (64 MiB); UI limitada a 1 MiB.
- **Permisos**: se declaran en el manifiesto y el anfitrión muestra autor y permisos para confirmar antes de instalar. Un método sin permiso declarado devuelve error.
- **Validación**: el manifiesto se valida (id restringido, permisos conocidos, límites de intervalo y ancho) antes de usar el paquete.
- **Descargas**: solo `https://`, con verificación de SHA-256 e id frente al índice.
- Instala únicamente gadgets de fuentes en las que confíes.

## Limitaciones conocidas

- **Win+D** oculta los gadgets en modo escritorio (sin «Siempre encima»).
- Logitech: solo ve dispositivos visibles para **G HUB**, no para Logi Options+.
- La API websocket de G HUB no está documentada y puede cambiar sin aviso.

## Licencia

MIT.

---

## English summary

**DeskGadgets** is a lightweight, open-source desktop-gadgets project for Windows 10/11. The host is a native Rust app that renders with Direct2D; gadgets are sandboxed WebAssembly plugins: a single `.wasm` file with a JSON manifest in a custom section named `gadget`. Bundled gadgets: Clock, System (CPU/GPU/RAM/disks/network/uptime), Logitech (battery and status through G HUB, which must be installed, with a low-battery warning) and Media player (what any app reports to Windows, with previous / play-pause / next). Gadgets snap to each other at a fixed gap while dragging or resizing (hold Alt to move freely), can be auto-arranged in a column, resized, and locked globally or one by one. They hide on a monitor while a game or video is full screen there, and Ctrl+Alt+G hides or shows them all.

- **Updates**: from v0.6.0 the app checks GitHub releases every 6 h, downloads and SHA-256-verifies the new installer, and notifies (Windows toast); gadget updates in the gallery are notified too.
- **Install**: run `DeskGadgets-Setup-<version>.exe` from the latest release; it asks whether to install for the current user (`%LOCALAPPDATA%\Programs`, no admin) or for all users (`Program Files`, admin).
- **Build**: `rustup target add wasm32-unknown-unknown`, then `./build.ps1`. Output goes to `dist/` (the installer needs Inno Setup 6).
- **Use**: tray icon (left click opens the "Centro de gadgets" management window, also opened automatically on first run; right click opens the menu); right-click a gadget for "Siempre encima" (always on top vs. desktop mode) and "Mostrar en" (monitor); drag to move. Config lives in `%APPDATA%\DeskGadgets\config.json`.
- **Write a gadget**: export `update()` and import `host.call`, `host.take`, `host.ui`; return a JSON UI tree (`col`, `row`, `text`, `icon`, `bar`, `ring`, `spark`, `divider`, plus `box`, `scroll`, `button`, `toggle` and the generic `action` property; since app 0.7 a click on a gadget node with `action` reaches the gadget through `ui.action`). Since 0.7 a manifest may declare `settings` (bool or choice options shown in the gadget center, read with `settings.get`) and a gadget can keep one JSON value with `storage.get`/`storage.set`. In Rust, use `gadget_sdk::gadget!`; build with `--target wasm32-unknown-unknown --release` (crate type `cdylib`). Capabilities: `time.now`, `system.stats` (permission `system`), `logitech.get` (permission `logitech`), `media.get` / `media.control` (permission `media`, since 0.8), `notify.show` (permission `notify`, since 0.10: a Windows notification, at most one every 30 s), `log`.
- **Gallery**: bump the gadget's manifest version, run `build.ps1` (it stores `registry/gadgets/<id>-<version>.wasm`) and push `registry/`; no app release is needed. Entries are `{id, name, version, author, url, sha256}` (optional `description` and `icon`) in `registry/index.json`.
- **Security**: Wasm sandbox, 200M fuel per update, 64 MiB memory cap, install-time permission prompt, HTTPS-only downloads with SHA-256 check.
- **Known limitations**: Win+D hides gadgets in desktop mode; only devices visible to G HUB (not Logi Options+); the G HUB websocket API is undocumented and may change; gadgets have no click interaction yet (`action` is only handled in the Centro de gadgets).
- **License**: MIT.
