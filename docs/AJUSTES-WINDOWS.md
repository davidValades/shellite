# Ajustes de Windows dentro de Shellite

Abrir la aplicación Ajustes despierta `ShellAppRuntime` y, con él, Inicio y Búsqueda de Windows: unos 200 MB. Lo cotidiano se hace en páginas propias, dentro de los ajustes de Shellite. Cada página conserva un botón que abre la de Windows.

Reglas:

- Solo interfaces documentadas en Microsoft Learn. Si una función no la tiene, o si habría que escribir a ciegas en el registro, queda el enlace a Windows.
- Nada se lee hasta que se abre la página. Al cerrarla se sueltan los datos y terminan los hilos y las búsquedas.
- El disco, la red y los dispositivos se consultan fuera del hilo de la interfaz.
- Un cambio de pantalla vuelve atrás solo si no se confirma en 15 segundos.

## Enlaces que tienen página propia

El orden es el de implementación. «Administrador» indica si la interfaz documentada lo exige para un usuario normal.

| Enlace | Dónde estaba | Interfaz documentada | Administrador | ¿Merece la pena? |
| --- | --- | --- | --- | --- |
| `ms-settings:sound` | Búsqueda | `IMMDeviceEnumerator`, `IAudioEndpointVolume`, `IAudioSessionManager2`, `ISimpleAudioVolume` | No | Sí. Elegir el micrófono predeterminado no tiene interfaz documentada |
| `ms-settings:network`, `network-wifi` | Búsqueda, panel rápido | Native Wifi (`WlanGetAvailableNetworkList`, `WlanConnect`, `WlanGetProfileList`, `WlanDeleteProfile`), `Windows.Devices.Radios`, `GetAdaptersAddresses` | No para las redes propias. Un perfil de todos los usuarios puede denegarlo | Sí. La IP fija, el proxy y la VPN quedan en Windows |
| `ms-settings:bluetooth` | Búsqueda, panel rápido | `Windows.Devices.Enumeration` (`DeviceWatcher`, `DeviceInformationCustomPairing`, `UnpairAsync`), `Windows.Devices.Radios`, `KSPROPERTY_ONESHOT_RECONNECT` y `KSPROPERTY_ONESHOT_DISCONNECT` | No | Sí. Conectar y desconectar solo está documentado para dispositivos de sonido |
| `ms-settings:display` | Búsqueda | `QueryDisplayConfig`, `SetDisplayConfig`, `EnumDisplaySettingsEx` | No | Sí para resolución, frecuencia y disposición. No para la escala |
| `ms-settings:powersleep` | Búsqueda, panel rápido | `PowerEnumerate`, `PowerSetActiveScheme`, `PowerReadACValueIndex`, `PowerWriteACValueIndex` y sus equivalentes para batería | No, salvo directiva de empresa | Sí |
| `ms-settings:startupapps` | Búsqueda | Claves `Run` y carpeta Inicio del usuario | No para lo del usuario. Sí para lo de todos los usuarios | Sí, solo para lo del usuario |
| `ms-settings:appsfeatures` | Búsqueda, menú de una aplicación | Clave `Uninstall`, `PackageManager` | Lo pide cada desinstalador | Sí |
| `ms-settings:personalization-background` | Búsqueda, widgets | `IDesktopWallpaper` | No | Sí |
| `ms-settings:dateandtime` | Búsqueda | `EnumDynamicTimeZoneInformation`, `SetDynamicTimeZoneInformation` | No para la zona horaria. Sí para la hora (`SetLocalTime`) | Sí para la zona horaria |
| `ms-settings:` | Inicio, <kbd>Win</kbd>+<kbd>I</kbd>, tecla de ajustes | Las páginas anteriores | No | Sí. El último botón abre Ajustes de Windows |

## Enlaces que se quedan

| Enlace | Dónde | Por qué |
| --- | --- | --- |
| `ms-settings:nightlight` | Panel rápido, búsqueda | No hay interfaz documentada. Su estado es un bloque binario del registro sin especificar |
| `ms-settings:personalization-colors` | Búsqueda | No hay interfaz documentada para fijar el color de énfasis ni el modo oscuro de Windows. `UISettings` solo los lee. Los colores de Shellite ya tienen su página |
| `ms-settings-connectabledevices:devicediscovery` | Panel rápido | El panel de Windows gestiona Miracast. Es un panel del sistema, no la aplicación Ajustes |
| `ms-settings:easeofaccess`, `easeofaccess-keyboard`, `mousetouchpad` | Panel rápido, búsqueda | `SystemParametersInfo` cubre una parte, pero no estaban en el encargo y se usan poco |
| `ms-settings:privacy-notifications`, `privacy-location`, `privacy` | Inicio, ajustes, panel rápido, búsqueda | Un programa no puede concederse permisos a sí mismo. Windows exige que lo haga la persona en su página |
| `ms-settings:notifications` | Ajustes | No hay interfaz documentada para apagar los avisos de Windows |
| `ms-settings:defaultapps` | Búsqueda | Windows protege la elección con un código sin documentar. Microsoft pide abrir esta página |
| `ms-settings:appsfeatures-app?…` | Menú de una aplicación de la Tienda | Permisos, reparación y restablecimiento de un paquete no tienen interfaz completa |
| `ms-settings:storagesense` | Widgets, búsqueda | Limpiar el disco exige reglas propias para cada carpeta. Riesgo alto y uso raro |
| `ms-settings:windowsupdate`, `windowsdefender:` | Búsqueda | Pertenecen a Windows. La instalación pide administrador |
| `ms-settings:regionlanguage`, `printers`, `yourinfo`, `about`, `taskbar` | Búsqueda, Inicio | Uso raro. La barra de Windows no se ve con Shellite |
| `ms-settings:` | Menú <kbd>Win</kbd>+<kbd>X</kbd> | Es la salida explícita hacia Windows |

