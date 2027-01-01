# Ajustes de Windows dentro de Shellite

Abrir la aplicación Ajustes despierta `ShellAppRuntime` y, con él, Inicio y Búsqueda de Windows: unos 200 MB. Lo cotidiano se hace en páginas propias, dentro de los ajustes de Shellite. Cada página conserva un botón que abre la de Windows, menos las de Pantalla y Acoplar ventanas, que no lo necesitan.

Reglas:

- Primero, interfaces documentadas en Microsoft Learn. Una sin documentar solo se usa si se sabe cómo la usa Windows, si lo que devuelve tiene sentido, si lo escrito se vuelve a leer y si todo queda como estaba cuando algo no cuadra. El código lo dice donde ocurre. Si no se cumple, queda el enlace a Windows.
- Nada se lee hasta que se abre la página. Al cerrarla se sueltan los datos y terminan los hilos y las búsquedas.
- El disco, la red y los dispositivos se consultan fuera del hilo de la interfaz.
- Un cambio de pantalla vuelve atrás solo si no se confirma en 15 segundos.

## Enlaces que tienen página propia

El orden es el de implementación. «Administrador» indica si la interfaz documentada lo exige para un usuario normal.

| Enlace | Dónde estaba | Interfaz documentada | Administrador | ¿Merece la pena? |
| --- | --- | --- | --- | --- |
| `ms-settings:sound` | Búsqueda | `IMMDeviceEnumerator`, `IAudioEndpointVolume`, `IAudioSessionManager2`, `ISimpleAudioVolume` | No | Sí. El dispositivo predeterminado, salida o micrófono, se elige con `IPolicyConfig`, sin documentar |
| `ms-settings:network`, `network-wifi` | Búsqueda, panel rápido | Native Wifi (`WlanGetAvailableNetworkList`, `WlanConnect`, `WlanGetProfileList`, `WlanDeleteProfile`), `Windows.Devices.Radios`, `GetAdaptersAddresses` | No para las redes propias. Un perfil de todos los usuarios puede denegarlo | Sí. La IP fija, el proxy y la VPN quedan en Windows |
| `ms-settings:bluetooth` | Búsqueda, panel rápido | `Windows.Devices.Enumeration` (`DeviceWatcher`, `DeviceInformationCustomPairing`, `UnpairAsync`), `Windows.Devices.Radios`, `KSPROPERTY_ONESHOT_RECONNECT` y `KSPROPERTY_ONESHOT_DISCONNECT` | No | Sí. Conectar y desconectar solo está documentado para dispositivos de sonido |
| `ms-settings:display`, `nightlight` | Búsqueda, panel rápido | `QueryDisplayConfig`, `SetDisplayConfig`, `EnumDisplaySettingsEx`, `ColorProfileSetDisplayDefaultAssociation`. Sin documentar: la escala, la luz nocturna y las tres costumbres con varias pantallas | No | Sí |
| `ms-settings:powersleep` | Búsqueda, panel rápido | `PowerEnumerate`, `PowerSetActiveScheme`, `PowerReadACValueIndex`, `PowerWriteACValueIndex` y sus equivalentes para batería | No, salvo directiva de empresa | Sí |
| `ms-settings:startupapps` | Búsqueda | Claves `Run` y carpeta Inicio del usuario | No para lo del usuario. Sí para lo de todos los usuarios | Sí, solo para lo del usuario |
| `ms-settings:appsfeatures` | Búsqueda, menú de una aplicación | Clave `Uninstall`, `PackageManager` | Lo pide cada desinstalador | Sí |
| `ms-settings:personalization-background` | Búsqueda, widgets | `IDesktopWallpaper` | No | Sí |
| `ms-settings:dateandtime` | Búsqueda | `EnumDynamicTimeZoneInformation`, `SetDynamicTimeZoneInformation` | No para la zona horaria. Sí para la hora (`SetLocalTime`) | Sí para la zona horaria |
| `ms-settings:mousetouchpad`, repetición del teclado | Búsqueda | `SystemParametersInfo` (`SPI_SETMOUSESPEED`, `SPI_SETMOUSE`, `SPI_SETTOUCHPADPARAMETERS`, `SPI_SETKEYBOARDSPEED`…) | No | Sí |
| `ms-settings:personalization-colors` | Búsqueda, página del fondo | Ninguna para escribir. Modo oscuro y transparencia: tres valores de `Themes\Personalize` y el aviso `ImmersiveColorSet`, como hace Ajustes | No | Sí, menos el color de énfasis |
| `ms-settings:lockscreen` | No tenía enlace | `LockScreen.SetImageFileAsync` | No | Sí, la imagen |
| `ms-settings:multitasking` | No tenía enlace | `SPI_SETWINARRANGING`, `SPI_SETDOCKMOVING`, `SPI_SETSNAPSIZING`, `SPI_SETDRAGFROMMAXIMIZE` | No | Sí, acoplar ventanas |
| `ms-settings:easeofaccess`, `easeofaccess-keyboard` | Panel rápido, búsqueda | `SystemParametersInfo` (`SPI_SETSTICKYKEYS`, `SPI_SETFILTERKEYS`, `SPI_SETHIGHCONTRAST`…). Lupa, Narrador y teclado en pantalla son programas | No | Sí |
| `ms-settings:about` | Inicio | `GetComputerNameExW`, `GlobalMemoryStatusEx`, `GetNativeSystemInfo` y valores del registro que solo se leen | No para leer. Sí para cambiar el nombre, que abre `SystemPropertiesComputerName.exe` | Sí |
| `ms-settings:` | Inicio, <kbd>Win</kbd>+<kbd>I</kbd>, tecla de ajustes | Las páginas anteriores | No | Sí. El último botón abre Ajustes de Windows |

