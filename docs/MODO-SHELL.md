# Smooth sin Explorer: estado del prototipo

`smooth --shell` convierte a Smooth en el shell de Windows cuando `explorer.exe` no está en ejecución. Es un experimento
de esta rama local. Si ya hay un shell activo, el programa no cambia nada y termina con el código 3.

## Cómo está hecho

| Parte | Archivo | Función |
|---|---|---|
| Vigilante | `crates/shell/src/alone.rs` | Arranca el escritorio, lo reinicia si falla y abre Explorer tras tres fallos en un minuto o al salir |
| Escritorio | `crates/platform/src/desktop.rs` | Ventana de escritorio, fondo por pantalla o extendido, área de trabajo y programas de inicio |
| Iconos | `crates/platform/src/desk_icons.rs` | Aloja la vista de iconos de Windows, con sus menús, arrastre y papelera |
| Decisiones | `crates/core/src/session.rs` | Reglas de reinicio, líneas de comando, iconos visibles y medidas, con pruebas unitarias |
| Teclas | `crates/platform/src/keys.rs` | `Win` con `E`, `R`, `D`, `I`, `Mayús+S` y flechas, solo sin Explorer |
| Bandeja | `crates/platform/src/tray.rs` | Ofrece la ventana de tareas que buscan los programas que usan `ITaskbarList` |
| Comprobación | `crates/platform/examples/isolated.rs` | Ejecuta el modo en un escritorio Win32 aislado, sin afectar a la sesión |

## Comprobado en un escritorio aislado

- Registro como shell, barra en dos pantallas y rechazo de una segunda copia.
- Vuelta tras un cierre forzado y salida ordenada.
- Fondo extendido en dos pantallas y los mismos 13 iconos que muestra Explorer.
- Un programa WPF con progreso en la barra de tareas funciona.
- Acople a la mitad izquierda y derecha, maximizar, restaurar y minimizar.
- La disposición de iconos guardada en el registro no cambia.

La lista de programas de inicio coincide con lo que Windows lanzó en el último inicio de sesión.

## Sin comprobar

- Teclas, ratón y menús en una pantalla visible.
- Reserva de espacio para la barra: en las pruebas aisladas no se aplica.
- Ajustes y aplicaciones de la Tienda mediante `ShellAppRuntime.exe`.
- Notificaciones y bandeja del sistema sin Explorer.
- Vuelta a Explorer cuando el registro ya no lo tenga como shell.
- Ahorro real de memoria. El fondo ocupa unos 27 MB fuera de la memoria privada del proceso.

## Pendiente

- Recordar la posición de los iconos cuando el usuario los mueve.
- Ajustes de fondo distintos de «Rellenar» y «Extender».
- Barras de otros programas que piden espacio en la pantalla (AppBar).
- Programas de inicio de la Tienda y entradas `RunOnce` del equipo.
- `Win+Tab`, `Win+X`, `Win+P` y mover ventanas entre pantallas con el teclado.

## Medición

`sandbox/smooth-shell.wsb` compara ambos casos en Windows Sandbox y guarda el resultado en `sandbox/resultado`.
