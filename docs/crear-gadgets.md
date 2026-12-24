# Crear y publicar gadgets

[← Volver al README](../README.md)

**Contenido:** [Ejemplo](#ejemplo-mínimo-en-rust) · [ABI](#referencia-de-la-abi) · [Manifiesto](#manifiesto) · [Métodos](#métodos-del-anfitrión-hostcall) · [Permisos](#permisos) · [Nodos de UI](#nodos-de-ui) · [Publicar](#publicar-en-la-galería) · [Seguridad](#seguridad)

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

La macro `gadget!` incrusta el manifiesto en la sección personalizada `gadget` del Wasm y exporta `update`. El SDK ofrece `host::call`, `host::log`, `host::action` (último clic), `host::settings` (valores de las opciones), `host::load` / `host::save` (datos guardados), `host::http_get` (internet), `encode` (valores para una URL) y los constructores `ui::{col, row, text, styled, icon, bar, ring, spark, divider, button, link, with, level_color}`. Los nodos son JSON plano: también puedes escribirlos a mano.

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
| `settings` | lista | `[]` | Opciones que el usuario cambia en el Centro de gadgets (*Instalados*), hasta 16. Cada una: `key`, `label`, `type` y `default`. Ver [tipos de opción](#tipos-de-opción). Desde la app 0.7. |
| `min_app` | texto | `""` | Opcional. Versión mínima de DeskGadgets que necesita, p. ej. `"0.10.0"`; con una app más vieja la galería pide actualizarla antes y la instalación se rechaza. `build.ps1` la calcula para la galería a partir de los permisos y las opciones. Desde la app 0.10.1. |

Ejemplo de `settings`:

```json
"settings": [
  {"key": "hora", "label": "Formato de hora", "type": "choice", "options": ["Del sistema", "24 horas"], "default": "Del sistema"},
  {"key": "crono", "label": "Mostrar el cronómetro", "type": "bool", "default": true}
]
```

#### Tipos de opción

| `type` | Control | Valor que recibe el gadget |
|--------|---------|----------------------------|
| `bool` | Interruptor | `true` / `false` |
| `choice` | Botones, uno por cada texto de `options` (de 1 a 8) | El texto elegido |
| `text` | Una línea de texto, hasta 500 caracteres (app 0.12+) | Texto, `""` si está vacío |
| `number` | Un número, entre `min` y `max` si los indicas (app 0.12+) | Número |
| `secret` | Contraseña o clave de API: no se ve en pantalla y se guarda cifrada para el usuario de Windows (app 0.12+) | El texto en claro, `""` si está vacía |

```json
"settings": [
  {"key": "ciudad", "label": "Ciudad", "type": "text", "default": "Madrid"},
  {"key": "minutos", "label": "Minutos", "type": "number", "min": 1, "max": 60, "default": 25},
  {"key": "clave", "label": "Clave de API", "type": "secret"}
]
```

No pongas una clave en `default` ni en el código: cualquiera puede leerla dentro del `.wasm`.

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
 "gpu":{"name":"NVIDIA GeForce RTX 3060","load":34.0,"vram_used":4294967296,"vram_total":12884901888},
 "battery":{"percent":80,"charging":false,"plugged":false,"seconds_left":12000}}
```

`cpu` en 0–100; memoria y discos en bytes (solo discos fijos); `net_down`/`net_up` en bytes por segundo (solo adaptadores físicos); la primera muestra de red/CPU/GPU puede dar 0. `gpu` es la tarjeta con más memoria dedicada: `load` en 0–100 (como el Administrador de tareas: el tipo de motor más ocupado), VRAM dedicada en bytes; `null` si no hay GPU física (desde la v0.5.0; antes no existe). `battery` es la batería del propio equipo (portátil o SAI): `percent` en 0–100, `seconds_left` es `null` si Windows no lo sabe; `null` si no tiene batería (desde la v0.11.0; antes no existe).

**`logitech.get`** (permiso `logitech`). Argumento `{"path": "/..."}` (debe empezar por `/`, menos de 200 caracteres). Hace un GET de solo lectura al agente local de G HUB y devuelve su `payload`; `null` si la ruta no existe para ese dispositivo; `{"error":"G HUB no disponible"}` si no se puede conectar. Rutas usadas por el gadget incluido: `/devices/list` y `/battery/<id>/state`.

**`media.get`** (permiso `media`, desde la app 0.8). La sesión multimedia actual de Windows (la del panel de volumen), o `null` si no hay ninguna:

```json
{"title":"Canción","artist":"Artista","album":"Álbum","app":"Spotify","playing":true,
 "position":83.4,"duration":215.0,"can_toggle":true,"can_next":true,"can_prev":true}
```

`position` y `duration` en segundos (0 si la app no los informa); la posición se extrapola mientras suena.

**`media.control`** (permiso `media`). Argumento `{"cmd": "toggle" | "next" | "prev"}`; devuelve `{"ok": true|false}`.

**`notify.show`** (permiso `notify`, desde la app 0.10). Argumento `{"title": "...", "text": "..."}`: muestra una notificación de Windows con el nombre del gadget al pie. Como máximo una cada 30 s por gadget; si no se muestra devuelve `{"error": ...}`, si no `{"ok": true}`. En Rust: `host::notify(title, text)`.

**`http.get`** (permiso `http:<sitio>`, desde la app 0.12). Lee una dirección `https://` de un sitio declarado en `permissions`. Argumentos: `url`, `headers` (opcional, objeto con textos) y `max_age_s` (opcional, cuánto se reutiliza la respuesta: 600 por defecto, de 30 a 86 400).

No espera a la red: devuelve lo que haya en ese momento, y cuando llega una respuesta la app llama a `update` otra vez. Por eso se llama en **cada** `update` con los mismos argumentos:

| Resultado | Significado |
|-----------|-------------|
| `{"pending": true}` | Aún no hay respuesta |
| `{"status": 200, "json": ..., "age_s": 12}` | Respuesta y su antigüedad en segundos; `body` (texto) en vez de `json` si no es JSON |
| `{"error": "...", "status": 404}` | Falló; `status` solo si el servidor contestó. Se reintenta pasado un minuto |

Si ya hubo una respuesta buena y la siguiente falla, se sigue devolviendo la buena: mira `age_s` para avisar de que es antigua.

```rust
// permissions: ["http:api.ejemplo.com"]
let clave = host::settings()["clave"].as_str().unwrap_or("").to_string();
let r = host::call("http.get", &json!({
    "url": format!("https://api.ejemplo.com/v1/datos?q={}", encode("São Paulo")),
    "headers": {"Authorization": format!("Bearer {clave}")}, "max_age_s": 900 }));
// sin cabeceras: host::http_get(url, 900)
```

Límites: el sitio debe coincidir exactamente (`api.ejemplo.com` no incluye `ejemplo.com`), sin comodines, puertos, direcciones IP ni nombres de la red local; las redirecciones no se siguen; 1 MB por respuesta; 4 peticiones a la vez y 30 por minuto. No envía cookies.

**`log`** (sin permiso). Acepta un texto; actualmente el anfitrión lo descarta.

Métodos propios de cada gadget (sin permiso, desde la app 0.7; las versiones anteriores devuelven `{"error": ...}`, así que usa valores por defecto):

- **`ui.action`**: el siguiente clic pendiente sobre un nodo del gadget con `action` (su texto), o `null`. Tras un clic la app llama a `update` enseguida; lee los clics en un bucle hasta `null`.
- **`settings.get`**: objeto con el valor de cada opción de `settings` (`key` → valor). Un valor guardado inválido se sustituye por el `default`. Tras cambiar una opción, la app llama a `update` enseguida.
- **`storage.get`** / **`storage.set`** (`{"value": ...}`): un valor JSON del gadget que se conserva entre reinicios, hasta 64 KB.

### Permisos

| Permiso | Se muestra al instalar | Habilita |
|---------|------------------------|----------|
| `system` | Leer uso de CPU, GPU, memoria, discos, red y batería | `system.stats` |
| `logitech` | Leer tus dispositivos Logitech desde G HUB | `logitech.get` |
| `notify` | Mostrarte notificaciones de Windows | `notify.show` |
| `media` | Ver lo que se reproduce (música y vídeo) y pausarlo o cambiar de pista | `media.get`, `media.control` |

| `http:<sitio>` | Conectarse a `<sitio>` | `http.get` a ese sitio; uno por cada sitio, p. ej. `"http:api.open-meteo.com"` |
| `link` | Abrir páginas web en tu navegador cuando haces clic | Nodos con `"action": "open:https://..."` |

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

Con el permiso `link` (app 0.12+), un nodo con `"action": "open:https://..."` abre esa página en el navegador; en Rust, `ui::link(nodo, url)`. Solo ocurre con un clic del usuario, y el gadget no recibe ese clic.

Desde la app 0.12 los emojis de los nodos `text` se dibujan en color.

Colores: `fg`, `dim`, `faint`, `accent` (color de acento de Windows), `good`, `warn`, `bad`, `track`, o `#RRGGBB` / `#RRGGBBAA`.

### Ejemplo completo

[`gadgets/weather`](../gadgets/weather/src/lib.rs) (Clima) usa solo estas piezas: dos sitios declarados, opciones de texto y elección, y un enlace.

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

- **Sandbox**: los gadgets solo acceden al exterior mediante `host.call`; no tienen archivos ni procesos propios, y solo se conectan a los sitios que declaran.
- **Límites**: combustible por llamada (200 M) y memoria máxima (64 MiB); UI limitada a 1 MiB.
- **Permisos**: se declaran en el manifiesto y el anfitrión muestra autor y permisos para confirmar antes de instalar. Un método sin permiso declarado devuelve error. Cada sitio de internet es un permiso aparte y se muestra por su nombre.
- **Claves**: las opciones `secret` se guardan cifradas con la protección de datos de Windows (DPAPI). El gadget las recibe en claro y puede enviarlas a los sitios que declara.
- **Validación**: el manifiesto se valida (id restringido, permisos conocidos, límites de intervalo y ancho) antes de usar el paquete.
- **Descargas**: solo `https://`, con verificación de SHA-256 e id frente al índice.
- Instala únicamente gadgets de fuentes en las que confíes.