## Enlaces que se quedan

| Enlace | Dónde | Por qué |
| --- | --- | --- |
| `ms-settings:personalization-colors` | Página Personalización | Solo el color de énfasis. Son varios valores sin documentar que han cambiado entre versiones, y a medias dejan mezclados dos colores |
| `ms-settings-connectabledevices:devicediscovery` | Panel rápido | El panel de Windows gestiona Miracast. Es un panel del sistema, no la aplicación Ajustes |
| `ms-settings:easeofaccess-display`, `easeofaccess-colorfilter` | Página Accesibilidad | El tamaño del texto y los filtros de color no tienen interfaz documentada para escribirlos |
| `ms-settings:privacy-notifications`, `privacy-location`, `privacy` | Inicio, ajustes, panel rápido, búsqueda | Un programa no puede concederse permisos a sí mismo. Windows exige que lo haga la persona en su página |
| `ms-settings:notifications` | Ajustes | No hay interfaz documentada para apagar los avisos de Windows |
| `ms-settings:defaultapps` | Búsqueda | Windows protege la elección con un código sin documentar. Microsoft pide abrir esta página |
| `ms-settings:appsfeatures-app?…` | Menú de una aplicación de la Tienda | Permisos, reparación y restablecimiento de un paquete no tienen interfaz completa |
| `ms-settings:storagesense` | Widgets, búsqueda | Limpiar el disco exige reglas propias para cada carpeta. Riesgo alto y uso raro |
| `ms-settings:windowsupdate`, `windowsdefender:` | Búsqueda | Pertenecen a Windows. La instalación pide administrador |
| `ms-settings:regionlanguage`, `printers`, `yourinfo` | Búsqueda | Uso raro |
| `ms-settings:` | Menú <kbd>Win</kbd>+<kbd>X</kbd> | Es la salida explícita hacia Windows |

## Límites de las páginas propias

