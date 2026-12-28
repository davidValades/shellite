<p align="center"><img src="docs/images/logo.png" width="160" alt="El caparazón de un cangrejo sobre dos cristales azules"></p>
<h1 align="center">Shellite</h1>
<p align="center">Windows 11 sin Explorer. Escritorio, barra, Inicio y carpetas, en Rust.<br>Y Explorer siempre está a un paso.</p>
<p align="center"><a href="README.md">English</a></p>

![La barra, Inicio, el panel y los ajustes rápidos, en oscuro](docs/images/dark.jpg)

> **Estado: 0.2, un experimento.** De momento lo usa una sola persona a diario.
> Arranca junto a Explorer. Prescindir de Explorer es un ajuste, y viene apagado.
> Los programas aún no están firmados ([política de firma](docs/CODE-SIGNING.md), en inglés). Windows Defender ha parado uno mientras ocupaba el sitio de Explorer.

## De cerca

![Inicio, el panel y los ajustes rápidos sobre una imagen de colinas](docs/images/panels.jpg)

![Una carpeta en el gestor de Shellite](docs/images/folders.png)

## Tus repositorios

![La lista de proyectos, con las ramas del elegido al lado](docs/images/repositories.png)

*Repositorios*, a la izquierda, enseña todos los proyectos de `C:\repos`. Primero, lo que tiene algo pendiente: cambios, commits por
subir o por bajar. Un clic muestra las ramas de un proyecto. Con dos entras. Desde ahí se abre en tu editor o en un terminal.
Shellite encuentra los editores que tienes, y puedes elegir cualquier otro programa.

![El historial de un proyecto, con las líneas de sus ramas](docs/images/history.png)

Da igual cómo llegues: una carpeta de un proyecto de Git se abre como cualquier otra, con sus ramas a la derecha. *Cambios*, debajo,
enseña lo que es distinto, y un clic en un commit, lo que hizo. La cruz quita las ramas y *… → Panel de Git* las devuelve. Lee el
propio Git, en segundo plano. Mirar no cambia nada, y no ejecuta ningún hook ni filtro que venga con un repositorio.

![Lo que ha cambiado en un archivo, línea a línea](docs/images/changes.png)

> De momento solo se mira: commit, pull y push vienen después.
> ¿Tienes los proyectos en otro sitio? Pon su carpeta en la variable de entorno `SHELLITE_REPOS`.

## Medido

Los mismos pasos en el mismo ordenador, primero con Windows tal cual y después con cada versión grande de Shellite. Medianas. Menos es
mejor. La última columna compara la más nueva con Windows.

| | Windows | Shellite 0.1 | |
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

La tabla es de la 0.1.0. Los repositorios no han hecho más lentas las carpetas: abriéndolas por turnos con la 0.1.1 el mismo día, una
carpeta tarda 0,16 s con las dos y una con miles de archivos, 0,26 s frente a 0,27 s. El ordenador estaba más ocupado que en la tabla,
así que esos números solo se comparan entre ellos.

| Repositorios | |
|---|---|
| Encontrar 34 proyectos | 33 ms |
| El estado de los 34 | 1,6 s, en segundo plano |
| El historial de un proyecto con sus ramas | 88 ms, el más lento 332 ms |

## Instalar

En PowerShell, sin permisos de administrador:

```powershell
irm https://raw.githubusercontent.com/davidValades/shellite/main/install.ps1 | iex
```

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

No pregunta nada. Unas veces al día mira en GitHub si hay una versión nueva y te avisa; llega con un clic. Se apaga en *Ajustes → General*.

## Explorer siempre vuelve

- Mantén <kbd>Mayús</kbd> al iniciar sesión: Explorer, solo esa vez.
- Dos arranques fallidos seguidos: el ajuste se apaga solo.
- Medio minuto después de iniciar sesión, Windows lo comprueba. Si no están ni Shellite ni Explorer, abre Explorer.
- Al salir de Shellite, o si falla tres veces en un minuto, Explorer arranca al momento.
- El modo seguro y las demás cuentas no cambian. No se toca ningún archivo del sistema.

## Gracias

Shellite es una versión modificada de **[Smooth](https://github.com/fursonek/smooth)** (GPL-3.0), de fursonek. Las carpetas son de
**[WinRust](https://github.com/HuhDept/WinRust)** (MIT o Apache-2.0). El resto está en el [README en inglés](README.md).

[GNU GPL, versión 3](LICENSE). Sin relación con Microsoft, la Rust Foundation ni los proyectos citados.
