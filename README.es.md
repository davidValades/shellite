<p align="center"><img src="docs/images/logo.png" width="160" alt="El caparazón de un cangrejo sobre dos cristales azules"></p>
<h1 align="center">Shellite</h1>
<p align="center">Windows 11 sin Explorer. Escritorio, barra, Inicio y carpetas, en Rust.<br>Y Explorer siempre está a un paso.</p>
<p align="center"><a href="README.md">English</a></p>

![La barra, Inicio, el panel y los ajustes rápidos, en oscuro](docs/images/dark.jpg)

> **Estado: 0.1, un experimento.** De momento lo usa una sola persona a diario. Arranca junto a Explorer.
> Prescindir de Explorer es un ajuste, y viene apagado.

## De cerca

![Inicio, el panel y los ajustes rápidos sobre una imagen de colinas](docs/images/panels.jpg)

| Carpetas, el gestor de Shellite | Carpetas con rustyfiles |
|---|---|
| ![Una carpeta en el gestor de Shellite](docs/images/folders.png) | ![Fotos en rustyfiles, con los colores de Shellite](docs/images/photos.png) |

rustyfiles trae **Ferry**: envía archivos a tus otros ordenadores con rustyfiles en la misma red, cifrados y sin servidor. Viene apagado;
se activa en *Settings → Add-ons → Ferry*. No llega a los móviles.

## Medido

Los mismos pasos en el mismo ordenador, primero con Windows tal cual y después con Shellite. Medianas. Menos es mejor.

| | Windows | Shellite | |
|---|---|---|---|
| Copiar 2.000 archivos pequeños (20 KB) | 11,3 s | **0,52 s** | 22× |
| Copiar un archivo de 1 GB | 0,28 s | **0,25 s** | 1,1× |
| «Mostrar en carpeta» desde otro programa | 0,57 s | **0,17 s** | 3,4× |
| Abrir una carpeta, hasta verla completa | 466 ms | **158 ms** | 3,0× |
| Abrir una carpeta con miles de archivos | 489 ms | **190 ms** | 2,6× |
| Memoria del escritorio, en reposo | 142 MB | **58 MB** | 2,5× |
| Memoria tras abrir 20 carpetas | 437 MB | **63 MB** | 6,9× |
| Inicio responde a la tecla de Windows | 102 ms | 101 ms | igual |
| Inicio se queda quieto | **238 ms** | 600 ms | nuestra animación es más larga |
| Arranca un programa | 607 ms | 551 ms | depende del programa |
| Procesador en reposo, de un núcleo | **0,4 %** | 0,7 % | |

La memoria compara `explorer.exe` con `shellite.exe`, `shellite-files.exe` y la parte de Windows que mueve las aplicaciones de la
Tienda (`ShellAppRuntime.exe`). Inicio, Búsqueda y otras piezas de Windows siguen cargadas en los dos casos y no se cuentan. Las
copias se pegaron con <kbd>Ctrl</kbd>+<kbd>V</kbd>, en el mismo disco y con el original ya en memoria.

Ryzen 7 PRO 6850U, 32 GB, NVMe, Windows 11 compilación 26300, una pantalla 1440p, 27 de diciembre de 2026.
Lo mide [`bench/bench.ps1`](bench/bench.ps1). Pruébalo en el tuyo y cuéntalo, también si gana Windows.

## Instalar

En PowerShell, sin permisos de administrador:

```powershell
irm https://raw.githubusercontent.com/davidValades/shellite/main/install.ps1 | iex
```

## Explorer siempre vuelve

- Mantén <kbd>Mayús</kbd> al iniciar sesión: Explorer, solo esa vez.
- Dos arranques fallidos seguidos: el ajuste se apaga solo.
- Medio minuto después de iniciar sesión, Windows lo comprueba. Si no están ni Shellite ni Explorer, abre Explorer.
- Al salir de Shellite, o si falla tres veces en un minuto, Explorer arranca al momento.
- El modo seguro y las demás cuentas no cambian. No se toca ningún archivo del sistema.

## Gracias

Shellite es una versión modificada de **[Smooth](https://github.com/fursonek/smooth)** (GPL-3.0), de fursonek. Las carpetas son de
**[WinRust](https://github.com/HuhDept/WinRust)** (MIT o Apache-2.0), y **[rustyfiles](https://github.com/gelenmedya/rustyfiles)** (MIT)
es el gestor opcional. El resto está en el [README en inglés](README.md).

[GNU GPL, versión 3](LICENSE). Sin relación con Microsoft, la Rust Foundation ni los proyectos citados.
