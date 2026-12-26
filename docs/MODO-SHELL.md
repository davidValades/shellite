# Smooth sin Explorer: estado del prototipo

`smooth --shell` convierte a Smooth en el shell de Windows cuando `explorer.exe` no está en ejecución. Es un experimento
de esta rama local. Si ya hay un shell activo, el programa no cambia nada y termina con el código 3.

## Cómo está hecho

| Parte | Archivo | Función |
|---|---|---|
| Vigilante | `crates/shell/src/alone.rs` | Arranca el escritorio, lo reinicia si falla y abre Explorer tras tres fallos en un minuto o al salir |
| Escritorio | `crates/platform/src/desktop.rs` | Ventana de escritorio con el fondo de Windows, área de trabajo, programas de inicio, `Win+E`, `Win+R` y `Win+D` |
| Decisiones | `crates/core/src/session.rs` | Reglas de reinicio, líneas de comando y área de trabajo, con pruebas unitarias |
| Comprobación | `crates/platform/examples/isolated.rs` | Ejecuta el modo en un escritorio Win32 aislado, sin afectar a la sesión |

## Comprobado

- Pruebas unitarias de todo el proyecto.
- En un escritorio aislado: registro como shell, barra en dos pantallas, rechazo de una segunda copia, vuelta tras un
  cierre forzado y salida ordenada.
- La lista de programas de inicio coincide con lo que Windows lanzó en el último inicio de sesión.

## Sin comprobar

- Dibujo del fondo, reserva de espacio para la barra y atajos de teclado en una pantalla visible.
- Ajustes y aplicaciones de la Tienda mediante `ShellAppRuntime.exe`.
- Notificaciones y bandeja del sistema sin Explorer.
- Vuelta a Explorer cuando el registro ya no lo tenga como shell.
- Ahorro real de memoria.

## Pendiente

- Iconos del escritorio.
- Barras de otros programas que piden espacio en la pantalla (AppBar).
- `ITaskbarList`: algunos programas WPF la necesitan y hoy la presta Explorer.
- Entradas `RunOnce` y programas de inicio de la Tienda.
- «Mostrar en la carpeta» sin arrancar otro shell.

## Medición

`sandbox/smooth-shell.wsb` compara ambos casos en Windows Sandbox y guarda el resultado en `sandbox/resultado`.
