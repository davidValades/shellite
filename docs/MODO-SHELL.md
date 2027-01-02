# Shellite sin Explorer: estado del prototipo

Consulta la [documentación del escritorio y widgets](ESCRITORIO.md) y la [maqueta de referencia](escritorio.html). Los iconos salen en la lista de Shellite y la vista de Windows queda como último recurso; la capa nativa de widgets y persistencia por eventos se activa de forma opcional con `SHELLITE_NATIVE_DESKTOP=1` o se prueba de forma aislada con `shellite --desktop-demo`.

`shellite --shell` pone a Shellite en el lugar de `explorer.exe` cuando este no está en ejecución. Para Windows, el shell pasa a ser `ShellAppRuntime.exe`: sin él no abren Ajustes ni las aplicaciones de la Tienda. Shellite crea el escritorio y dibuja su barra. Los iconos de archivos salen en una lista propia. Si falla, aloja una vista de Windows (`IShellView`). Es un experimento. Si ya hay un shell activo, el programa no cambia nada y termina con el código 3.

## Qué significa trabajar sin Explorer

Hay tres comprobaciones distintas.

1. **Quién controla el escritorio.** El valor `Shell` del usuario indica qué se intentará iniciar. Hay que contrastarlo con el propietario de [`GetShellWindow()`](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-getshellwindow), la ventana de escritorio de Shellite y su vigilante. En Windows 11 puede aparecer `ShellAppRuntime.exe` como anfitrión.
2. **Qué puede volver a abrir Explorer.** Las aplicaciones pueden invocar directamente `explorer.exe /select`. El traspaso de una carpeta a Shellite puede suceder después de que ya haya arrancado otro proceso. Shellite aloja la vista nativa del Panel de control y de las carpetas virtuales. Si el proveedor no admite la navegación o la selección, se conserva la ventana externa. En una prueba de uso diario hay que registrar arranques transitorios además de procesos residentes.
3. **Qué interfaces proporciona Windows.** La vista de iconos, las extensiones de menú, Ejecutar y los diálogos comunes de archivos pueden existir sin una barra de Explorer. Sustituirlos visualmente requiere trabajo independiente. Las aplicaciones también pueden dibujar sus propios selectores.

