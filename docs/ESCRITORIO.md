# Escritorio de Shellite

Diseño, implementación inicial en Rust y plan de evolución a partir de la versión 0.2.3. El comportamiento del modo sin Explorer anterior se describe en [Modo shell](MODO-SHELL.md).

## Qué está implementado en esta rama

- **Ajuste opcional «Widgets en el escritorio»** (`general.desktop_widgets = false` por defecto en `config.toml`, activable en **Ajustes → General → Windows** o mediante `SHELLITE_NATIVE_DESKTOP=1`). Es completamente opcional y en desactivado no arranca ventanas ni hilos adicionales.
  - En modo sin Explorer (`--shell`) los widgets se acoplan a la lista de iconos. La lista de iconos es la de Shellite. La de Windows (`IShellView`) queda como último recurso.
  - **En modo compatible (junto a Explorer)**: abre una ventana compañera fijada al fondo (`HWND_BOTTOM`, sin inyección ni hooks en Explorer), recortada exactamente a los iconos de widgets y al panel abierto para que todos los clics sobre el escritorio e iconos de Explorer pasen intactos, evitando además las celdas ocupadas por los iconos de Explorer mediante consulta de solo lectura (`IShellWindows`).
- **Corrección de «Mostrar escritorio»**: tanto el botón de la barra como `Win+D` minimizan y restauran las ventanas abiertas directamente (`desktop::show_desktop` y `session::show_desktop_plan`) sin enviar el comando `407` a Explorer, evitando que Explorer suba el escritorio (`WorkerW`) por encima de la barra de navegación y de los widgets.
- **Instantánea de solo lectura de Explorer** (`shellite --desktop-snapshot` en `crates/platform/src/desk_icons.rs`), que copia las posiciones activas de Explorer en `desktop-explorer-v1.json` sin crear ningún shell nuevo ni tocar el registro. Se hace también al activar el inicio sin Explorer, como se explica en [Modo shell](MODO-SHELL.md#iconos-que-tenía-explorer).
- **Iconos profesionales de widgets en Rust** (`crates/platform/src/desk_widget_art.rs`): sobre azul de dos tonos para Correo, insignia circular oscura con Octocat para GitHub y hoja de calendario con anillas y rejilla mensual para Calendario. Se rasterizan una vez por `(tipo, tamaño)` con antialiasing en BGRA premultiplicado y caché acotada en `desk_widgets/paint.rs`. En modo demo los iconos del sistema se toman de los iconos grandes de Windows (`SHIL_JUMBO`). Sin grupos, sin tarjetas permanentes y sin modificar las islas flotantes de la barra.
- **Interacción y persistencia en memoria** (`crates/core/src/widgets.rs` y `crates/platform/src/desk_widgets/input.rs`): cuadrícula por monitor y DPI, evitación de celdas ocupadas por archivos, intercambio de posición al arrastrar widgets, cancelación con `Esc`, selección por clic, `Ctrl`, `Mayús` y rectángulo, doble clic sobre el fondo para ocultar/mostrar iconos, teclado (`Tab`, flechas, `Intro`, `Espacio`, `Supr`, `Esc`, `Menu`/`Mayús+F10`), contraste alto y cierre automático del panel al bloquear sesión (`WTS_SESSION_LOCK`). Al activarse la vista nativa, la persistencia pasa a ser por eventos al terminar cada arrastre. La vista de Windows se consulta solo después de un cambio, como se explica en [Reposo y consumo](#reposo-y-consumo).
- **Widgets de cuenta en modo lectura**:
  - **Correo** (Gmail y Outlook): lista de los últimos 4 mensajes en texto plano y vista de lectura.
  - **GitHub**: pestañas de repositorios recientes y revisiones solicitadas, detalle y botón **Abrir en GitHub** con URL reconstruida únicamente a partir de propietario, repositorio y número validados. Independiente del lector público de contribuciones de la barra (`crates/shell/src/jobs.rs`).
  - **Calendario** (Google Calendar y Microsoft Graph): próximas 4 citas no canceladas y vista de detalle.
  - **Separación de acciones**: **Quitar del escritorio** oculta el icono conservando la cuenta vinculada (reaparece bajo **Añadir widget**); **Desvincular cuenta** pide confirmación y borra el archivo cifrado local.
- **Conectores OAuth reales y almacén seguro de Windows** (`crates/platform/src/desk_account.rs` y `crates/core/src/widgets/feed.rs`): autorización oficial en el navegador (PKCE + `state` en `127.0.0.1` para Google y Microsoft; Device Flow para GitHub App), permisos estrictamente de solo lectura, cero contraseñas en Shellite, cifrado por usuario con DPAPI (`CryptProtectData` con `CRYPTPROTECT_UI_FORBIDDEN`) en `%LOCALAPPDATA%\Shellite\accounts\<id>.dpapi` y cancelación inmediata al cerrar el panel.

## Vista nativa de archivos

Con Shellite como escritorio, los iconos salen en su [lista nativa](../crates/platform/src/desk_icons/native.rs). La vista de Windows se usa solo si la nativa no se puede crear o no consigue cargar por primera vez. Con `SHELLITE_NATIVE_FILES=0` se pide la de Windows en el siguiente inicio. La opción es independiente de los widgets. En modo compatible, Explorer conserva sus iconos.

Shellite crea el control Win32 `SysListView32` y usa el espacio de nombres de Windows para obtener nombres, iconos y operaciones. Identifica los elementos por su ruta de análisis, incluso cuando dos etiquetas coinciden. Si falla la creación o la primera carga, solicita la vista de Windows. Si tampoco se puede abrir esa vista, conserva la lista nativa ya creada. F5 vuelve a localizar las carpetas, registra sus avisos de cambios y repite la consulta. Los errores posteriores de enumeración conservan la última lista disponible.

Un hilo espera avisos de las carpetas personal y pública y de los cambios de ruta en `User Shell Folders`. Si se sustituye una carpeta, vuelve a registrar los avisos en la nueva. Si falta, vigila la carpeta superior más cercana que admita avisos. Cuando Windows proporciona un identificador de archivo estable, los cambios en carpetas vecinas no recargan la lista. Si el proveedor no entrega avisos, F5 permite reintentar la carga.

Mientras se arrastra, `List::landing` calcula dónde quedará cada icono. Es la misma función que los coloca al soltar. `desk_landing` lo publica y `crates/shell/src/landing.rs` lo dibuja en cristal, o rodea la carpeta o la papelera que lo recibe. No hay marca cuando el sitio no se conoce: copias con `Ctrl`, accesos directos, nombres que ya existen y botón derecho desde otra ventana. Con widgets activos, la marca y el sitio final también coinciden, para los iconos propios y para los archivos de fuera. Junto a los iconos propios, una etiqueta de cristal dice si se copia, se mueve o se crea un acceso directo. El sitio prometido a un archivo de fuera se olvida si su copia falla, se cancela o no trae nada en un minuto. Lo arrastrado son ventanas pequeñas que se dibujan una vez (`desk_ghost.rs`). Un hilo las mueve una vez por imagen de la pantalla, sin repintar el escritorio, y solo existe durante el arrastre. Con más de 12 iconos se muestra un montón con el número. Nada de esto se aplica a la vista de Windows.

Al ocultar los iconos se suspenden las consultas. Las actualizaciones esperan a que termine el arrastre o la edición del nombre. El escritorio no tiene temporizadores periódicos en ninguna de las dos vistas.

Al mover iconos se conserva la última distribución por configuración de pantallas. Los archivos de una carpeta que en ese momento no está disponible mantienen la posición guardada. El hilo guarda los cambios en `desktop.json`. También se puede recuperar una instantánea existente de `desktop-explorer-v1.json`. Si una posición cae entre monitores o en la barra de tareas, Shellite la ajusta al área de trabajo más cercana.

Ctrl+Mayús+N crea una carpeta en el escritorio personal. Si ya existe un archivo o carpeta con el mismo nombre, se añade un número. Si la lista conserva el foco, se puede escribir el nombre directamente y confirmarlo con Intro. Esc conserva la carpeta con su nombre inicial.

Ctrl+V y la opción de pegar del menú contextual admiten archivos copiados o cortados. Un hilo resuelve los conflictos de nombres y ejecuta la operación. La vista admite un pegado a la vez. Tras un corte solo solicita vaciar el portapapeles si los originales ya no están en su ubicación y el contenido del portapapeles no ha cambiado.

Ctrl+Z y Ctrl+Y, o Deshacer y Rehacer del menú, cubren mover, copiar, pegar, soltar, crear una carpeta o un archivo, renombrar y enviar a la papelera. Se recuerdan las últimas 32 acciones hasta cerrar Shellite. Deshacer nunca sobrescribe: si el nombre está ocupado, lo dice y pasa ese resto al final, para otro intento. Así no tapa los pasos anteriores. Un arrastre que hace Windows y se cancela no cuenta como paso. Si Windows copia en segundo plano y no ha terminado, Ctrl+Z lo dice y no deshace nada. Cuando nada ha cambiado durante dos segundos, otro Ctrl+Z lo da por cancelado. Si no ha llegado nada, ese Ctrl+Z solo lo dice y el siguiente pasa a la acción anterior. Mientras algo siga abierto para escribirse, sigue en camino. Si el origen ya no está, ese segundo Ctrl+Z deshace lo que llegó, salvo que no se pueda saber si es la copia. Entonces lo dice y la deja donde está. Un archivo se reconoce por el tamaño y la fecha del origen, y una carpeta por su identificador. Límite conocido: una carpeta ajena con ese nombre que ya estuviera al mirar por primera vez, con el origen aún presente, se toma por la copia. Lo que se creó o copió va a la papelera, no se borra. Tras sobrescribir un archivo o crear un acceso directo se olvida el historial, porque deshacer aplicaría una acción anterior a esa.

Las miniaturas se crean en el hilo de archivos después de mostrar los iconos, en turnos de 400 ms. Solo se piden para los tipos que tienen un generador registrado. De un archivo que solo está en la nube se usa la miniatura ya guardada y nunca se descarga. Si alguien escribe en un archivo con miniatura, se renueva como mucho cada dos segundos. Se respetan la opción de Windows «Mostrar siempre iconos» y su directiva.

### Comparación con la vista de Windows

| Función | Vista de Windows | Vista nativa | Comprobado en escritorio privado | Falta |
| --- | --- | --- | --- | --- |
| Mover con el teclado | No lo ofrece | Alt+flechas mueve la selección una celda e intercambia el sitio con el icono que lo ocupe | Sí, también entre dos áreas | Que Narrador lo cuente |
| Alinear a la cuadrícula | Sí | Sí, activado de forma predeterminada. Las posiciones guardadas no se tocan hasta mover el icono | Sí | Nada conocido |
| Organización automática | Sí | Sí. Cierra huecos y permite soltar un icono entre otros dos | Sí | Nada conocido |
| Ordenar | Nombre, tamaño, tipo y fecha | Lo mismo. Repetir invierte el orden | Sí | Nada conocido |
| Tamaño | Tres tamaños y Ctrl+rueda | Lo mismo | Sí | Nada conocido |
| Miniaturas | Sí | Sí, sin descargar archivos de la nube | Imágenes en tres tamaños, cambio de contenido y archivo dañado | Vídeos y carpetas de OneDrive reales |
| Deshacer y rehacer | Sí | Sí, también con Ctrl+Z y Ctrl+Y | Mover, renombrar y nombre ocupado. Papelera real con un archivo temporal | Las teclas con entrada real |
| Información al pasar el ratón | Tipo, tamaño y fecha | Sí, y el nombre si está cortado. La papelera y Este equipo solo muestran el nombre. El hilo de archivos lee los datos cuando el ratón se detiene, sin abrir el archivo | Con el control de Windows 11 y un ratón simulado | Ratón real |
| Renombrar | F2 o segundo clic, con el nombre seleccionado sin la extensión | Lo mismo. El icono conserva el sitio, también si otro programa cambia el nombre | F2, Intro y Esc | Renombrar de verdad Este equipo y la papelera, que cambia el registro |
| Menú contextual | Completo | Las opciones de Windows y de otros programas más Ver, Ordenar por, Actualizar, Pegar, Deshacer y Rehacer | Estructura y órdenes propias | Nada conocido |
| Papelera | Completa | Supr, Mayús+Supr y soltar encima. El icono se actualiza al llenarse o vaciarse | Rechazo de un borrado permanente. Enviar y restaurar un archivo y una carpeta temporales | Vaciarla |
| Arrastrar y soltar | Completo | Mover, copiar y soltar sobre carpetas. Lo que llega de fuera queda donde se suelta. Se ve lo que se arrastra y dónde va a quedar | Sí, con dos procesos y OLE | Gestos reales y aplicaciones de terceros |
| Selección | Clic, Ctrl, Mayús, rectángulo y búsqueda al escribir | Las da el mismo control de Windows | Selección por código y conservación tras los cambios | Rectángulo y teclado con entrada real |
| Accesibilidad | Completa | Nombre, rectángulo y selección por UI Automation | Sí | Narrador |
| Varias pantallas | Shellite guarda una distribución por configuración | Lo mismo. Al faltar una pantalla no se amontonan y después vuelven | Con áreas simuladas | Pantallas físicas y rotación |
| Escala | La de la pantalla principal | Lo mismo, y cambia sin reiniciar | Al 100, 150 y 200 % simulados | Escalas mixtas reales |
| Señales sobre el icono | Flecha de acceso directo y estados de sincronización | Lo mismo. Lo cortado se atenúa hasta pegarlo o copiar otra cosa. Shellite escucha los avisos de la shell sobre el estado de sincronización | Flecha y atenuado, sin usar el portapapeles | Un cambio de estado real de OneDrive |

El tamaño, la cuadrícula y la organización automática se guardan en `desktop-view.json`. Cuando Windows no tiene una lista de iconos del tamaño exacto, el hilo de archivos pide cada icono y Shellite forma una lista propia. Con widgets en el escritorio, ellos deciden las posiciones y el menú solo añade Actualizar y Pegar.

**La vista nativa es la predeterminada desde la versión posterior a 0.3.9.** Falta comprobar en una sesión real lo que indica la última columna. `cargo run --locked -p smooth-platform --example measure_desktop -- 3 windows=<shellite.exe>,windows own=<shellite.exe>,own` compara el proceso completo con cada vista. Los resultados están en [Piezas de Windows](PIEZAS-DE-WINDOWS.md#medidas).

### Comprobación sin cambiar la sesión

`cargo test --locked -p smooth-platform arranging_on_private_desktop` ordena, mueve, renombra y cambia de tamaño y de pantalla archivos temporales en un escritorio oculto. El ejemplo `isolated` con `--native` abre Shellite completo con iconos grandes en un escritorio aparte y guarda una captura.


`cargo test --locked -p smooth-platform native_files_on_private_desktop` usa una carpeta temporal en un escritorio Win32 oculto. Comprueba la carga sin `IShellView`, la selección, el menú contextual, F2 y Esc durante una actualización, el movimiento de iconos, la reanudación, el cierre del hilo y la solicitud de recuperación ante una carpeta inexistente. También crea una carpeta cuando el nombre inicial ya está ocupado, la renombra con Intro y comprueba los bytes del archivo anterior.

La prueba entrega un objeto OLE en memoria para copiar y mover archivos sin leer ni escribir el portapapeles. También cancela y completa un arrastre sobre una carpeta mientras cambia la lista. Un cliente de UI Automation comprueba los nombres, los rectángulos y la selección de los elementos. Para dibujar las dos vistas con datos de prueba, define `SHELLITE_NATIVE_PREVIEW` con la ruta de un PNG. La variante clara se guarda junto a él con el sufijo `.light.png`.

La prueba alterna entre una y dos áreas de trabajo simuladas con distinta altura. También comprueba que una actualización pendiente respeta el último movimiento. Con una carpeta inicialmente inaccesible, verifica la recuperación mediante F5, la sustitución completa de la carpeta sin pulsar F5 de nuevo, los avisos de nuevos archivos y el cambio a una vista real de Windows que permite seleccionar archivos.

`cargo test --locked -p smooth-platform watch_recovers_a_missing_parent_and_ignores_siblings` recrea las carpetas una a una y cambia la ruta de prueba. Comprueba que se ignoran los cambios en la carpeta vecina y en la ruta anterior. La prueba usa directorios temporales y deja intacto el registro.

`cargo test --locked -p smooth-platform files_between_processes` ejecuta el origen y el destino del arrastre en dos procesos de prueba en un mismo escritorio oculto. Invoca el destino OLE directamente, sin mover el puntero. Verifica la cancelación, la copia al escritorio y el movimiento a una carpeta cuando el origen sustituye la vista previa por el archivo definitivo.

`cargo test --locked -p smooth-platform recycling_refuses_a_permanent_delete` comprueba que Shellite detiene el borrado si Windows retira la opción de reciclar. Solo simula el aviso previo y comprueba que el archivo temporal sigue intacto.

Quedan por validar el escritorio personal y público real, las carpetas redirigidas, los gestos de arrastre y comandos de aplicaciones de terceros, el portapapeles, el envío y la restauración en la papelera real, Narrador, varias pantallas físicas y el rendimiento.

## Probarlo sin reiniciar Shellite

Compila el perfil rápido (no toca la instalación ni la sesión activa):

```powershell
cargo build -p smooth-shell --profile fast
```

### Demo interactiva aislada (sin conexión y con datos ficticios)

```powershell
target\fast\shellite.exe --desktop-demo es
target\fast\shellite.exe --desktop-demo light es
```

Guarda su estado aparte en `desktop-demo-v1.json` (usa `SMOOTH_HOME` si quieres una carpeta temporal). Permite arrastrar iconos, seleccionar con `Ctrl` o rectángulo, hacer doble clic en el fondo para ocultar/mostrar, abrir Correo, GitHub (Repositorios/Revisiones) y Calendario, añadir widgets desde el menú contextual, quitar del escritorio y desvincular/re-vincular la cuenta de ejemplo sin red.

### Generar vistas nativas (PNG)

```powershell
target\fast\shellite.exe --desktop-demo render icons docs\images\desktop-icons.png es
target\fast\shellite.exe --desktop-demo render mail docs\images\desktop-mail-es.png es
target\fast\shellite.exe --desktop-demo render message docs\images\desktop-message.png es
target\fast\shellite.exe --desktop-demo render github docs\images\desktop-github-es.png light es
target\fast\shellite.exe --desktop-demo render reviews docs\images\desktop-reviews.png es
target\fast\shellite.exe --desktop-demo render calendar docs\images\desktop-calendar.png light es
target\fast\shellite.exe --desktop-demo render event docs\images\desktop-event.png light es
```

### Capturas nativas generadas con datos ficticios

| Vista | Captura |
| --- | --- |
| Iconos de escritorio y widgets (oscuro, 150 %) | [desktop-icons.png](images/desktop-icons.png) |
| Correo: lista y lectura | [desktop-mail-es.png](images/desktop-mail-es.png) · [desktop-message.png](images/desktop-message.png) |
| GitHub: repositorios (claro) y revisiones (oscuro) | [desktop-github-es.png](images/desktop-github-es.png) · [desktop-reviews.png](images/desktop-reviews.png) |
| Calendario: citas y detalle (claro) | [desktop-calendar.png](images/desktop-calendar.png) · [desktop-event.png](images/desktop-event.png) |

### Configuración OAuth para cuentas reales

La demo funciona completamente sin red ni credenciales. Para probar cuentas reales en un entorno con `SHELLITE_NATIVE_DESKTOP=1`, define antes las variables de entorno del proveedor correspondiente (no se incluye ningún identificador ni secreto en el repositorio):

| Servicio | Variables de entorno | Alcance solicitado (solo lectura) |
| --- | --- | --- |
| Gmail | `SHELLITE_GOOGLE_CLIENT_ID`, `SHELLITE_GOOGLE_CLIENT_SECRET` | `https://www.googleapis.com/auth/gmail.readonly` |
| Google Calendar | `SHELLITE_GOOGLE_CLIENT_ID`, `SHELLITE_GOOGLE_CLIENT_SECRET` | `https://www.googleapis.com/auth/calendar.events.readonly` |
| Outlook (Correo) | `SHELLITE_MICROSOFT_CLIENT_ID` | `offline_access https://graph.microsoft.com/Mail.Read` |
| Outlook Calendar | `SHELLITE_MICROSOFT_CLIENT_ID` | `offline_access https://graph.microsoft.com/Calendars.Read` |
| GitHub | `SHELLITE_GITHUB_CLIENT_ID` | Permisos de solo lectura de la GitHub App (Device Flow) |

Si faltan estas variables, el widget informa **Falta configurar el cliente OAuth** sin fallar ni bloquear el escritorio.

## Maqueta HTML de referencia

La maqueta inicial sigue disponible en [escritorio.html](escritorio.html) únicamente como referencia histórica de gestos; la implementación de Shellite es 100 % nativa en Rust/Win32 sin WebView ni frontend web.

1. Arrastra un icono por el escritorio. Una guía marca la celda de destino. Si está ocupada, los dos iconos intercambian su posición. Esc cancela el gesto.
2. Pulsa un icono y añade otros con Ctrl + clic, o dibuja un rectángulo desde una zona libre. Con el botón derecho sobre un icono puedes devolverlo a su sitio.
3. Haz doble clic en una zona libre para dejar solo el fondo y la barra. Repite el gesto para recuperar los iconos.
4. Abre el menú con el botón derecho sobre el fondo o con **Menú**. Prueba el amanecer, el tema claro y **Restablecer**.
5. Pulsa **Correo** para leer un mensaje de ejemplo o **GitHub** para consultar repositorios y revisiones. Esc o un clic fuera cierra el panel.
6. Elige **Widgets → Calendario → Usar cuenta de ejemplo**. Abre una cita. Prueba **Desvincular demo** y, por separado, **Quitar del escritorio** desde el menú del icono.

La barra es una reproducción estática con las diez islas de la vista de demostración de Shellite, generadas con `--render layers`. La composición real sigue la configuración del usuario. El doble clic sobre una aplicación simula la apertura. El HTML no abre programas, lee carpetas, modifica archivos ni cambia el inicio de sesión. El paisaje es un ejemplo. Al instalar, la propuesta es mantener el fondo que tenga cada usuario.

## Qué cambiaría al usarlo

Al entrar por primera vez, el usuario reconoce su escritorio. Conserva los accesos, las posiciones y el fondo siempre que se puedan importar. Los accesos permanecen sueltos sobre el fondo, sin grupos ni paneles. La columna de la izquierda es solo la distribución de ejemplo.

### Iconos de escritorio a color

Conservar la forma reconocible de cada objeto con proporciones ópticas consistentes, paleta contenida, formas precisas y volumen discreto, evitando estilos infantiles, saturación exagerada, brillos grandes o siluetas blancas de línea. El icono y su nombre descansan sobre el fondo, sin baldosa permanente. Para cada aplicación, respetar su identidad visual y reservar los glifos de línea para controles y menús.

El acento violeta indica selección. El foco de teclado debe seguir siendo distinguible. Las **islas flotantes de la barra permanecen intactas**, incluidos orden, apariencia, animaciones y acciones. Los nuevos accesos viven exclusivamente en el escritorio.

- Mostrar juntos los elementos del escritorio personal y público, las carpetas redirigidas y los elementos del sistema habilitados. Conservar su identidad y origen aunque dos tengan el mismo nombre visible. Respetar los archivos ocultos y evitar descargar contenido remoto para obtener miniaturas.
- Dibujar con la tipografía, el acento y los materiales de Shellite. Mantener el texto legible sobre fondos claros y oscuros. Mostrar etiquetas largas completas al enfocar. El resaltado al pasar el puntero sería breve y respetaría la reducción de movimiento, el alto contraste y el ajuste de animación de iconos.
- Admitir clic, Ctrl y Mayús, rectángulo de selección, flechas, Intro, F2, Supr, Esc y menú mediante teclado. Exponer nombre, foco, selección, posición y acciones a UI Automation. Probar con Narrador.
- Distinguir arrastrar a una celda, soltar sobre una carpeta y soltar en la papelera. Solo la primera operación cambia exclusivamente la posición. Conservar las confirmaciones, la cancelación, los errores de permisos y los menús de terceros. Actualizar el icono de la papelera cuando cambie su contenido.
- Abrir las carpetas en Shellite Files, los archivos con su aplicación y los accesos directos con su destino. Mantener una vía compatible para ubicaciones especiales.

### Widgets del tamaño de un icono

Un widget ocupa una celda normal. Se arrastra igual que cualquier acceso y, en reposo, solo se ve su icono y su nombre. Un clic o Intro abre la vista junto al icono. Al moverlo cerca de un borde, el panel cambia de lado sin tapar la barra. Se cierra con Esc, la cruz o pulsando fuera. En el escritorio real todos arrancan cerrados.

| Acceso | Vista breve | Siguiente acción |
| --- | --- | --- |
| Correo de Outlook o Gmail | Remitente, asunto y hora de los últimos 4 mensajes | Leer el mensaje en texto plano dentro del panel. |
| GitHub | Repositorios recientes y revisiones solicitadas | Leer detalle y abrir el repositorio o PR en GitHub. |
| Calendario de Outlook o Google | Próximas 4 citas, fecha y hora | Ver detalles y horario completo de la cita. |

El [lector de contribuciones](../crates/shell/src/jobs.rs) consulta actividad pública por nombre de usuario y permanece independiente del widget de repositorios.

**Vinculación y seguridad.** Desde el menú del escritorio, elegir **Añadir widget**, servicio y cuenta. Se abre la autorización oficial del proveedor en el navegador (OAuth) con permisos de solo lectura. No se recogen contraseñas dentro de Shellite. Los tokens se protegen con DPAPI de Windows (`accounts/<id>.dpapi`) y quedan excluidos de la configuración, capturas y registros. Varias cuentas del mismo servicio se distinguen por índice/alias. Quitar el icono solo retira el acceso del escritorio; desvincular borra las credenciales locales.

**Privacidad y consumo.** No se exponen asuntos, repositorios privados ni citas sobre el fondo. Al bloquear la sesión se cierran las vistas abiertas. Se carga al abrir, se actualiza a petición y se cancela el trabajo en curso al cerrar. Sin sondeo periódico por icono.

Como siguientes candidatos, OneDrive o Google Drive para archivos recientes y compartidos, y Microsoft To Do o Todoist para tareas de hoy.

## Mediciones en escritorio privado y limitaciones

### Medición en perfil `release` (escritorio Win32 privado)

Ejecutado con `cargo test --release -p smooth-platform desk_widgets::tests::private_desktop -- --ignored --nocapture` en la misma máquina (tres ventanas consecutivas de 3 s en reposo tras estabilizar, con archivo temporal intacto y verificación de teclado, bloqueo de sesión, intercambio de widgets, ocultación/recuperación y vuelta a la vista anterior):

| Estado en escritorio privado | CPU (ticks de 100 ns en 3 s) | Memoria privada (mediana) | Lecturas proceso (3 s) | Escrituras proceso (3 s) |
| --- | --- | --- | --- | --- |
| Solo vista de archivos (`IShellView`) | `0`, `0`, `0` (0,000 %) | 8 998 912 B (8,58 MiB) | `0`, `0`, `0` | `0`, `0`, `0` |
| Vista de archivos + 3 widgets de cuenta | `0`, `0`, `0` (0,000 %) | 13 266 944 B (12,65 MiB) | `0`, `0`, `0` | `0`, `0`, `0` |

- Coste incremental observado de los widgets en reposo: ~4,07 MiB privados estables, **0 ticks de CPU** y **0 operaciones de lectura/escritura del proceso**.
- Rasterizar una vez los tres iconos (`mail`, `github`, `calendar`) a 48 px en release cuesta ~1,16 ms en total; en reposo se reutilizan desde caché sin repintar por fotograma.
- La prueba verifica además que el archivo temporal (`untouched.txt`) permanece intacto tras ocultar/mostrar, arrastrar widgets, abrir/cerrar paneles y desmontar la capa de widgets.

### Qué queda pendiente de validar

- **Integración OAuth en vivo**: la construcción de peticiones, validación de `state`, cifrado DPAPI, cancelación y parseo de respuestas están cubiertos por pruebas unitarias locales, pero no se han probado contra cuentas reales de Gmail, Outlook, Microsoft Calendar, Google Calendar ni GitHub al no registrar aplicaciones externas ni usar cuentas personales.
- **Revocación remota en el proveedor**: «Desvincular cuenta» borra las credenciales locales cifradas; la revocación en el servidor del proveedor todavía requiere hacerlo desde la cuenta o implementar el endpoint de revocación por proveedor.
- **Apertura local de repositorios en Shellite Files**: el botón **Abrir en GitHub** abre la URL validada; detectar automáticamente una copia local en disco para abrirla en `shellite-files.exe` queda para la siguiente iteración.
- **Traza de Windows y sesión real completa**: la medición anterior mide el proceso en un escritorio privado con contadores del proceso; falta repetir el banco completo (`bench/bench.ps1` + traza ETW de disco y procesos Git + pruebas en sesión real con varios monitores físicos y Narrador) antes de activar la vista nativa por defecto.

### Distribución libre

Mover un icono cambia su posición en la vista. Mantener una cuadrícula invisible y enseñar la celda de destino solo durante el arrastre. La maqueta intercambia posiciones para probar la distribución. En la vista real, diferenciar esa acción de soltar un archivo sobre una carpeta o la papelera. Nunca ejecutar una operación de archivos en un gesto ambiguo.

El doble clic para despejar el fondo se podrá desactivar. El menú permitirá mostrar los iconos de nuevo aunque no se conozca el gesto. Ocultarlos conserva sus posiciones y no modifica los archivos.

Cada configuración de monitores conservará su distribución. Si falta una pantalla, los iconos pasarán provisionalmente a una zona visible sin sobrescribir la distribución original. Al reconectarla, se restaurará. Probar escalas mixtas, rotación, cambio del monitor principal y barra en distintos bordes.

Más adelante, permitir asignar un perfil a un [escritorio virtual](escritorios-virtuales.md). De forma predeterminada todos compartirían el mismo conjunto. Cambiar de perfil no debe ocultar ventanas ni alterar el contenido de las carpetas.

## Qué existe y qué se reutiliza

| Pieza | Punto de partida | Trabajo propuesto |
| --- | --- | --- |
| Escritorio | [desktop.rs](../crates/platform/src/desktop.rs) crea la ventana y gestiona fondo, pantallas y área útil en modo completo. | Ampliar los ajustes de fondo más allá de rellenar y extender. Conservar la ventana y el cálculo de área útil. |
| Iconos | [desk_icons.rs](../crates/platform/src/desk_icons.rs) aloja una vista de Windows mediante IShellView e IFolderView. Shellite guarda posiciones por configuración en `desktop.json`. | Sustituir primero el dibujo y la interacción. Mantener disponible la vista anterior hasta validar la nueva. |
| Menús y archivos | [desk_menu.rs](../crates/platform/src/desk_menu.rs) y [desk_files.rs](../crates/platform/src/desk_files.rs) ya adaptan menús y confirmaciones. | Separar las operaciones que dependen de la vista actual y conservar la integración del sistema. |
| Ventanas | Hay barra, Inicio, búsqueda, ajustes rápidos, notificaciones, gestor de archivos y administrador de tareas propios. | Reutilizarlos y mantener Ctrl + Mayús + Esc como acceso independiente al administrador de Windows. |

### Primera entrega verificable

1. **Importar en modo de lectura.** Capturar posiciones desde Explorer cuando esté disponible, antes de la transición. Mantener intacta la distribución de Windows. Si faltan datos, preferir una disposición guardada de Shellite y ubicar solo los elementos nuevos en huecos libres.
2. **Probar en un escritorio aislado.** Separar en `core` la identidad, los límites del monitor, la selección y la resolución de colisiones. Mantener las llamadas a Windows en `platform`. Dibujar una escena de iconos con caché acotada por tamaño, escala y tema, sin una ventana ni un temporizador por icono.
3. **Pasar a interacción real por etapas.** Empezar por seleccionar, abrir, mover y restaurar. Incorporar después las operaciones de archivos, accesibilidad y arrastre entre aplicaciones. Activar la nueva vista solo por elección del usuario hasta alcanzar paridad. Si falla, volver a la vista anterior.
4. **Guardar solo cambios.** Versionar los datos nuevos, conservar el formato anterior para volver atrás y comprobar la migración con copias. Guardar de forma atómica al terminar el gesto. Una lectura parcial, un cambio de monitor o un cierre inesperado no deben vaciar la distribución válida.
5. **Validar antes de recomendarla.** Probar altas, borrados y cambios de nombre externos, nombres duplicados, accesos rotos, carpetas sincronizadas, cambios rápidos de pantalla, reinicios y recuperación. Verificar que apagar la función recupera la vista anterior sin duplicar, borrar ni mover archivos.

El HTML sirve para decidir el aspecto y los gestos. Las pruebas de rendimiento corresponden a la implementación nativa en Rust.

## Sustituir Explorer con seguridad

La meta es trabajar sin que `explorer.exe` tenga que permanecer activo como escritorio. Explorer debe seguir disponible para recuperar la sesión. Se conservan el compositor de Windows, sus API de archivos, permisos y servicios, y las pantallas de bloqueo e inicio de sesión.

| Modalidad | Comportamiento actual |
| --- | --- |
| Instalación normal | [install.ps1](../install.ps1) instala la barra junto a Explorer por defecto. |
| Sustitución explícita | `-ReplaceExplorer` solicita `--install --desktop`. Configura el shell del usuario e intenta la transición. Desde una consola elevada se aplaza al siguiente inicio de sesión. |
| Ajuste «Iniciar sesión sin Explorer» | Configura la cuenta para el siguiente inicio. El ajuste por sí solo no acredita quién controla la sesión actual. |

En una comprobación del 28 de diciembre de 2026 con la 0.2.2 instalada, el inicio de sesión estaba configurado para Shellite y la ventana devuelta por `GetShellWindow()` pertenecía a Explorer. Es una observación puntual. Queda por determinar si hubo una transición aplazada, recuperación, reinicio de Explorer u otra causa. La existencia de un proceso de Explorer por sí sola tampoco identifica al propietario del escritorio.

**Primer diagnóstico propuesto.** Mostrar en Ajustes el modo solicitado, el modo efectivo y el último motivo de recuperación. Registrar únicamente transiciones de sesión, sin historial periódico de actividad. Contrastar el propietario de la ventana, el estado del escritorio de Shellite y el vigilante. En modo completo el anfitrión `ShellAppRuntime.exe` puede figurar como shell para que funcionen Ajustes y las aplicaciones de la Tienda. No terminar procesos por su nombre.

Ofrecer en el instalador **Modo compatible** y **Shellite completo** con explicación de efectos, momento de activación y vuelta atrás. Conservar el modo compatible por defecto mientras falte validar el completo. Preservar las salvaguardas de [entry.rs](../crates/shell/src/entry.rs) y [alone.rs](../crates/shell/src/alone.rs).

- Mayús al iniciar sesión permite usar Explorer esa vez. Comprobarlo en un inicio real.
- Dos inicios fallidos antes del primer minuto desactivan la sustitución. La tarea de rescate comprueba a los 30 segundos si falta el escritorio.
- La salida voluntaria o tres fallos en un minuto devuelven Explorer. Verificar también una actualización interrumpida y una desinstalación.
- Probar inicio directo, suspensión y reanudación, sesiones largas, dos monitores físicos, juegos con antitrampas, aplicaciones de la Tienda y recuperación tras un fallo del vigilante. Distinguir pruebas aisladas de sesiones reales.

El Panel de control y las demás carpetas virtuales se abren en Shellite Files, y las barras de terceros que reservan espacio (AppBar) las atiende la bandeja. Ambas cosas están probadas de forma aislada. Los programas de inicio de la Tienda y las entradas RunOnce del equipo siguen fuera del [inicio habitual](MODO-SHELL.md#usar-explorer-en-el-próximo-inicio), con una sesión de Explorer como alternativa. La selección de carpetas conserva el diálogo de Windows. Falta validar en una sesión real las barras de terceros y [Win+Tab](escritorios-virtuales.md), con varias pantallas y escalas. Los diálogos estándar de apertura y guardado se describen en [Abrir y guardar archivos](MODO-SHELL.md#abrir-y-guardar-archivos). La [documentación del prototipo](MODO-SHELL.md) distingue lo que ya se ha comprobado.

## Reposo y consumo

La [medición histórica](../README.es.md#medido) registró 66,8 MiB privados residentes con Windows y 56,2 MiB con una compilación de la 0.2.0 anterior al lector README definitivo. Windows ganó en CPU en reposo con un 0,0050 % de un núcleo frente al 0,0283 % de Shellite. Estas cifras no describen la 0.2.3 ni prueban el consumo del escritorio propuesto.

### Por dónde empezar

El escritorio ya no tiene el temporizador de cuatro segundos que consultaba las posiciones y las ventanas minimizadas. Ahora las comprobaciones parten de un evento y sus reintentos están acotados.

`IShellView` puede mover iconos sin enviar un mensaje a la lista ni un evento de accesibilidad. Ocurre, por ejemplo, cuando otro programa los coloca. Shellite observa también el redibujado (`WM_PAINT`) y su suspensión (`WM_SETREDRAW`), que acompañaron a todos los movimientos en las pruebas, incluso con la lista oculta. Consulta las posiciones un segundo después del primer redibujado, sin retrasar una consulta ya pendiente. Pasar el ratón por los iconos también redibuja la lista, así que mientras se mueve puede haber una consulta por segundo. Si `desktop.json` está ocupado por otro programa, Shellite no coloca ni guarda nada hasta poder leerlo. La vista nativa guarda al terminar cada arrastre y no necesita este mecanismo.

El coste en CPU y disco está por medir en la misma máquina frente a la versión anterior.

- Mantener la distribución en memoria. Reaccionar al final de un arrastre, a cambios de archivos, escala, monitores y área útil. Agrupar ráfagas y reconciliar la lista si se pierden notificaciones. Evitar E/S en el hilo de interfaz.
- Actualizar la barra con eventos de ventanas, batería y red. Despertar el reloj al cambiar la unidad visible. Limitar muestreos al tiempo que sean visibles las métricas. Detener trabajo obsoleto y animaciones al ocultar o minimizar.
- Medir por separado la precarga del explorador, el lector README y las vistas Git. No lanzar ni mantener Git en reposo. Contabilizar las comprobaciones programadas de actualizaciones por separado y declarar cualquier actividad incidental.

### Objetivos y pruebas

| Métrica | Criterio propuesto |
| --- | --- |
| CPU del conjunto en reposo | Aproximarse a cero y mejorar a Windows en la misma sesión de pruebas. Objetivo orientativo inferior al 0,005 % de un núcleo. |
| Memoria privada residente del conjunto | Mejorar a Windows. Objetivo inicial inferior a 50 MiB sin ventanas de carpetas. |
| Memoria privada por ventana del explorador | Menos de 10 MB, es decir, 10 000 000 bytes. Distinguirla de la memoria privada residente. |
| Listado local visible | Menos de 50 ms con 20 archivos y de 100 ms con 5 000. |
| Disco y Git en reposo | Cero lecturas y escrituras atribuibles y cero procesos Git iniciados o vivos por Shellite. |

Comparar Windows solo, modo compatible y modo completo en el mismo equipo inactivo. Para cambios de ejecución, medir también la base y el candidato en release, con los mismos datos, pantallas y opciones. Sumar barra, vigilante, proceso precargado, auxiliares, ShellAppRuntime y Explorer si siguen activos. Declarar exclusiones y calcular el coste incremental con cero, una y varias ventanas.

Usar [bench.ps1](../bench/bench.ps1) como punto de partida. Repetir al menos tres intervalos de 60 segundos tras estabilizar y ampliar si la resolución del contador impide distinguir resultados. Anotar medianas, dispersión, valores atípicos y condiciones. Verificar despertares, disco y creación de procesos con una traza de Windows. El contador `other_io` por sí solo no demuestra inactividad.

Para carpetas, usar [measure_folders](../crates/platform/examples/measure_folders.rs) con dos ejecutables release. Separar proceso nuevo, ventana precargada y navegación en una ventana existente. Medir hasta ver la lista correcta y comprobar creación y borrado. Seguir las [reglas de medición](../AGENTS.md) y repetir la serie completa antes de actualizar la tabla del README. Investigar regresiones reproducibles antes de integrar.

## Orden de trabajo propuesto

Las versiones son orientativas. La maqueta puede revisarse ya, mientras se mide la base.

| Hito | Resultado que se quiere comprobar |
| --- | --- |
| 0.2.4 | Identificar quién controla la sesión, explicar recuperaciones y medir el coste de los temporizadores antes y después. |
| 0.3.0 | Escritorio con iconos nativos opcionales, posiciones importadas, operaciones esenciales y vuelta a la vista anterior. |
| 0.3.1 | Ajustes de tamaño, espaciado y contraste. Prototipo opcional de widgets de cuenta en modo lectura. |
| 0.4.0 | Vista de tareas y [escritorios virtuales](escritorios-virtuales.md) con recuperación de ventanas. |
| 0.5.0 | Selector de archivos y cobertura de carpetas especiales. |
| 0.6.0 | Configuración avanzada e integración del sistema. |
| 1.0.0 | Recomendar el modo completo solo con recuperación, compatibilidad y rendimiento demostrados. |