- **Sonido.** El micrófono predeterminado se elige con la misma interfaz sin documentar que la salida. Si Windows no lo acepta, la página lo dice.
- **Ratón y teclado.** Cada valor se lee otra vez después de escribirlo y, si no quedó, vuelve el anterior. El panel táctil solo aparece si Windows dice que hay uno de precisión. Los gestos de tres y cuatro dedos siguen en Windows. Tampoco está mover con la rueda las ventanas inactivas: la documentación no aclara sus valores.
- **Personalización.** El modo oscuro y la transparencia se escriben en el registro, se releen y se avisa a las ventanas. Algunas aplicaciones no cambian hasta que se abren de nuevo. La pantalla de bloqueo acepta JPG, PNG y BMP. Con una presentación o las imágenes del día, Windows no dice cuál se ve. Poner una imagen propia acaba con ellas y solo Windows puede volver a activarlas, así que se pregunta antes. Para saberlo se leen también `RotatingLockScreenEnabled` y `SlideshowEnabled`, sin documentar; solo sirven para preguntar. Después de cambiarla se vuelve a leer la imagen, y si no es esa, la página dice que Windows no lo permitió.
- **Acoplar ventanas.** Sin Explorer puedes elegir si acopla Shellite, si lo hace Windows o si prefieres desactivarlo. «Al arrastrar a un borde» también se aplica a Shellite. Las sugerencias y los diseños de Windows no tienen interfaz documentada.
- **Accesibilidad.** El contraste alto y las teclas especiales, de filtro, de alternancia y de mouse solo cambian a petición, y se pregunta antes de encender o apagar cada una. Nada se apaga por abrir la página.
  - **Teclas de filtro.** La pregunta dice cuánto habrá que mantener cada tecla, con los tiempos que guarda Windows. Estos tiempos no se cambian desde Shellite.
  - **Teclas especiales.** Shellite deja pasar a Windows <kbd>Alt</kbd>+<kbd>Tab</kbd>, <kbd>Ctrl</kbd>+<kbd>Esc</kbd> y las demás combinaciones pulsadas una tecla tras otra. <kbd>Win</kbd> abre Inicio al soltarla y Shellite envía entonces una tecla propia, así que no se asegura que <kbd>Win</kbd> y después <kbd>E</kbd> funcione. La página no lo promete.
- **Acerca de este equipo.** Solo lee. «Copiar» no incluye números de serie ni identificadores.
- **Pantalla.** Resolución, frecuencia, orientación, lugar, pantalla principal, extender, duplicar, usar solo una y HDR pasan por la prueba de 15 segundos. La escala y el perfil de color se aplican al momento, porque no pueden dejar la pantalla sin imagen: Windows limita la escala a lo que cabe.
  - **Sesión bloqueada.** Con la sesión bloqueada, con <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>Supr</kbd> o con un aviso de administrador, Windows no deja cambiar la pantalla a nadie. La vuelta atrás espera y se hace, como mucho, un segundo después de volver al escritorio. Hasta entonces, una pantalla sin imagen sigue sin ella.
  - **HDR y desenchufar.** Si el monitor se desenchufa durante la prueba de HDR, vuelve a su estado anterior cuando se enchufa otra vez en la misma conexión. En otra conexión, Windows lo trata como otro monitor. Lo que se elija después en Windows se respeta: si HDR ya está como antes, no se envía nada, y si el monitor lo rechazó y Shellite se cerró, no se vuelve a intentar.
  - **Escala.** `DisplayConfigGetDeviceInfo` y `DisplayConfigSetDeviceInfo` con los tipos -3 y -4, que usa Ajustes y no están documentados. Si Windows no responde algo con sentido, esa fila abre Windows.
  - **Luz nocturna.** Se escriben los mismos dos valores del registro que escribe Ajustes. Solo se tocan si al componerlos de nuevo salen los mismos bytes y nadie los ha cambiado entretanto. Quien colorea la pantalla es `Windows.Shell.BlueLightReduction.dll`, que vive en Explorer o en `ShellAppRuntime`. Si ningún proceso la tiene cargada, escribir no serviría de nada, así que la página lo dice y deja ahí el botón de Windows. La intensidad no se puede cambiar todavía.
  - **Varias pantallas.** Las tres casillas usan códigos de `SystemParametersInfo` que no están en `winuser.h`. Si este Windows no los conoce, no aparecen.
  - **Extender.** Devuelve cada pantalla al lugar que Windows recuerda de la última vez. Windows lo apunta al momento, así que, si Shellite muere durante esa prueba, las pantallas se quedan extendidas.
  - **Duplicar.** Copia la principal en todas las demás. Con tres pantallas no se puede duplicar solo una pareja. Tampoco entre tarjetas gráficas distintas.
