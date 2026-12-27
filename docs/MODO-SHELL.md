# Smooth sin Explorer: estado del prototipo

`shellite --shell` pone a Smooth en el lugar de `explorer.exe` cuando este no está en ejecución. Para Windows, el shell pasa a ser `ShellAppRuntime.exe`: sin él no abren Ajustes ni las aplicaciones de la Tienda. El escritorio, la barra y los iconos son de Smooth. Es un experimento
de esta rama local. Si ya hay un shell activo, el programa no cambia nada y termina con el código 3.

## Cómo está hecho

| Parte | Archivo | Función |
|---|---|---|
| Vigilante | `crates/shell/src/alone.rs` | Arranca el escritorio, lo reinicia si falla y abre Explorer tras tres fallos en un minuto o al salir |
| Escritorio | `crates/platform/src/desktop.rs` | Ventana de escritorio, fondo por pantalla o extendido, área de trabajo y programas de inicio |
| Iconos | `crates/platform/src/desk_icons.rs` | Aloja la vista de iconos de Windows, con sus menús, arrastre y papelera. Guarda las posiciones en `desktop.json`, una disposición por cada configuración de pantallas |
| Carpetas | `shellite-files.exe`, junto a `shellite.exe` | Gestor de archivos `rust-explorer` de [WinRust](https://github.com/HuhDept/WinRust) (MIT o Apache-2.0), compilado sin cambios desde `c0e43e7`. Si [rustyfiles](https://github.com/gelenmedya/rustyfiles) (MIT) está instalado o descomprimido en `rustyfiles\`, se usa ese. Si no hay ninguno, se usa Explorer |
| Decisiones | `crates/core/src/session.rs` | Reglas de reinicio, líneas de comando, iconos visibles y medidas, con pruebas unitarias |
| Carpetas que abren otros programas | `crates/platform/src/folders.rs` | Asocia las carpetas a `shellite-files.exe` mientras dura la sesión. Si aun así aparece una ventana de Explorer, la cierra y abre la misma carpeta con `shellite-files.exe` |
| Teclas | `crates/platform/src/keys.rs` | `Win` con `E`, `R`, `D`, `I`, `X`, `P`, `Tab`, `Mayús+S`, flechas y `Mayús` con flechas, solo sin Explorer |
| Bandeja | `crates/platform/src/tray.rs` | Ofrece la ventana de tareas que buscan los programas que usan `ITaskbarList` |
| Comprobación | `crates/platform/examples/isolated.rs` | Ejecuta el modo en un escritorio Win32 aislado, sin afectar a la sesión |

## Iniciar sesión sin Explorer

`shellite --desktop on` o el ajuste «Iniciar sesión sin Explorer» escriben el valor `Shell` del usuario. No hacen falta permisos de administrador y las demás cuentas no cambian. `crates/shell/src/entry.rs` reúne las vueltas a Explorer:

- Mayús pulsada al iniciar sesión: Explorer solo esa vez.
- Dos inicios seguidos en los que el escritorio no llega a durar un minuto: el ajuste se apaga solo.
- Una tarea de Windows revisa la sesión a los 30 segundos. Si no están ni Smooth ni Explorer, borra el valor y abre Explorer.
- Tres fallos en un minuto, o salir de Smooth: Explorer en la misma sesión.

## Comprobado en un escritorio aislado

- Registro como shell, barra en dos pantallas y rechazo de una segunda copia.
- Vuelta tras un cierre forzado y salida ordenada.
- Fondo extendido en dos pantallas y los mismos 13 iconos que muestra Explorer.
- Un programa WPF con progreso en la barra de tareas funciona.
- Acople a la mitad izquierda y derecha, maximizar, restaurar y minimizar.
- La disposición de iconos guardada en el registro no cambia.
- Un icono movido conserva su sitio tras un cierre forzado.
- Abrir un acceso directo a una carpeta, Este equipo y la papelera muestra las ventanas de `shellite-files.exe`.
- Mover una ventana a la otra pantalla y de vuelta.
- Otro programa abre una carpeta y una unidad, y aparece `shellite-files.exe`. Después, la asociación queda como estaba.

La lista de programas de inicio coincide con lo que Windows lanzó en el último inicio de sesión.

## Comprobado en la sesión real

`prueba-sin-explorer\probar.ps1` cierra Explorer durante unos minutos, deja a Smooth solo y lo devuelve. No cambia el inicio de sesión.

- Explorer vuelve en uno o dos segundos, con el Smooth instalado.
- Otro programa abre una carpeta, «Mostrar en carpeta» selecciona el archivo en 0,2 s y `explorer.exe /select` acaba en `shellite-files.exe` en unos 2 s, sin que quede ningún Explorer.
- Ajustes y Microsoft Store abren en 2 s.
- `Win+D`, `Win+X`, `Win+Tab`, `Win+P` y los avisos de otros programas.
- Fondo de pantalla e iconos.
- rustyfiles 1.3.4 portátil como gestor de carpetas: primera ventana en 0,7 s, las siguientes en menos de 0,1 s, «Mostrar en carpeta» en 0,2 s, `Win+E` y papelera. Ocupa 78 MB con una ventana y 74 MB en segundo plano, frente a unos 13 MB por ventana de `shellite-files.exe`.

Smooth escribe sus colores en `themes\Shellite\theme.toml` de rustyfiles si esa carpeta existe. rustyfiles los toma al arrancar.
La copia portátil crea la clase `rustyfiles.Archive` en el registro del usuario y no toca nada más de lo comprobado: carpetas e inicio con Windows.

Explorer puede quedarse colgado al cerrarse si llevaba pocos minutos abierto. En ese caso, el script lo termina.

En la sesión real, con el valor `Shell` puesto y Explorer cerrado a mano: arranque con `--sign-in`, vuelta a Explorer en 1 s al salir, apagado automático tras dos fallos en 2 s y rescate de la tarea en 31 s.

## Sin comprobar

- Mayús al iniciar sesión.

- Juegos, en especial los que llevan antitrampas.
- Inicio de sesión directo con Smooth, sin que Explorer haya arrancado antes.
- Uso durante horas y suspensión del equipo.
- Uso con dos pantallas a la vez en la sesión real.
- Ferry, el envío de archivos de rustyfiles entre ordenadores.

## Pendiente

- Ajustes de fondo distintos de «Rellenar» y «Extender».
- El Panel de control y otras carpetas que no están en un disco siguen en Explorer.
- Barras de otros programas que piden espacio en la pantalla (AppBar).
- Programas de inicio de la Tienda y entradas `RunOnce` del equipo.
- Copiar al empezar la disposición de iconos que tenía Explorer.
- Escritorios virtuales en `Win+Tab`: solo muestra las ventanas abiertas.

## Medición

`sandbox/smooth-shell.wsb` compara ambos casos en Windows Sandbox y guarda el resultado en `sandbox/resultado`.
