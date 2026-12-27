# Smooth sin Explorer: estado del prototipo

`smooth --shell` convierte a Smooth en el shell de Windows cuando `explorer.exe` no está en ejecución. Es un experimento
de esta rama local. Si ya hay un shell activo, el programa no cambia nada y termina con el código 3.

## Cómo está hecho

| Parte | Archivo | Función |
|---|---|---|
| Vigilante | `crates/shell/src/alone.rs` | Arranca el escritorio, lo reinicia si falla y abre Explorer tras tres fallos en un minuto o al salir |
| Escritorio | `crates/platform/src/desktop.rs` | Ventana de escritorio, fondo por pantalla o extendido, área de trabajo y programas de inicio |
| Iconos | `crates/platform/src/desk_icons.rs` | Aloja la vista de iconos de Windows, con sus menús, arrastre y papelera. Guarda las posiciones en `desktop.json`, una disposición por cada configuración de pantallas |
| Carpetas | `smooth-files.exe`, junto a `smooth.exe` | Gestor de archivos `rust-explorer` de [WinRust](https://github.com/HuhDept/WinRust) (MIT o Apache-2.0), compilado sin cambios desde `c0e43e7`. Si falta, se usa Explorer |
| Decisiones | `crates/core/src/session.rs` | Reglas de reinicio, líneas de comando, iconos visibles y medidas, con pruebas unitarias |
| Carpetas que abren otros programas | `crates/platform/src/folders.rs` | Asocia las carpetas a `smooth-files.exe` mientras dura la sesión. Si aun así aparece una ventana de Explorer, la cierra y abre la misma carpeta con `smooth-files.exe` |
| Teclas | `crates/platform/src/keys.rs` | `Win` con `E`, `R`, `D`, `I`, `X`, `P`, `Tab`, `Mayús+S`, flechas y `Mayús` con flechas, solo sin Explorer |
| Bandeja | `crates/platform/src/tray.rs` | Ofrece la ventana de tareas que buscan los programas que usan `ITaskbarList` |
| Comprobación | `crates/platform/examples/isolated.rs` | Ejecuta el modo en un escritorio Win32 aislado, sin afectar a la sesión |

## Comprobado en un escritorio aislado

- Registro como shell, barra en dos pantallas y rechazo de una segunda copia.
- Vuelta tras un cierre forzado y salida ordenada.
- Fondo extendido en dos pantallas y los mismos 13 iconos que muestra Explorer.
- Un programa WPF con progreso en la barra de tareas funciona.
- Acople a la mitad izquierda y derecha, maximizar, restaurar y minimizar.
- La disposición de iconos guardada en el registro no cambia.
- Un icono movido conserva su sitio tras un cierre forzado.
- Abrir un acceso directo a una carpeta, Este equipo y la papelera muestra las ventanas de `smooth-files.exe`.
- Mover una ventana a la otra pantalla y de vuelta.
- Otro programa abre una carpeta y una unidad, y aparece `smooth-files.exe`. Después, la asociación queda como estaba.

La lista de programas de inicio coincide con lo que Windows lanzó en el último inicio de sesión.

## Sin comprobar

- Teclas, ratón y menús en una pantalla visible. Incluye el menú de `Win+X`, la vista de `Win+Tab` y la ventana de `Win+P`.
- «Mostrar en carpeta» desde otros programas. En el escritorio aislado abre la carpeta, pero sin seleccionar el archivo y con 20 segundos de espera para quien lo pide. Allí Windows consulta al Explorer de la sesión, así que no sirve como prueba.
- Programas que ejecutan `explorer.exe` directamente: comprobadas las reglas y la lectura de la ventana, no el cambio completo. Explorer arranca un momento y se cierra.
- Parpadeo de los iconos: algunas capturas aisladas recogen el fondo ya pintado y los iconos todavía no.
- Reserva de espacio para la barra: en las pruebas aisladas no se aplica.
- Ajustes y aplicaciones de la Tienda mediante `ShellAppRuntime.exe`.
- Notificaciones y bandeja del sistema sin Explorer.
- Vuelta a Explorer cuando el registro ya no lo tenga como shell.
- Ahorro real de memoria. El fondo ocupa unos 27 MB fuera de la memoria privada del proceso.

## Pendiente

- Ajustes de fondo distintos de «Rellenar» y «Extender».
- El Panel de control y otras carpetas que no están en un disco siguen en Explorer.
- Barras de otros programas que piden espacio en la pantalla (AppBar).
- Programas de inicio de la Tienda y entradas `RunOnce` del equipo.
- Copiar al empezar la disposición de iconos que tenía Explorer.
- Escritorios virtuales en `Win+Tab`: solo muestra las ventanas abiertas.

## Medición

`sandbox/smooth-shell.wsb` compara ambos casos en Windows Sandbox y guarda el resultado en `sandbox/resultado`.
