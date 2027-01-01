# Paneles de Windows que siguen cargados

Con Shellite como escritorio siguen en marcha `ShellExperienceHost.exe`, `ShellHost.exe`, `WidgetBoard.exe` y `WidgetService.exe`. Esta página dice qué hace cada uno, qué cubre ya Shellite y qué se perdería sin ellos.

Se examinó Windows 11, compilación 26300, el 1 de enero de 2027, con Shellite en una sesión real y sin Explorer. Solo se leyeron los módulos cargados, las ventanas, los manifiestos, el registro y las cadenas de los archivos. No se cerró ni se cambió nada. Donde pone «deducido», el dato sale de esas lecturas y no de una prueba.

## Quién es quién

| Proceso | Quién lo inicia | Qué contiene |
|---|---|---|
| `ShellHost.exe` | `sihost.exe`, al iniciar sesión, con o sin Explorer | `ControlCenter.dll`: Configuración rápida, Transmitir y Proyectar. Registra sus propios atajos con `RegisterHotKey` |
| `ShellExperienceHost.exe` | Windows, como aplicación del sistema | `Windows.UI.ActionCenter.dll` (avisos y calendario), `DevicesFlowUI.dll` (buscar pantallas y dispositivos), `SharePickerUI.dll` (Compartir), `PenWorkspace.dll`, `VirtualTouchpadUI.dll`, `ImeStatusNotification.dll`, `InputDial.dll`, `NetworkUX.dll` |
| `WidgetBoard.exe`, `WidgetService.exe` | Windows, como servidores COM de sus paquetes | El panel de widgets de Windows y sus proveedores |

Los globos de volumen, brillo y modo avión no son de ninguno de los cuatro. Los dibuja `Windows.Internal.HardwareConfirmator.dll`, que solo se nombra en `twinui.dll`. Sin Explorer, `twinui.dll` está en `ShellAppRuntime.exe`.

## Función por función