**Búsqueda y widgets.** Shellite conserva `ShellAppRuntime.exe` para las aplicaciones de la Store, los enlaces y los avisos. En Ajustes → Windows → Aplicaciones, «Desactivar la búsqueda y los widgets de Windows» solicita permiso de administrador una vez para todas las cuentas. Aplica [DisableSearch](https://learn.microsoft.com/windows/client-management/mdm/policy-csp-search#disablesearch) y [AllowNewsAndInterests](https://learn.microsoft.com/windows/client-management/mdm/policy-csp-newsandinterests#allownewsandinterests) al próximo inicio de sesión. Cada una va por separado: si Windows rechaza la de widgets, o ya la administra otro, la búsqueda se desactiva igualmente y Ajustes dice cuál falta. Algunas versiones de Windows protegen `AllowNewsAndInterests` contra cualquier programa; Shellite no lo rodea. Si otra cosa ha escrito después en la misma clave, Shellite pregunta antes de restaurar. El índice y las funciones de Shellite se conservan. Falta medir el ahorro real.

Al volver de forma permanente a Explorer o al desinstalar se ofrece deshacer los cambios propios. Un rescate por caída o con Mayús nunca pide elevación. Si otra herramienta escribe en la misma clave, incluso en otro valor, Shellite deja la directiva intacta por precaución. Las marcas antiguas de búsqueda carecen de fecha y no permiten detectar que alguien haya vuelto a escribir el mismo valor.

Conviene mantener `explorer.exe` instalado para la recuperación. El objetivo de uso diario es poder iniciar sesión, trabajar y salir sin depender de un Explorer residente. Una sesión de prueba en un escritorio Win32 aparte no demuestra que funcionen el arranque en frío o la recuperación de una cuenta real.

## Abrir y guardar archivos

Desde la versión 0.2.7, **Ajustes → General → Windows → Abrir y guardar con Shellite** controla el selector tanto junto a Explorer como en modo completo. En una descarga se puede editar el nombre, cambiar el tipo, navegar o crear una carpeta con **Ctrl+Mayús+N**. **Diálogo de Windows** devuelve la ventana original. El navegador conserva la descarga, la extensión predeterminada y las confirmaciones de sobrescritura.

El selector comparte con Archivos los iconos de la barra lateral, la ruta, la búsqueda y la lista. Si activas los iconos en color en el menú **Ver** de Archivos, se aplican al siguiente diálogo. Tras actualizar, Shellite espera a tener la versión correspondiente de Archivos antes de activar el selector. Mientras tanto se puede seguir usando la ventana de Windows.

[Captura en español, tema oscuro](images/guardar-como.png) · [Captura en inglés, tema claro](images/save-as.png)

El [selector](../files/plugins/rust-explorer/picker/README.md) reconoce diálogos estándar mediante eventos fuera del proceso. Mientras Windows crea el diálogo, el selector lo vuelve transparente y prepara una ventana para esa petición. En cuanto conoce la carpeta puede leerla y pintar la lista. Comprueba los controles antes de mostrarla y solo entonces pide a Windows que oculte su diálogo. Si no puede completar la operación a tiempo, devuelve el diálogo original. Si el programa queda por encima del selector al ocultar el diálogo original, el selector se coloca justo encima del programa sin cambiar el foco. La selección de carpetas, los programas elevados, las ventanas fijadas siempre encima y los casos que no se reconocen conservan su propia ventana. No se modifican archivos del sistema ni se carga código en el navegador.

En un escritorio Win32 aislado se comprobó el propietario de `GetShellWindow()` con `--shell-run` en modo de prueba y se lanzó el selector por separado. Brave, con perfil temporal, descargó un HTML local con otro nombre y en otra carpeta. Se comprobaron los bytes del archivo. Con diálogos de prueba se verificaron también el tipo devuelto, la cancelación, el rechazo de una sobrescritura, una carpeta nueva y la recuperación al terminar el selector.

## Objetivo: uso diario sin Explorer, con rescate

La meta no es borrar `explorer.exe`: es que Windows inicie directamente en Shellite y que Explorer no se ejecute durante el uso normal, ni siquiera de forma transitoria. Explorer debe seguir instalado y poder volver por una acción explícita o automáticamente si Shellite no arranca o falla repetidamente. `ShellAppRuntime.exe` es un componente distinto de Windows y queda fuera de esta sustitución. [Paneles de Windows que siguen cargados](PANELES-DE-WINDOWS.md) explica qué hacen `ShellExperienceHost.exe`, `ShellHost.exe` y los widgets, y qué se perdería sin ellos.

El seguimiento principal está en la [issue #20](https://github.com/davidValades/shellite/issues/20). Sus tareas se dividen en sub-issues para poder implementarlas y cerrarlas por separado:

- [ ] [Escritorio nativo: iconos, operaciones y disposición](https://github.com/davidValades/shellite/issues/26).
- [ ] [Carpetas especiales y enrutamiento sin Explorer](https://github.com/davidValades/shellite/issues/23).
- [ ] [Selectores de archivos: cubrir diálogos pendientes y documentar límites](https://github.com/davidValades/shellite/issues/24).
- [ ] [Bandeja del sistema independiente de Explorer](https://github.com/davidValades/shellite/issues/25).
- [ ] [Compatibilidad con AppBars de terceros](https://github.com/davidValades/shellite/issues/30).
- [ ] [Programas de inicio: cubrir las fuentes que procesa Explorer](https://github.com/davidValades/shellite/issues/28).
- [ ] [Vista general de escritorios virtuales en `Win+Tab`](https://github.com/davidValades/shellite/issues/27).
- [ ] [Inicio de sesión, actualizaciones y recuperación de emergencia](https://github.com/davidValades/shellite/issues/22).
- [ ] [Validación de compatibilidad en sesiones reales](https://github.com/davidValades/shellite/issues/21).
- [ ] [Medición de rendimiento y detección de arranques residuales](https://github.com/davidValades/shellite/issues/29).

La documentación describe el estado técnico y las pruebas; las sub-issues son el seguimiento de ejecución. No se considerará listo para uso diario hasta validar el inicio en frío sin Explorer, las rutas de rescate y el rendimiento en la misma máquina.

## Cómo está hecho

| Parte | Archivo | Función |
|---|---|---|
| Vigilante | `crates/shell/src/alone.rs` | Arranca el escritorio, lo reinicia si falla y abre Explorer tras tres fallos en un minuto o al salir |
| Escritorio | `crates/platform/src/desktop.rs` | Ventana de escritorio, fondo por pantalla o extendido, área de trabajo y programas de inicio |
| Iconos | `crates/platform/src/desk_icons.rs` | Aloja la vista de iconos de Windows, con su arrastre y papelera. Guarda las posiciones en `desktop.json`, una disposición por cada configuración de pantallas |
| Menús del escritorio | `crates/platform/src/desk_menu.rs` | Pide el menú a la vista de iconos y lo dibuja con los colores de Shellite, junto con lo que añaden otros programas |
| Archivos del escritorio | `crates/platform/src/desk_files.rs` | Pregunta en lugar de Windows al borrar, pegar, renombrar o soltar. Lo que no necesita pregunta lo sigue haciendo Windows |
| Carpetas | `shellite-files.exe`, junto a `shellite.exe` | Gestor de archivos `rust-explorer` de [WinRust](https://github.com/HuhDept/WinRust) (MIT o Apache-2.0), con cambios nuestros, en `files/`. Si falta, se usa Explorer |
| Decisiones | `crates/core/src/session.rs` | Reglas de reinicio, líneas de comando, iconos visibles y medidas, con pruebas unitarias |
| Carpetas que abren otros programas | `crates/platform/src/folders.rs` | Asocia las carpetas a `shellite-files.exe` mientras dura la sesión. Si aun así aparece una ventana de Explorer, la cierra y abre la misma carpeta con `shellite-files.exe` |
| Teclas | `crates/platform/src/keys.rs` | `Win` con `E`, `R`, `D`, `M`, `I`, `X`, `P`, `.`, `;`, `Espacio`, `Tab`, `Mayús+S`, `Mayús+M`, flechas y `Mayús` con flechas, solo sin Explorer |
| Emojis y símbolos | `crates/shell/src/emoji.rs` | Panel de `Win+.`. Escribe en el programa que tiene el foco sin quitárselo. Detalles en [Entrada de texto](ENTRADA-DE-TEXTO.md) |
| Idioma del teclado | `crates/platform/src/layouts.rs` | Distribución siguiente o anterior con `Win+Espacio` |
| Bandeja | `crates/platform/src/tray.rs` | Ofrece la ventana de tareas que buscan los programas que usan `ITaskbarList`. Muestra su progreso e insignias en la barra y sus botones en la vista previa |
| Comprobación | `crates/platform/examples/isolated.rs` | Ejecuta el modo en un escritorio Win32 aislado, sin afectar a la sesión |

## Iniciar sesión sin Explorer

`shellite --desktop on` o el ajuste «Iniciar sesión sin Explorer» escriben el valor `Shell` del usuario. Ese cambio no necesita permisos de administrador y no afecta a las demás cuentas. Después, Shellite pide permiso una vez para apagar la búsqueda y los widgets de Windows, que sí afecta a todas. Si se rechaza, no vuelve a pedirlo. `crates/shell/src/entry.rs` reúne las vueltas a Explorer:

- Mayús pulsada al iniciar sesión: Explorer solo esa vez.
- Dos inicios seguidos en los que el escritorio no llega a durar un minuto: el ajuste se apaga solo.
- Si el contador de fallos está dañado o no se puede guardar, se devuelve el escritorio a Explorer para evitar un bucle de arranque.
- Una tarea de Windows revisa la sesión a los 30 segundos. Si falta el escritorio de Shellite y hay procesos de Explorer, comprueba si alguno controla el escritorio. Una ventana de carpeta por sí sola no impide el rescate. La tarea solo borra el valor y abre Explorer si sigue configurado el mismo comando de inicio. Las tareas antiguas conservan su comportamiento hasta volver a activar el ajuste.
- Tres fallos en un minuto, o salir de Shellite: Explorer en la misma sesión.

El vigilante comprueba la ventana al arrancar y al cumplirse un minuto del inicio de sesión. Después espera sin sondeo. Si el escritorio se bloquea, `shellite --quit` solicita la salida normal. Si no termina en diez segundos, el vigilante comprueba dos veces el bloqueo antes de cerrar su propio proceso hijo y volver a Explorer.

Solo `--sign-in` puede lanzar programas de inicio. `--shell` permite recuperar el escritorio sin repetirlos. La vuelta a Explorer se confirma comprobando quién controla el escritorio.

### Quién procesa el inicio

**Inicio habitual con el valor Shell de Winlogon.** El supervisor reserva las dos marcas volátiles de inicio en `Explorer\SessionInfo\<sesión>` antes de abrir el anfitrión de aplicaciones. Solo despacha la lista si consigue crear ambas y el escritorio responde. Si la segunda reserva falla, deshace la primera. Shellite respeta las marcas que ya existían. Una reserva denegada o incompleta puede dejar programas pendientes.

El supervisor conserva una única reserva durante los reintentos, la actualización y la vuelta a la versión anterior. Si devuelve la sesión a Explorer antes de despachar la lista, libera las marcas que creó. Una vez iniciado el despacho conserva ambas para evitar duplicados. Si el supervisor termina a mitad de la lista, las entradas restantes pueden quedar pendientes hasta la siguiente sesión. No hay un sondeo periódico.

La lista habitual incluye `Run` del usuario y del equipo, la vista de 32 bits del equipo y las carpetas Inicio. Una entrada ausente en `StartupApproved` conserva el comportamiento predeterminado. Si Windows deniega la lectura, el valor está vacío o la aplicación está desactivada, Shellite la omite. Se respetan las restricciones de Windows para `Run` y `RunOnce` del usuario y para `Run` del equipo.

Para `RunOnce` del usuario, Shellite necesita poder leer y retirar el valor. Lo retira antes de iniciar el comando salvo con el prefijo `!`, que aplaza la retirada hasta que Windows acepta el lanzamiento. Shellite no espera el código de salida del programa. Si al releer el valor detecta un cambio, lo conserva. En modo seguro omite la lista habitual y solo admite entradas puntuales con el prefijo `*`.

**Windows Shell Launcher.** En equipos administrados donde [Shell Launcher](https://learn.microsoft.com/windows/configuration/shell-launcher/configure) inicia directamente `shellite.exe --sign-in`, Windows ya procesa `Run` y `RunOnce`. Shellite reconoce el proceso padre [Eshell.exe o CustomShellHost.exe](https://learn.microsoft.com/windows/configuration/shell-launcher/) en el directorio de sistema. En este modo deja el inicio y la acción de salida a Windows. No instala ni configura esa característica. El administrador debe configurar la recuperación del puesto. No se presupone que Shell Launcher procese las carpetas Inicio ni las tareas de paquetes.

El valor `Shell` personalizado, la edición de Windows y la presencia de `ShellAppRuntime.exe` por sí solos no demuestran delegación. Si un intermediario oculta el proceso padre o Windows impide consultarlo, Shellite usa la ruta habitual y respeta las marcas de sesión existentes. Evita intermediarios en la configuración administrada.

Si Windows impide leer o borrar el valor de inicio, Shellite conserva la tarea de rescate y detiene la desinstalación. La prueba de Mayús simula la lectura de la tecla y comprueba que se conserva el contador de fallos. Falta validar la pulsación física durante el inicio de sesión.

Si un corte deja juntos `shellite.old.exe` y `shellite.new.exe` sin `shellite.exe`, la tarea de rescate abre primero Explorer. Después recupera el nombre del ejecutable anterior. El inicio con Shellite queda desactivado. La tarea no ejecuta la copia recuperada.

### Registro de recuperación

`%LOCALAPPDATA%\Shellite\recovery.log` guarda una línea por intervención. La aplicación usa `SMOOTH_HOME` cuando se configura un directorio de pruebas. Al superar 64 KiB, el registro anterior sustituye a `recovery.previous.log`. No hay sondeo ni escrituras periódicas. Si el directorio no admite escrituras, el rescate continúa sin registro.

Cada línea contiene la hora Unix en segundos, el motivo, la acción o resultado y el código de salida hexadecimal si existe. El guion indica que no se recibió un código. No se guardan argumentos, nombres de usuario, rutas ni títulos.

| Motivo | Interpretación |
|---|---|
| `shift`, `explorer-once`, `quit` | Salida voluntaria o inicio puntual con Explorer |
| `counter-invalid`, `counter-read`, `counter-write`, `sign-in-limit` | Contador de inicio dañado, inaccesible o con dos fallos |
| `desktop-crash`, `desktop-error`, `crash-limit` | Reintento del supervisor o límite de fallos alcanzado |
| `desktop-stalled`, `takeover-failed` | Escritorio bloqueado o sustitución fallida |
| `handover-failed`, `update-start-failed` | Intento de restaurar la versión anterior |
| `desktop-absent` | Intervención de la tarea de emergencia de Windows |
| `workspace-start`, `workspace-supervisor`, `workspace-exit`, `explorer-returned` | Recuperación de ventanas marcadas al iniciar, supervisar, salir o volver a Explorer |
| `workspace-write` | Cancelación del cambio de escritorio por un fallo al guardar las ventanas |
| `area-journal-damaged` | El registro de áreas de trabajo no se podía leer y cada pantalla recuperó su área completa |
| `files-create`, `files-load` | Fallo al crear o cargar la lista nativa e intento de abrir la vista de Windows |
| `desktop-exit`, `guard-exit` con `display-restored` o `display-failed` | Shellite terminó durante la prueba de 15 segundos de un cambio de pantalla. El supervisor (`desktop-exit`) o el guardián (`guard-exit`) pidió la configuración guardada por Windows, con éxito o sin él |
| `guard-open`, `guard-exit`, `guard-retry`, `guard-crash`, `manual` | Rescate de la barra de Windows o reinicio tras un fallo en modo compatible |

`explorer` confirma que Explorer controla el escritorio. `explorer-requested` solo confirma que la tarea pudo solicitar su inicio. `simulated` y `display-simulated` identifican una prueba aislada. Para actualizar una tarea antigua hay que volver a activar el ajuste.

### Probar el inicio y los bloqueos sin cambiar la sesión

Con una copia de prueba del ejecutable, ejecuta cada caso por separado desde la raíz del proyecto.

```text
cargo run --locked -p smooth-platform --example isolated -- target\fast\shellite.exe --sign-in
cargo run --locked -p smooth-platform --example isolated -- target\fast\shellite.exe --recovery-start
cargo run --locked -p smooth-platform --example isolated -- target\fast\shellite.exe --recovery
cargo run --locked -p smooth-platform --example isolated -- target\fast\shellite.exe --display-trial
```

El caso `--sign-in` comprueba que un escritorio que responde borra el contador al minuto, que la salida es limpia y que dos fallos previos impiden otro intento. Usa un directorio temporal y no lanza los programas de inicio.

`--recovery-start` bloquea la interfaz durante el arranque. `--recovery` espera al final de la comprobación inicial y pide salir con `--quit`. Ambos comprueban que terminan el proceso bloqueado y su supervisor. En este escritorio privado el supervisor simula la entrega a Explorer. Las pruebas no validan Winlogon ni la tarea programada.

`--display-trial` termina de golpe un proceso con un cambio de pantalla a prueba y comprueba que el guardián y el supervisor lo detectan. También comprueba que no hacen nada con la marca de otro proceso ni tras un cierre normal. La pantalla no cambia: la restauración se simula.

### Usar Explorer en el próximo inicio

Desde la copia configurada como escritorio, `shellite --desktop explorer-once` pide una sesión con Explorer. No cierra la sesión actual. `shellite --desktop` muestra si la petición sigue pendiente y `shellite --desktop cancel-once` la cancela.

Al iniciar sesión, Shellite consume la petición antes de reservar los programas de inicio. Windows puede entonces procesar las tareas de paquetes y las entradas de equipo que correspondan a esa sesión. La petición no borra el contador de fallos. Si Explorer recupera el escritorio, Shellite vuelve a quedar configurado para la sesión siguiente.

Es una opción de compatibilidad. En el inicio habitual sin Shell Launcher, Shellite no ejecuta ni borra `RunOnce` del equipo, incluidas las entradas de 32 bits. Microsoft limita [RunOnce de equipo](https://learn.microsoft.com/windows/win32/setupapi/run-and-runonce-registry-keys) a miembros de Administradores al iniciar sesión después de reiniciar. [Shell Launcher](https://learn.microsoft.com/windows/configuration/shell-launcher/) no está disponible en Windows Pro.

La API [StartupTask](https://learn.microsoft.com/uwp/api/windows.applicationmodel.startuptask) enumera las tareas del propio paquete. [ActivateApplication](https://learn.microsoft.com/windows/win32/api/shobjidl_core/nf-shobjidl_core-iapplicationactivationmanager-activateapplication) abre la aplicación mediante el contrato de lanzamiento genérico. Shellite deja a Windows la activación de inicio específica de cada paquete. No ejecuta auxiliares extraídos del manifiesto ni modifica permisos o preferencias del usuario. En el inicio habitual no se garantiza la activación de esas tareas.

`cargo test --locked --workspace startup` comprueba la detección del proceso padre, las reservas parciales y el despacho ante un arranque lento, un fallo y una actualización interrumpida. Las pruebas usan directorios temporales y estados simulados. No ejecutan entradas reales ni demuestran el comportamiento de un equipo administrado.

### Comprobar los programas de inicio

Ejecuta este diagnóstico de solo lectura al iniciar sesión con Explorer y después con Shellite, antes de abrir aplicaciones a mano.

```text
cargo run --locked --manifest-path files/Cargo.toml -p winrust-common --example check_startup
```

El diagnóstico contrasta las tareas habilitadas con el manifiesto actual de cada paquete. Busca el ejecutable por su ruta en la sesión actual y cuenta las entradas visibles de `RunOnce` del equipo en ambas vistas del registro. Un proceso presente no demuestra quién lo inició. Un proceso ausente puede haber terminado. El diagnóstico no ejecuta tareas ni modifica el registro.

### Iconos que tenía Explorer

Al activar el inicio sin Explorer, desde Ajustes, con `--desktop on` o con el instalador, Shellite pregunta a Explorer dónde está cada icono y lo guarda en `desktop-explorer-v1.json`. Solo lee, mediante las interfaces públicas `IShellWindows` e `IFolderView`. No carga código en Explorer ni modifica su disposición. Si no responde en tres segundos, la activación sigue sin la copia.

Las dos vistas de iconos usan esa copia solo si `desktop.json` no tiene una disposición para las mismas pantallas. Lo que se haya colocado en Shellite tiene prioridad, aunque se repita la copia.

- La copia solo contiene la configuración de pantallas que había en ese momento.
- Los iconos que se muevan en Explorer entre la activación y el siguiente inicio no se recogen. `shellite --desktop-snapshot` repite la copia mientras Explorer esté abierto.
- Si Explorer no tiene el escritorio, no hay a quién preguntar. Shellite no interpreta los datos privados que Explorer guarda en el registro.
- Shellite ajusta los iconos a su cuadrícula. La posición puede variar en menos de una celda.

### Desde el instalador

`install.ps1 -ReplaceExplorer` llama a `shellite --install --desktop`: copia los archivos, escribe el valor `Shell`, cierra Explorer igual que su orden «Salir de Explorer» y arranca `--shell`. Sin esa opción solo pone la barra. Desde una consola de administrador no cambia el escritorio al momento, porque todo lo que se abriese después sería administrador: queda para el siguiente inicio de sesión. Si el escritorio no aparece en 25 segundos, apaga el ajuste y devuelve Explorer.

### Cuándo se sigue usando Explorer

Con Shellite como escritorio, las carpetas se abren en Shellite Files. También los accesos directos a carpetas, las órdenes `explorer.exe` con una ubicación o `/select`, «Abrir en ventana nueva», «Abrir ubicación del archivo» y los `.zip` cuando Windows los tiene asociados a sus carpetas comprimidas.

Lo mismo vale para `.7z`, `.rar`, `.tar`, `.gz`, `.bz2`, `.xz`, `.zst`, `.cab`, las búsquedas guardadas y los enlaces `search-ms:` y `search:`. Se ven en una ventana de Shellite Files con la vista de Windows. Si has elegido otro programa para un tipo de archivo, se abre con ese programa. Si hay varios y no has elegido ninguno, Windows pregunta. Mientras dura la sesión, Shellite atiende estos tipos solo si iban a Explorer, y los devuelve al salir.

- Si falta `shellite-files.exe`, se usa Explorer.
- Si está pero no arranca o termina con un error en los primeros cinco segundos, Shellite avisa una vez por intento y no abre Explorer. No detecta un proceso que se queda bloqueado sin mostrar su ventana.
- Otro programa puede lanzar `explorer.exe` directamente. Shellite oculta esa ventana y abre la carpeta en Files, pero Explorer llega a arrancar.
- Los verbos de extensiones de terceros y las asociaciones de otros tipos de archivo pueden iniciar el programa que elijan.

## Comprobado en un escritorio aislado

- Registro como shell, barra en dos pantallas y rechazo de una segunda copia.
- Vuelta tras un cierre forzado y salida ordenada.
- Fondo extendido en dos pantallas y los mismos 13 iconos que muestra Explorer.
- Un programa WPF con progreso en la barra de tareas funciona.
- Acople a mitades y cuartos con `Win` y las flechas, maximizar, restaurar y minimizar, también con una ventana que no admite un tamaño tan pequeño.
- Acople al soltar una ventana en un borde o una esquina, con un puntero simulado.
- La disposición de iconos guardada en el registro no cambia.
- Un icono movido conserva su sitio tras un cierre forzado.
- Abrir un acceso directo a una carpeta, Este equipo y la papelera muestra las ventanas de `shellite-files.exe`.
- Mover una ventana a la otra pantalla y de vuelta.
- Otro programa abre una carpeta y una unidad, y aparece `shellite-files.exe`. Después, la asociación queda como estaba.

La lista de programas de inicio coincide con lo que Windows lanzó en el último inicio de sesión.

## Comprobado en la sesión real

`prueba-sin-explorer\probar.ps1` cierra Explorer durante unos minutos, deja a Shellite solo y lo devuelve. No cambia el inicio de sesión.

- Explorer vuelve en uno o dos segundos, con el Shellite instalado.
- Otro programa abre una carpeta, «Mostrar en carpeta» selecciona el archivo en 0,2 s y `explorer.exe /select` acaba en `shellite-files.exe` en unos 2 s, sin que quede ningún Explorer.
- Ajustes y Microsoft Store abren en 2 s.
- `Win+D`, `Win+X`, `Win+Tab`, `Win+P` y los avisos de otros programas.
- Fondo de pantalla e iconos.

Explorer puede quedarse colgado al cerrarse si llevaba pocos minutos abierto. En ese caso, el script lo termina.

En la sesión real, con el valor `Shell` puesto y Explorer cerrado a mano: arranque con `--sign-in`, vuelta a Explorer en 1 s al salir, apagado automático tras dos fallos en 2 s y rescate de la tarea en 31 s.

## Sin comprobar

- Progreso, insignias y botones de vista previa con programas reales. La prueba usa un programa propio en un escritorio privado.
- Abrir un `.7z` o un enlace `search-ms:` desde un navegador en la sesión real, con Shellite como escritorio.
- El aviso al conectar un dispositivo USB y «Quitar con seguridad» con dispositivos reales. Las pruebas usan datos simulados y no expulsan nada.
- Mayús al iniciar sesión.

- Juegos, en especial los que llevan antitrampas.
- Inicio de sesión directo con Shellite, sin que Explorer haya arrancado antes.
- Uso durante horas y suspensión del equipo.
- Uso con dos pantallas a la vez en la sesión real.

## Pendiente

- Ajustes de fondo distintos de «Rellenar» y «Extender».
- Las ubicaciones virtuales usan una ventana de Shellite Files con la vista de Windows. Alt+Izquierda, Alt+Derecha y Alt+Arriba navegan por ella. Las extensiones de terceros pueden iniciar otros procesos al ejecutar sus verbos.
- Probar en una sesión real las barras de otros programas que piden espacio (AppBar), con varias pantallas, escalas distintas y un portátil que se desacopla. Shellite ya las atiende y las pruebas aisladas cubren el reparto, la recuperación y la vuelta de una pantalla.
- Los programas de inicio de la Tienda y las entradas `RunOnce` del equipo no se ejecutan en el inicio habitual. Es un límite conocido, con [una sesión de Explorer](#usar-explorer-en-el-próximo-inicio) como alternativa.
- `Win+M` y `Win+Mayús+M` ya los atiende Shellite; quedan por probar en una sesión real.
- Probar en una sesión real el [panel de emojis y el cambio de idioma](ENTRADA-DE-TEXTO.md): en un escritorio privado Windows no deja enviar teclas.
- La selección de carpetas conserva el diálogo de Windows.
- Comprobar en un inicio real que los iconos copiados de Explorer quedan en su sitio. La lectura desde Explorer ya se ha comprobado.
- Probar en una sesión real el arrastre de ventanas a bordes y esquinas, y los cuartos entre pantallas con escalas distintas.
- Probar [Win+Tab](escritorios-virtuales.md) en una sesión real con varias pantallas, con especial atención al foco, las miniaturas y el arrastre entre escritorios.
- Medir en la misma máquina el coste de los dos procesos del selector, la latencia hasta ver el contenido y la actividad de disco en reposo. Repetir con el selector desactivado y con varias ventanas.
- Verificar inicio directo, actualizaciones interrumpidas y vuelta de emergencia sin duplicar los programas de inicio. Contrastar el registro con los resultados de la sesión real.

## Medición

`sandbox/smooth-shell.wsb` compara ambos casos en Windows Sandbox y guarda el resultado en `sandbox/resultado`.