## Límites de las páginas propias

- **Sonido.** El micrófono predeterminado se elige en la ventana clásica `mmsys.cpl`.
- **Pantalla.** La escala y la luz nocturna abren Windows. Las pantallas giradas o duplicadas se muestran, pero solo Windows cambia su resolución.
- **Energía.** Los tiempos se guardan en el plan activo. Cada plan tiene los suyos. El modo de energía usa las mismas funciones que ya usaba el panel rápido, que Microsoft no documenta.
- **Programas de inicio.** Windows guarda qué está apagado en `StartupApproved`, un formato sin documentar que Shellite solo lee. Por eso, al apagar una entrada propia, su valor de `Run` o su acceso directo pasa entero a la carpeta `startup` de los datos de Shellite. El Administrador de tareas deja de mostrarla hasta que se vuelve a encender. Al desinstalar Shellite, todo vuelve a su sitio. Borrar a mano esa carpeta pierde lo que esté apagado.
- **Aplicaciones.** La lista usa los desinstaladores de Windows, los paquetes de la Tienda que se pueden quitar y los juegos de Steam.
- **Fondo.** La posición y el color de fondo solo aparecen con el escritorio de Explorer. El escritorio de Shellite siempre llena la pantalla.
- **Fecha y hora.** Poner el reloj en hora pide administrador y abre `timedate.cpl`. La hora y la zona automáticas siguen en Windows, que puede deshacer una zona elegida a mano.

## Qué hay que probar de verdad

Las pruebas automáticas no cambian este ordenador. Las escrituras se prueban con dobles, con un registro temporal o con carpetas temporales. Esto queda para una persona:

1. **Sonido.** Cambiar la salida, el volumen general, el de un programa y el del micrófono. Silenciar y volver a oír. Abrir la ventana clásica.
2. **Red.** Conectar a una red con contraseña, salir y olvidarla. Intentar olvidar una red que fijó un administrador: debe avisar de que Windows no lo permite.
3. **Bluetooth.** Emparejar unos auriculares, un teclado con número y un teléfono que compare números. Desconectar, conectar y quitar.
4. **Pantalla.** Cambiar resolución y frecuencia, y conservar el cambio. Cambiar otra vez y esperar 15 segundos: debe volver sola. Cerrar Shellite durante la espera: también debe volver. Con dos pantallas, cambiar el lado y la principal, y desenchufar una durante la espera. Terminar `shellite.exe` desde el Administrador de tareas durante la espera, con Explorer y sin él: la pantalla debe volver enseguida y `recovery.log` debe decir `display-restored`. Con Explorer hay dos procesos `shellite.exe`: hay que terminar el que dibuja la barra, no el guardián.
5. **Energía.** Poner la pantalla a 1 minuto y comprobar que se apaga. Repetir con batería en un portátil. Cambiar de plan y ver que cambian los tiempos.
6. **Programas de inicio.** Apagar uno del registro y otro de la carpeta Inicio, cerrar sesión y comprobar que no arrancan. Encenderlos y repetir. Desinstalar Shellite con uno apagado: debe volver.
7. **Aplicaciones.** Quitar una aplicación de la Tienda, una clásica y un juego de Steam. Cancelar un desinstalador a medias.
8. **Fondo.** Elegir una imagen de la lista y un archivo, quitar la imagen, y cambiar posición y color con Explorer. Repetir la imagen sin Explorer.
9. **Fecha y hora.** Cambiar la zona y volver. Apagar y encender el horario de verano.
10. **Sin Explorer.** Abrir todas las páginas y comprobar en el Administrador de tareas que `ShellAppRuntime` no aparece.

## Medidas frente a la base

Base `034c74f1`. Compilaciones `release`, mismo ordenador, 1 de enero de 2027, con otros trabajos en marcha. Reposo con `measure_shell`: 12 segundos en un escritorio privado, 7 rondas por serie, medianas. La segunda serie invierte el orden.

| Reposo | Base, serie 1 | Nueva, serie 1 | Base, serie 2 | Nueva, serie 2 |
| --- | --- | --- | --- | --- |
| Millones de ciclos | 78,0 | 83,2 | 75,0 | 73,4 |
| CPU (pasos de 16 ms) | 31,2 ms | 46,9 ms | 15,6 ms | 31,2 ms |
| Memoria privada | 22,75 MiB | 21,81 MiB | 22,07 MiB | 22,80 MiB |
| Lecturas y escrituras | 0 | 0 | 0 | 0 |

La diferencia de ciclos cambia de signo entre series, así que no hay una regresión repetible. En una ronda de la serie 2 la versión nueva leyó 90 kB, porque Windows escribió en su lista de avisos en ese momento.

El ejecutable pasa de 5 650 432 a 5 936 640 bytes (+5,1 %).

Lectura de cada página fuera del hilo de la interfaz, mediana de 9 (`how_long_reading_takes`): hora 65,4 ms, aplicaciones 26,4 ms, red 6,2 ms; pantalla, energía, inicio y fondo, menos de 1 ms. Sonido y Bluetooth llegan por los hilos que ya existían y no se han medido.

Sin medir: el tiempo hasta ver una página abierta, el consumo con una página abierta, las ventanas del gestor de archivos (`files/` no cambia) y una traza de disco de Windows.