| Función | Quién la sirve | ¿La tiene Shellite? | ¿Puede quitarse la pieza? |
|---|---|---|---|
| `Win+A` | `ShellHost` | Sí, ajustes rápidos | Sí. Si se desactiva «Tecla Windows» en Shellite, el atajo vuelve a Windows |
| `Win+N` | `ShellExperienceHost` dibuja el panel | Sí, avisos en el panel de inicio | Sí, con la misma salvedad y con los avisos activados en Shellite |
| `Ctrl+Win+V` | `ShellHost` | Sí, volumen por aplicación y salida | Sí |
| `Win+K`, transmitir la pantalla | `ShellHost` recibe el atajo; la búsqueda es de `DevicesFlowUI.dll` | No, [no hay vía limpia](#wink-transmitir-la-pantalla) | No, se pierde |
| `Win+P`, proyectar | Con Shellite, `DisplaySwitch.exe`, un programa aparte que se cierra solo | Sí, abre ese programa | Sí (deducido: trae su propia interfaz) |
| Aviso de volumen | `ShellAppRuntime` (deducido) | Sí, la píldora con las teclas de volumen | Sí para las teclas |
| Aviso de brillo | `ShellAppRuntime` (deducido) | No hay aviso. El nivel se cambia en ajustes rápidos | No afecta a estos cuatro procesos |
| Aviso de modo avión | `ShellAppRuntime` (deducido) | No. Wi-Fi y Bluetooth se apagan por separado. Windows no documenta ninguna API para leer o cambiar el modo avión | No afecta a estos cuatro procesos |
| Mensajes emergentes de programas | `ShellExperienceHost` los dibuja | Sí, la píldora y la lista | Sí, si los avisos de Shellite están activados |
| Reproducción automática | Servicio `ShellHWDetection` y `shell32.dll`; la pregunta es un aviso normal | En parte: avisa del dispositivo y permite quitarlo. No ejecuta la acción elegida en Windows | No depende de estos procesos, salvo para dibujar el aviso |
| Red nueva | `NetworkUX.dll` | Sí, desde este cambio, solo sin Explorer | Sí |
| `Win+Mayús+M` | `explorer.exe` | Sí, desde este cambio | No depende de estos procesos |
| Programa que no responde | El propio sistema de ventanas y el informe de errores | El monitor de Shellite lo indica al cerrar | No depende de estos procesos |
| Panel Compartir de las aplicaciones | `ShellExperienceHost` | No. La API pública abre ese mismo panel | No, se pierde |
| Selector de dispositivos (`DevicePicker`), por ejemplo al transmitir un vídeo | `ShellExperienceHost` (deducido) | No | No, se pierde |
| Lápiz, panel táctil virtual, Surface Dial, estado del teclado asiático | `ShellExperienceHost` | No | Solo si no se usan |
| Widgets de Windows (`Win+W`) | `WidgetBoard` y `WidgetService` | Tiene los suyos, con otro contenido | Sí, con una [directiva documentada](#widgets-de-windows) |

En resumen, sin `ShellHost` solo se pierde `Win+K`. Sin `ShellExperienceHost` se pierden además Compartir, el selector de dispositivos y las ayudas de lápiz y táctil. Windows no documenta ningún ajuste para impedir que arranquen, así que Shellite no lo intenta.

## `Win+K`: transmitir la pantalla

Shellite deja pasar el atajo y Windows abre su panel. No se ha sustituido porque ninguna API pública duplica el escritorio en una pantalla inalámbrica desde un programa como Shellite:

- [`Windows.Media.Casting`](https://learn.microsoft.com/uwp/api/windows.media.casting.castingconnection.requeststartcastingasync) envía un `CastingSource`, que es un vídeo, un sonido o una imagen de la propia aplicación. No envía el escritorio.
- [`ProjectionManager.StartProjectingAsync`](https://learn.microsoft.com/uwp/api/windows.ui.viewmanagement.projectionmanager.startprojectingasync) sí acepta una pantalla Miracast, pero mueve una vista de una aplicación UWP con `CoreWindow`. Shellite no tiene ninguna.
- `Windows.Devices.Enumeration` encuentra las pantallas, pero no las conecta. [`DevicePicker`](https://learn.microsoft.com/uwp/api/windows.devices.enumeration.devicepicker) abre un selector de Windows, así que tampoco evita la dependencia.
- `Windows.Media.Miracast` es para recibir, no para enviar.

Hacerlo con Wi-Fi Direct obligaría a escribir un emisor Miracast completo, con vídeo y protección de contenido. Una lista de pantallas que no se pueden conectar sería peor que el panel de Windows.

## Red nueva

Shellite ya escuchaba `NetworkStatusChanged`. Ahora mira si la red es otra que las vistas desde el arranque. Solo entonces pregunta a Windows cuándo la conoció, con [`INetwork::GetTimeCreatedAndConnected`](https://learn.microsoft.com/windows/win32/api/netlistmgr/nf-netlistmgr-inetwork-gettimecreatedandconnected). Si Windows la creó y se conectó a ella a la vez, es nueva y la píldora lo dice, junto con si es pública o privada. Un clic abre los ajustes de red de Windows, donde se cambia.

La red del arranque nunca se anuncia. No hay sondeo. Junto a Explorer no se avisa, para no repetir lo que diga Windows. El modo «No molestar» también lo calla.

## Widgets de Windows

Quitar el botón de la barra (`TaskbarDa`) no detiene los procesos: en el equipo examinado estaba quitado y los dos seguían en marcha.

La vía documentada es la directiva [`AllowNewsAndInterests`](https://learn.microsoft.com/windows/client-management/mdm/policy-csp-newsandinterests), que vale para Windows 11 Pro, Enterprise y Education desde la versión 21H2 y se aplica a todo el equipo:

- En `gpedit.msc`: **Configuración del equipo → Plantillas administrativas → Componentes de Windows → Widgets → Permitir widgets → Deshabilitada**.
- El valor equivalente es `AllowNewsAndInterests` = `0` (`REG_DWORD`) en `HKLM\SOFTWARE\Policies\Microsoft\Dsh`.

Pide administrador, porque está en `HKLM` y no existe por usuario. Para volver atrás se deja en «No configurada» o se borra el valor. La misma página recoge `DisableWidgetsBoard` y `DisableWidgetsOnLockScreen`, todavía marcadas para versiones preliminares. Microsoft documenta que la directiva impide usar los widgets, no que los procesos dejen de arrancar. Eso queda por comprobar tras reiniciar, y no se ha probado en este equipo.

Shellite podría ofrecerlo en Ajustes con estas condiciones: apagado por defecto, con el permiso de administrador de Windows en el momento de cambiarlo, avisando de que afecta a todas las cuentas, recordando si el valor lo puso Shellite para retirarlo al desinstalar y sin tocar uno puesto por la organización. No está hecho. Conviene comprobar antes en una máquina de prueba que los procesos desaparecen: son unos 4 MB, y sin esa comprobación el ajuste prometería algo que no se ha visto.