- **Energía.** Los tiempos se guardan en el plan activo. Cada plan tiene los suyos. El modo de energía usa las mismas funciones que ya usaba el panel rápido, que Microsoft no documenta.
- **Programas de inicio.** Windows guarda qué está apagado en `StartupApproved`, un formato sin documentar que Shellite solo lee. Por eso, al apagar una entrada propia, su valor de `Run` o su acceso directo pasa entero a la carpeta `startup` de los datos de Shellite. El Administrador de tareas deja de mostrarla hasta que se vuelve a encender. Al desinstalar Shellite, todo vuelve a su sitio. Borrar a mano esa carpeta pierde lo que esté apagado.
- **Aplicaciones.** La lista usa los desinstaladores de Windows, los paquetes de la Tienda que se pueden quitar y los juegos de Steam.
- **Fondo.** La posición y el color de fondo solo aparecen con el escritorio de Explorer. El escritorio de Shellite siempre llena la pantalla.
- **Fecha y hora.** Poner el reloj en hora pide administrador y abre `timedate.cpl`. La hora y la zona automáticas siguen en Windows, que puede deshacer una zona elegida a mano.

## Qué hay que probar de verdad

Las pruebas automáticas no cambian este ordenador. Las escrituras se prueban con dobles, con un registro temporal o con carpetas temporales. Esto queda para una persona:

1. **Sonido.** Elegir otro micrófono predeterminado y comprobarlo en Ajustes. Cambiar la salida, el volumen general, el de un programa y el del micrófono. Silenciar y volver a oír. Abrir la ventana clásica.
2. **Red.** Conectar a una red con contraseña, salir y olvidarla. Intentar olvidar una red que fijó un administrador: debe avisar de que Windows no lo permite.
3. **Bluetooth.** Emparejar unos auriculares, un teclado con número y un teléfono que compare números. Desconectar, conectar y quitar.
4. **Pantalla.** Nada de esto se ha aplicado en una pantalla real. Windows ha aceptado cada cambio de la lista con `SDC_VALIDATE`, que pregunta sin cambiar nada. Falta:
   - Girar una pantalla a las cuatro orientaciones y dejar que vuelva sola.
   - Arrastrar la pantalla 2 en el mapa al otro lado y de vuelta: debe conservar su altura. Escribir un lugar exacto, como `2560, -197`.
   - Cambiar la escala de cada pantalla y comprobar que Ajustes de Windows muestra la misma.
   - Duplicar, usar solo cada una de las pantallas y volver a extender: la segunda debe volver a su altura. Terminar `shellite.exe` mientras solo una está encendida: la otra debe volver.
   - Identificar y detectar.
   - Encender y apagar HDR, dejar pasar los 15 segundos, y terminar `shellite.exe` durante la prueba.
   - Cambiar la frecuencia, bloquear la sesión antes de los 15 segundos, esperar 20 y desbloquear: debe volver en un segundo. Repetir con <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>Supr</kbd>, con un aviso de administrador abierto y con «usar solo una».
   - Lo mismo, pero con `shellite.exe` terminado mientras la sesión está bloqueada. Para eso, programar antes `taskkill` desde otra sesión o con un temporizador. `recovery.log` debe decir `display-waiting` y después `display-restored`.
   - Encender HDR, desenchufar ese monitor durante la prueba y volver a enchufarlo: HDR debe apagarse solo, sin ningún aviso de reiniciar.
   - Cambiar la escala: los ajustes deben seguir abiertos en la misma página y a la misma altura.
   - Elegir un perfil de color y comprobarlo en Administración del color.
   - Cambiar las tres casillas y comprobarlas en Ajustes.
   - Encender y apagar la luz nocturna, y cambiar el horario, con Explorer y sin él. La pantalla debe cambiar de color y Ajustes debe mostrar lo mismo. Cerrar sesión y comprobar que sigue igual.
   - Además, lo de antes: cambiar resolución y frecuencia, y conservar el cambio. Cambiar otra vez y esperar 15 segundos: debe volver sola. Cerrar Shellite durante la espera: también debe volver. Con dos pantallas, cambiar el lado y la principal, y desenchufar una durante la espera. Terminar `shellite.exe` desde el Administrador de tareas durante la espera, con Explorer y sin él: la pantalla debe volver enseguida y `recovery.log` debe decir `display-restored`. Con Explorer hay dos procesos `shellite.exe`: hay que terminar el que dibuja la barra, no el guardián.
