> ⭐ Si te gusta la idea, una estrella ayuda muchísimo a que más gente lo descubra. ¡Gracias!

<p align="center"><img src="docs/images/logo.png" width="160" alt="El caparazón de un cangrejo sobre dos cristales azules"></p>
<h1 align="center">Shellite</h1>
<p align="center">Windows 11 sin Explorer. Escritorio, barra, Inicio y carpetas, en Rust.<br>Y Explorer siempre está a un paso.</p>
<p align="center"><a href="README.md">English</a> · <a href="#instalar">Instalar</a> · <a href="#medido">Medido</a> · <a href="#explorer-siempre-vuelve">Volver</a> · <a href="#gracias">Gracias</a></p>

<img src="docs/images/panels-es.jpg" width="100%" alt="Inicio, el panel principal, los ajustes rápidos y la barra de Shellite">

> **Esta página describe la 0.3.15, un experimento.** Lo que puedes descargar está en [Releases](https://github.com/davidValades/shellite/releases).
> De momento lo usa una sola persona a diario. Cuenta con algún fallo.
> Arranca junto a Explorer. Prescindir de Explorer es un ajuste, y viene apagado.
> Los programas aún no están firmados ([política de firma](docs/CODE-SIGNING.md), en inglés). Windows Defender ha parado uno mientras ocupaba el sitio de Explorer.

## Qué es

- **El escritorio.** Fondo, iconos, papelera, notificaciones que puedes contestar, programas de inicio y escritorios virtuales, sin `explorer.exe`. Mientras arrastras iconos, un cristal enseña dónde quedará cada uno o qué carpeta los recibe.
- **Colocar ventanas con la Gota.** En *Acoplar ventanas*, elige Shellite, Windows o desactiva el acoplamiento. Con Shellite, arrastra una ventana al borde superior y suéltala en una zona. Puedes elegir mitades, una división 60/40, tercios, una zona central ancha o cuartos.
- **La barra.** Islas flotantes en lugar de la barra de tareas: aplicaciones con vistas en vivo y sus documentos recientes, música, temporizadores, portapapeles, ajustes rápidos, búsqueda, unidades USB que se quitan con seguridad y limpieza de memoria.
- **Ajustes propios.** Pantallas, sonido, red, Bluetooth, ratón, teclado, panel táctil, energía, accesibilidad, pantalla de bloqueo y más, sin abrir la Configuración de Windows. Un cambio de pantalla que podría dejarte sin imagen vuelve atrás a los 15 segundos si no lo confirmas. Los ajustes funcionan también a caballo entre dos pantallas con escalas distintas. [Lo que sigue en Windows](#lo-que-sigue-en-windows).
- **Carpetas.** Un gestor de archivos pequeño, con pestañas, búsqueda y archivos ZIP que se abren como carpetas. Los archivos seleccionados que se tocan forman una sola pieza de cristal con tu color de énfasis. [Abrir y Guardar como](docs/MODO-SHELL.md#abrir-y-guardar-archivos) tienen el mismo aspecto.
- **Efectos de ventana.** Elige Halo, Bruma, Gota, Persiana, Vuelo o Embudo al abrir, minimizar y restaurar ventanas. Si la ventana ya está visible, el efecto pasa por detrás o se atenúa si está maximizada. El gestor de archivos se abre desde su icono. Los efectos están desactivados de forma predeterminada y se pausan en los juegos, con el ahorro de batería o si desactivas las animaciones de Windows.
- **Repositorios.** Todos tus proyectos Git en un sitio: lector de README, grafo de ramas, Fetch, Pull y Push, commits y diferencias en dos columnas.
- **Administrador de tareas.** Consulta las aplicaciones abiertas, busca procesos y sigue el último minuto de CPU, memoria, disco y red. Tiene su propio icono. Al arrastrar un borde, la lista se ajusta al momento y las cuatro gráficas pasan a dos filas si falta espacio.
- **Widgets en el escritorio.** Iconos opcionales de Correo, GitHub y Calendario que solo leen.

La [guía](docs/GUIA.md) explica con detalle los repositorios, el Administrador de tareas, los widgets y la barra.

Sin Explorer, estas teclas son de Shellite:

| Teclas | |
| --- | --- |
| `Win`+`I` | Ajustes de Shellite |
| `Win`+`Tab` | Tus escritorios con sus ventanas |
| `Win`+`Ctrl`+`D`, `←`, `→`, `F4` | Añadir, cambiar y cerrar escritorios |
| `Win`+`Z` | Abrir la Gota si Shellite se encarga del acoplamiento. Usa las flechas para elegir y `Intro` para colocar la ventana |
| `Win`+flechas | Mitades y cuartos de la pantalla, como al arrastrar a un borde o una esquina |
| `Win`+`.` | Emojis, caras y signos |
| `Win`+`Espacio` | Distribución del teclado |
| `Win`+`D`, `Win`+`M` | El escritorio |

## De cerca

![Archivos seleccionados como una sola pieza de cristal en el gestor de Shellite](docs/images/folders-es.png)

![La página de pantallas en los ajustes de Shellite](docs/images/settings-display-es.png)

![La lista de proyectos, con las ramas del elegido al lado](docs/images/repositories-es.png)

[Cómo se hicieron las imágenes](docs/images/README.md) (en inglés). Los nombres, archivos y cuentas que aparecen son inventados.

## Lo que sigue en Windows

Shellite no lo sustituye todo. Esto todavía abre la Configuración o un programa de Windows:

- **Windows Update, Seguridad de Windows**, tu cuenta de Microsoft, el PIN y la huella.
- **Permisos y aplicaciones predeterminadas.** Windows quiere que lo decidas en sus propias páginas.
- **Idiomas y región, impresoras, limpieza del disco** y los ajustes de notificaciones de Windows.
- **Partes de una página:** IP fija, proxy y VPN; el color de énfasis; tamaño del texto y filtros de color; gestos del panel táctil con tres o cuatro dedos; poner el reloj en hora; programas de inicio de todos los usuarios o de la Store.
- **Enviar la imagen a otra pantalla**, y la ventana para elegir una carpeta en otros programas.

La mayoría de nuestras páginas tienen un botón que abre la de Windows. La Microsoft Store y sus aplicaciones siguen funcionando.
[La lista completa, con los motivos](docs/AJUSTES-WINDOWS.md).

Al elegir el inicio sin Explorer, Shellite también desactiva la búsqueda y los widgets de Windows. Windows pide permiso de administrador una vez. El cambio se aplica a todas las cuentas y se puede deshacer en *Ajustes → Windows → Aplicaciones*. Si lo rechazas, no vuelve a pedirlo. Ajustes indica si Windows solo permite desactivar una de las dos funciones. Microsoft no documenta esta opción para Windows Home.

## Medido

Menos es mejor. Todo se midió en un solo ordenador, el de David: es una indicación, no una promesa. Las cifras de días distintos nunca comparten tabla.

**0.3.15: Pendiente.** Se medirá junto con Windows, en la misma sesión.

### 0.3.8 en lugar de Explorer, en reposo

La sesión entera el 31 de diciembre de 2026, primero con Shellite 0.3.8 como shell y después con el Explorador de Windows. Medianas de cinco series de 60 segundos sin tocar el ordenador. Menos es mejor.

| Medida | Shellite | Explorer |
| --- | ---: | ---: |
| Memoria privada residente, solo la shell | **47 MB** | 109 MB |
| Memoria privada residente, con Inicio, Búsqueda y Widgets de Windows | **258 MB** | 317 MB |
| CPU de la shell, sobre un núcleo | 0,15 % | **0,08 %** |
| Lecturas y escrituras de disco de la shell | 0 | 0 |
| Procesos de la shell | 7 | **2** |

La CPU varía más entre series que entre Shellite y Explorer. Otros programas mantuvieron el equipo en torno al 11 % en las dos mitades, así que no era un reposo completo. Es un solo ordenador, el de David.
Las piezas de Windows para Inicio, Búsqueda y Widgets siguen en memoria también sin Explorer. Por eso el conjunto ahorra unos 59 MB y no más.

### Mediciones anteriores

<details>
<summary><b>0.3.7 «Optimium» frente a Explorer</b></summary>

| Caso | Shellite | Explorer |
| --- | ---: | ---: |
| Ventana ya abierta, carpeta con 20 archivos | 61 ms | 281 ms |
| Ventana ya abierta, carpeta con 5.000 subcarpetas | 68 ms | 282 ms |
| Ventana nueva, carpeta con 20 archivos | 261 ms | 648 ms |
| Ventana nueva, carpeta con 5.000 subcarpetas | 343 ms | 738 ms |

Shellite no tenía precarga y Explorer ya estaba en ejecución. Las cifras proceden de una sola máquina, así que deben tomarse como una indicación, no como una comparativa general.

</details>

<details>
<summary><b>29–30 de diciembre de 2026 (PC de David)</b></summary>

Cifras medidas el 29 y el 30 de diciembre de 2026 en un solo PC, el de David: son una referencia de esa máquina, no una promesa para cualquier equipo. Menos es mejor. Las barras están a escala dentro de cada fila.

| Medida | Shellite | Explorer | Multiplicador |
| --- | --- | --- | ---: |
| Navegación entre carpetas | █ **14 ms** | ████████████████████████ **335 ms** | **24× más rápido** |
| RAM residente de la barra | ██ **~20 MB** | ████████████████████████ **206 MB** | **~10× menos** |
| CPU en reposo | ███████ **0,033 %** (barra completa) | ████████████████████████ **0,114 %** (sesión integrada) | **3,5× menos** |

El ejecutable de la barra ocupa **4,98 MB** en la **0.3.2**.

</details>

<details>
<summary><b>Medición anterior completa (28 de diciembre de 2026)</b></summary>

El 28 de diciembre de 2026 probamos el Explorador de Windows y una compilación de la 0.2.0. Después probamos la 0.1.1
en el mismo ordenador. La tabla muestra medianas. Menos es mejor. **La 0.2.0 medida es anterior al lector de README
y al icono definitivo de las carpetas.** Las cifras de memoria excluyen el consumo del nuevo lector.

Queda pendiente medir Shellite 0.3.0 junto con Windows y las versiones anteriores en la misma sesión.

| Prueba | Windows | Shellite 0.1.1 | Shellite 0.2.0 (antes del lector) | Shellite 0.3.0 |
|---|---:|---:|---:|---:|
| Abrir `Windows\Web` | 590 ms | 176 ms | **131 ms** | Pendiente |
| Abrir `Windows\System32` | 657 ms | **210 ms** | 217,5 ms | Pendiente |
| Mostrar en carpeta | 708 ms | **207,5 ms** | 229 ms | Pendiente |
| Abrir Inicio | **229 ms** | 261 ms | 260,5 ms | Pendiente |
| Abrir el Mapa de caracteres | 894 ms | **804,5 ms** | 827,5 ms | Pendiente |
| Copiar 1 GiB | 290,5 ms | 245,5 ms | **245 ms** | Pendiente |
| Copiar 2.000 archivos de 20 KiB | 13.919,5 ms | 584 ms | **545,5 ms** | Pendiente |
| Memoria privada residente en reposo | 66,8 MiB | 57,0 MiB | **56,2 MiB** | Pendiente |
| CPU en reposo, porcentaje de un núcleo | **0,0050 %** | 0,0316 % | 0,0283 % | Pendiente |

Ambas versiones de Shellite abrieron las carpetas antes. Windows abrió Inicio antes y consumió menos CPU en reposo.
Medimos ocho aperturas por caso y cuatro intentos para «Mostrar en carpeta» y para cada copia. Cronometramos las aperturas
hasta el último cambio visual significativo. Las copias usaron la caché del mismo disco y terminaron al coincidir el número,
el tamaño y las fechas de los archivos. Repetimos las copias de la 0.2.0 con el perfil instalado porque la primera serie
falló al enfocar la ventana de destino. Las demás pruebas de Shellite usaron perfiles temporales. No verificamos la escritura
física en disco ni comparamos los archivos byte a byte.

En reposo medimos tres intervalos de 60 segundos sin interacción. Sumamos `explorer.exe`, `shellite.exe`, `shellite-files.exe`
y `ShellAppRuntime.exe` cuando estaban activos. Excluimos Inicio, Búsqueda y los widgets. Repetimos el reposo de la 0.1.1 tras
cerrar las ventanas que quedaron abiertas en las pruebas. No medimos la navegación dentro de una ventana abierta ni comparamos
la memoria tras abrir 20 carpetas.

El [guion de pruebas](bench/bench.ps1) describe las mediciones. Los tiempos de repositorios que siguen son de otra sesión.

| Repositorios | |
|---|---|
| Encontrar 34 proyectos | 33 ms |
| El estado de los 34 | 1,6 s, en segundo plano |
| El historial de un proyecto con sus ramas | 88 ms, el más lento 332 ms |

</details>

## Instalar

En PowerShell, sin permisos de administrador:

```powershell
irm https://raw.githubusercontent.com/davidValades/shellite/main/install.ps1 | iex
```

No pregunta nada. Si usas Smooth, tus ajustes se conservan y Smooth vuelve a arrancar si quitas Shellite.

**Qué hace esa línea.** Ejecuta [`install.ps1`](install.ps1), que está en este repositorio y puedes leer antes:

1. Descarga `shellite.exe`, `shellite-files.exe`, las licencias y `SHA256SUMS.txt` de la
   [última versión publicada](https://github.com/davidValades/shellite/releases/latest), y nada de ningún otro sitio.
2. Compara el SHA-256 de cada archivo con esa lista. Si uno no coincide, se para y no instala nada.
3. Los copia en `%LOCALAPPDATA%\Programs\Shellite`, añade Shellite a Inicio y a *Aplicaciones instaladas*, y lo arranca. Explorer sigue ahí.

Para leerlo antes de ejecutarlo:

```powershell
irm https://raw.githubusercontent.com/davidValades/shellite/main/install.ps1 -OutFile install.ps1
notepad install.ps1
powershell -ExecutionPolicy Bypass -File .\install.ps1
```

**Windows puede avisarte.** Los programas aún no están firmados, así que SmartScreen o Windows Defender pueden pararlos. Las sumas
demuestran que la descarga está entera, no quién la hizo. Para eso, GitHub guarda de qué commit salió cada archivo. Con
[su herramienta](https://cli.github.com) puedes comprobar un archivo de la versión publicada:

```powershell
gh attestation verify shellite.exe --repo davidValades/shellite
```

Si el aviso no te convence, espera a una versión firmada. No apagues el antivirus por esto.

Para iniciar sesión sin Explorer: *Configuración → General → Iniciar sesión sin Explorer*, o `shellite --desktop on`.

## Explorer siempre vuelve

Nadie debería quedarse sin escritorio, así que hay más de un camino:

- Mantén <kbd>Mayús</kbd> al iniciar sesión: Explorer, solo esa vez.
- Dos arranques fallidos seguidos: el ajuste se apaga solo.
- Medio minuto después de iniciar sesión, Windows lo comprueba. Si no están ni Shellite ni Explorer, abre Explorer.
- Al salir de Shellite, o si falla tres veces en un minuto, Explorer arranca al momento.
- El modo seguro y las demás cuentas no cambian. No se toca ningún archivo del sistema.

Para quitarlo: *Configuración de Windows → Aplicaciones → Shellite*.

## Actualizaciones

Shellite avisa cuando hay una versión nueva, y llega con un clic. Si la nueva no arranca, vuelve la anterior.
Nada se instala solo. *Configuración → General → Buscar nuevas versiones* apaga incluso la búsqueda.

## Límites conocidos

- Cambiar la resolución, y que vuelva sola a los 15 segundos, ya se ha probado en un ordenador real. Girar, mover y combinar pantallas, y el HDR, han pasado la comprobación de Windows, pero aún no se han probado en pantallas reales.
- El Panel de control y otros lugares que no están en un disco se abren en una ventana de Shellite con la vista de Windows dentro.
- Las aplicaciones de la Store que arrancan solas no lo hacen sin Explorer.
- Sin probar: juegos con antitrampas, días de uso sin reiniciar, ARM64 y las barras de otros programas en varias pantallas reales.

## Compilarlo

[Rust](https://rustup.rs) y las herramientas de compilación de C++ de Visual Studio.

```
cargo build --release -p smooth-shell          target\release\shellite.exe
target\release\shellite.exe --try              junto a la barra de Windows, sin ocupar teclas
```

El gestor de archivos es un espacio de trabajo aparte, explicado en [files/ORIGIN.md](files/ORIGIN.md) (en inglés). `shellite.exe` lo busca a su lado:

```
cargo build --release --manifest-path files/Cargo.toml -p rust-explorer
copy files\target\release\rust-explorer.exe target\release\shellite-files.exe
```

[docs/DESIGN.md](docs/DESIGN.md) (en inglés) cuenta cómo funcionan la barra y el Administrador de tareas, [docs/MODO-SHELL.md](docs/MODO-SHELL.md) el escritorio, y [docs/ESCRITORIO.md](docs/ESCRITORIO.md) los widgets opcionales y su configuración OAuth.

## Privacidad

Sin cuenta. Las [estadísticas opcionales](tools/telemetry/README.md) están desactivadas por defecto. En las versiones compatibles puedes compartir desde Privacidad un identificador aleatorio, versión y funciones activadas una vez al día. El uso de CPU y memoria y los indicadores de fallo se autorizan por separado. Unas veces al día Shellite comprueba en GitHub si hay una nueva versión (se puede desactivar). Todo lo demás que usa la red solo se activa cuando lo enciendes: el tiempo, los calendarios, la actividad de GitHub, los límites de planes de IA y los widgets opcionales de escritorio para Correo, GitHub y Calendario (con tokens OAuth de solo lectura cifrados en local con DPAPI de Windows y consultados solo al abrir cada panel).

## Gracias

Shellite se apoya en el trabajo de otros:

- **[Smooth](https://github.com/fursonek/smooth)**, de fursonek y colaboradores, GPL-3.0. La barra, Inicio, los paneles y todo su
  aspecto. Shellite es una versión modificada de Smooth 0.6.0. Si quieres la barra y nada más, usa Smooth.
- **[WinRust](https://github.com/HuhDept/WinRust)**, de HuhDept y colaboradores, MIT o Apache-2.0. El gestor de archivos, y cómo vivir
  sin Explorer.

## Licencia

[GNU GPL, versión 3](LICENSE). `motion`, `shapes` y `compose` también se pueden usar con MIT o Apache 2.0, como en Smooth.
Datos del tiempo de [Open-Meteo](https://open-meteo.com), CC BY 4.0.

Sin relación con Microsoft, la Rust Foundation ni los proyectos citados. Windows es una marca de Microsoft.
<p align="center">Sigue el desarrollo: <a href="https://x.com/ShelliteWin">@ShelliteWin</a> en X</p>
