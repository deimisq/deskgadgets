# Guía de uso

[← Volver al README](../README.md)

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

### Centro de gadgets

Ventana de gestión de la propia aplicación. Se cierra con **Esc** o con la **X**; se arrastra desde cualquier zona que no sea clicable. Tiene tres pestañas:

- **Instalados**: una tarjeta por gadget con su nombre, versión, autor, descripción y los **permisos** que solicita. Cada tarjeta ofrece el interruptor de activar/desactivar, el interruptor **Siempre encima**, el interruptor **Bloqueado**, los botones de **monitor** (uno por pantalla, si hay más de una), **Restablecer** y el botón de **desinstalar** (papelera). Debajo aparecen las opciones propias del gadget; las que llevan un lápiz (textos, números y claves) se escriben en una ventana.
- **Galería**: arriba, la versión de DeskGadgets con **Buscar ahora** / **Instalar**; debajo, el índice en línea para **instalar** o **actualizar** gadgets con un clic (con la confirmación de permisos habitual).
- **Ajustes**: sección *Actualizaciones* (versión, **Buscar ahora** / **Instalar**, búsqueda automática), sección *Colocación* (**Bloquear todos los gadgets**, **Acoplar automáticamente**, **Espaciado**, **Organizar**) y sección *General*: **Iniciar con Windows**, **Ocultar gadgets** (también con **Ctrl+Alt+G**), **Ocultar durante juegos y pantalla completa**, **Instalar desde archivo**, **Crea tu propio gadget** (abre la [guía](crear-gadgets.md)), **Abrir carpeta de gadgets**, **Actualizar ahora**, enlace a **GitHub** y **Salir**.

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
| `config.json` | `registry_url`, `lock_all`, `snap`, `gap`, `auto_update`, `hide_fullscreen`, y por gadget: `enabled`, `topmost`, `monitor`, `x`, `y`, `locked`, `width`, `height`, `settings` (valores de las opciones del gadget; las claves, cifradas para tu usuario de Windows) |
| `data\<id>.json` | Datos que cada gadget guarda con `storage.set` (se borran al desinstalarlo) |
| `updates\` | Instalador descargado de la última versión (se borra al arrancar) |
| `log.txt` | Registro del anfitrión (errores de dibujo), útil al desarrollar |

Para usar tu propia galería, cambia `registry_url` en `config.json`. El valor por defecto es `https://raw.githubusercontent.com/deimisq/deskgadgets/main/registry/index.json`.

## Limitaciones conocidas

- **Win+D** oculta los gadgets en modo escritorio (sin «Siempre encima»).
- Logitech: solo ve dispositivos visibles para **G HUB**, no para Logi Options+.
- La API websocket de G HUB no está documentada y puede cambiar sin aviso.