5. **Energía.** Poner la pantalla a 1 minuto y comprobar que se apaga. Repetir con batería en un portátil. Cambiar de plan y ver que cambian los tiempos.
6. **Programas de inicio.** Apagar uno del registro y otro de la carpeta Inicio, cerrar sesión y comprobar que no arrancan. Encenderlos y repetir. Desinstalar Shellite con uno apagado: debe volver.
7. **Aplicaciones.** Quitar una aplicación de la Tienda, una clásica y un juego de Steam. Cancelar un desinstalador a medias.
8. **Fondo.** Elegir una imagen de la lista y un archivo, quitar la imagen, y cambiar posición y color con Explorer. Repetir la imagen sin Explorer.
9. **Fecha y hora.** Cambiar la zona y volver. Apagar y encender el horario de verano.
10. **Ratón y teclado.** Cambiar velocidad, botón principal, doble clic, rueda y repetición de teclas, y volver. Cerrar sesión: debe seguir igual. En un portátil, probar todas las opciones del panel táctil; este ordenador no tiene.
11. **Personalización.** Cambiar Windows y las aplicaciones entre claro y oscuro, con Explorer y sin él. Apagar la transparencia. Poner una imagen de bloqueo, una que esté en una carpeta con acentos, y bloquear. Con Contenido destacado activo debe preguntar antes, y el botón de debajo debe abrir la página de Windows.
    Con una imagen fija, abrir el selector y activar una presentación en Windows antes de aceptar el archivo. Al responder «No» debe conservarse la presentación. Al responder «Sí» debe quedar la imagen elegida. Comprobar que, mientras se verifica una imagen grande, los cambios de ratón y accesibilidad siguen respondiendo.
12. **Acoplar ventanas.** Apagar cada opción y arrastrar una ventana al borde, con Explorer y sin él.
13. **Accesibilidad.** Encender y apagar el contraste alto: debe volver el tema anterior. Lo mismo con cada ayuda de teclado. Abrir Lupa, Narrador y teclado en pantalla. Con las teclas especiales, pulsar y soltar una tecla tras otra: <kbd>Win</kbd> sola, <kbd>Win</kbd> y <kbd>E</kbd>, <kbd>Alt</kbd> y <kbd>Tab</kbd>, <kbd>Ctrl</kbd> y <kbd>Esc</kbd>, con Explorer y sin él.
14. **Acerca de este equipo.** Comparar con Ajustes y abrir el cambio de nombre sin aceptarlo.
15. **Búsqueda.** Buscar «oscuro», «ratón» y «bloqueo» en Inicio y en el campo de Ajustes: ambos deben llevar a la página propia.
16. **Búsqueda y widgets de Windows.** Desactivarlos en Windows → Aplicaciones. Si Windows rechaza uno, el aviso debe decir cuál. Volver a Explorer y cancelar el permiso: Explorer debe volver y el aviso no debe decir que falló.
17. **Sin Explorer.** Abrir todas las páginas y comprobar en el Administrador de tareas que `ShellAppRuntime` no aparece.

## Inventario de lo que falta

Estado a 1 de enero de 2027. Es un plan. Las líneas 1 a 7 ya están hechas y se han quitado, igual que pantalla de bloqueo, multitarea y escritura; del resto, nada. Las interfaces se han buscado en el SDK 26100 y en lo que ya usa Shellite, pero ninguna se ha probado para esto. Tamaño: S, hasta un día; M, unos días; L, más de una semana.

### Lo que todavía abre Windows y conviene sustituir

| Orden | Qué y dónde está hoy | Qué haría falta | Interfaz | Riesgo | Tamaño |
| --- | --- | --- | --- | --- | --- |
| 8 | `ms-settings:regionlanguage` | Teclados, formato de fechas y números, e idiomas preferidos | Documentada: `InstallLayoutOrTip`, `ITfInputProcessorProfileMgr`, `SetLocaleInfoW`, `GlobalizationPreferences`. Instalar un idioma de Windows pide administrador y descarga | Medio: quitar el último teclado deja sin escribir | M |
| 9 | `ms-settings:printers` | Lista, predeterminada, cola, quitar y añadir una de red | Documentada: `EnumPrintersW`, `SetDefaultPrinterW`, `AddPrinterConnection2W`. Instalar un controlador puede pedir administrador | Medio | M |
| 10 | `ms-settings:startupapps` (página Al iniciar, dos botones) | Programas de todos los usuarios y de la Tienda | `StartupApproved`, sin documentar, o escribir en `HKLM` como administrador. `StartupTask` solo sirve a cada aplicación para sí misma | Medio | M |
| 11 | `ms-settings:notifications` (ajustes) | Apagar los avisos de Windows en general y por aplicación, y no molestar | Sin documentar: valores en `Notifications\Settings`. «No molestar» no tiene uno fiable | Medio | M |
| 12 | `timedate.cpl` y el botón de la página Fecha y hora | Poner la hora, hora automática y zona automática | `SetLocalTime` está documentada y pide administrador. Lo automático son dos servicios de Windows, también con administrador | Medio: una hora errónea rompe los certificados | M |
| 13 | Botón de la página Red | IP y DNS fijos, proxy, VPN, punto de acceso y uso medido | Documentada: IP Helper (administrador), `InternetSetOptionW`, RAS, `NetworkOperatorTetheringManager` | Alto: puede dejar sin red. Necesita la misma prueba de 15 segundos | L |
| 14 | `ms-settings:storagesense` (widgets y búsqueda) | Espacio por unidad y por carpeta, papelera y temporales | El espacio y la papelera están documentados. También los limpiadores (`IEmptyVolumeCache`). El sensor de almacenamiento no | Alto en lo que borra | L. Solo ver el espacio, S |
| 15 | `ms-settings:` («Más en Windows») y el botón de cada página | Quitarlos cuando no lleven a nada que falte | Ninguna | Ninguno | S |

Los botones superiores de Sonido, Bluetooth, Energía, Aplicaciones y Fondo desaparecen cuando se cubra lo que les falta: volumen por canal y sonido espacial; recibir archivos y dispositivos de Miracast; botones de encendido y tapa (documentado, S); mover y modificar aplicaciones; presentación de imágenes (documentado, `IDesktopWallpaper::SetSlideshow`, S).

### Páginas de Windows que no tienen enlace ni página

| Página | Qué haría falta | Interfaz | Riesgo | Tamaño | Propuesta |
| --- | --- | --- | --- | --- | --- |
| Gráficos | Elegir tarjeta por programa | Valor del registro `UserGpuPreferences`, sin documentar | Bajo | S | Sí |
| Resolución dinámica, frecuencia variable | Dos interruptores en Pantalla | Sin documentar | Medio | M | Después |
| Fuentes | Ver, instalar y quitar | Documentada: `AddFontResourceW`, DirectWrite | Bajo | M | Baja prioridad |
| Juegos | Modo de juego y capturas | Valores del registro sin documentar | Bajo | S | Baja prioridad |
| Concentración | Sesiones | `FocusSessionManager` está documentada, pero con acceso limitado | Medio | S | Baja prioridad |
| Reproducción automática | Qué hacer al conectar una unidad | Valores del registro, documentados en parte | Bajo | S | Baja prioridad |
| Características opcionales, programadores, escritorio remoto | Listas e interruptores | DISM y WMI, documentadas. Piden administrador | Medio | M | Uso raro: al final o nunca |

### Lo que no se puede o no conviene sustituir

| Enlace o página | Motivo |
| --- | --- |
| `ms-settings:windowsupdate` | Hay interfaz para buscar e instalar (`wuapi`), pero pide administrador y las versiones nuevas de Windows van por otro servicio sin documentar. Un fallo deja el equipo sin parches o a medias. Como mucho, mostrar el estado |
| `windowsdefender:` | La protección contra alteraciones impide que otros programas lo cambien, y es bueno que sea así |
| `ms-settings:yourinfo`, opciones de inicio de sesión, familia, trabajo | Cuenta de Microsoft, PIN y huella solo se gestionan desde Windows. Otro programa no debe pedir esas contraseñas |
| `ms-settings:privacy`, `privacy-location`, `privacy-notifications` | Son permisos que Shellite pediría para sí. Windows exige que los dé la persona en su página. Escribirlos en el registro sería saltarse esa decisión |
| `ms-settings:defaultapps` | Windows firma cada elección con un código sin documentar para que ningún programa la cambie por su cuenta |
| `ms-settings:appsfeatures-app?…` | Permisos, reparación y restablecimiento de una aplicación de la Tienda. Los permisos tienen el mismo motivo que la privacidad |
| `ms-settings-connectabledevices:devicediscovery` | No es Ajustes, es un panel del sistema. No hay interfaz pública para enviar todo el escritorio por Miracast |
| Activación, recuperación, cifrado del dispositivo | Uso raro, administrador y daño grave si algo sale mal |

Con las líneas 1 a 7 desaparecen los motivos diarios para abrir Ajustes. Las líneas 8 a 12 cubren casi todo lo demás. La 13 y la 14 merecen un encargo propio.

## Medidas de la página Pantalla

Base `2965839b`. Compilaciones `release`, mismo ordenador con dos pantallas, 1 de enero de 2027, con otros trabajos en marcha (entre el 20 y el 100 % de uso).

| | Base | Nueva |
| --- | --- | --- |
| Leer la página, medianas de tres series de 9 | 24,0, 31,9 y 27,5 ms | 36,3, 28,0 y 28,4 ms |
| Reposo, serie 1, millones de ciclos en 12 s | 128,0 | 115,8 |
| Reposo, serie 2, orden inverso | 101,0 | 83,7 |
| Memoria privada, series 1 y 2 | 24,39 y 23,71 MiB | 24,26 y 24,24 MiB |
| Ejecutable | 6 743 552 bytes | 6 840 832 bytes (+1,4 %) |

Reposo: 5 rondas por serie, medianas de `measure_shell`. En la serie 2 nadie leyó ni escribió. En la serie 1 las dos versiones leyeron unos 130 kB, sobre todo cuando Windows escribió en su lista de avisos. El reposo y el ejecutable se midieron antes de acelerar la lectura de la página, que no interviene en reposo. Sin medir: el tiempo hasta ver la página, el consumo mientras se arrastra una pantalla y una traza de disco de Windows.

## Medidas de las páginas de ratón, acoplar, accesibilidad y equipo

Base `3744069f`. Compilaciones `release`, mismo ordenador, 1 de enero de 2027, con otras compilaciones en marcha. Reposo con `measure_shell`, medianas. La segunda serie invierte el orden.

| | Base, serie 1 (3 rondas) | Nueva, serie 1 | Base, serie 2 (6 rondas) | Nueva, serie 2 |
| --- | --- | --- | --- | --- |
| Millones de ciclos en 12 s | 91,6 | 90,7 | 95,3 | 85,7 |
| CPU (pasos de 16 ms) | 15,6 ms | 125,0 ms | 46,9 ms | 31,2 ms |
| Memoria privada | 25,48 MiB | 25,24 MiB | 25,51 MiB | 26,26 MiB |
| Rondas con lecturas | 0 de 3 | 1 de 3 | 1 de 6 | 2 de 6 |

Las medianas de lecturas y escrituras son 0. En la serie 1, una ronda de la versión nueva volvió a leer dos veces la lista de aplicaciones (48 lecturas, 1185 millones de ciclos). Ese código no ha cambiado y no se repitió en las otras ocho rondas, pero no se ha averiguado qué lo despertó. En la serie 2, las lecturas son del hilo de avisos o coinciden en tamaño con las suyas, en las dos versiones.

El ejecutable pasa de 6 988 288 a 7 070 208 bytes (+1,2 %). Lectura de cada página, mediana de 9: fondo, con el modo oscuro y la pantalla de bloqueo, 1,3 ms; equipo, 0,1 ms; ratón, acoplar y accesibilidad, menos de 0,1 ms. Sin medir: el tiempo hasta ver la página, el consumo con ella abierta y una traza de disco de Windows.

## Medidas de las primeras páginas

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
