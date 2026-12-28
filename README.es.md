<p align="center"><img src="docs/images/logo.png" width="160" alt="El caparazón de un cangrejo sobre dos cristales azules"></p>
<h1 align="center">Shellite</h1>
<p align="center">Windows 11 sin Explorer. Escritorio, barra, Inicio y carpetas, en Rust.<br>Y Explorer siempre está a un paso.</p>
<p align="center"><a href="README.md">English</a></p>

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/dark.jpg">
  <img src="docs/images/shellite-demo.gif" width="100%" alt="Shellite abre un repositorio, compara commits en dos columnas, prepara un mensaje, muestra el README y abre el Administrador de tareas desde Inicio.">
</picture>

<p align="center">Versión en desarrollo · 25 segundos · <a href="docs/images/dark.jpg">Imagen fija</a> · <a href="docs/demo/README.md">Cómo se hizo</a></p>

> **Estado: 0.2, un experimento.** De momento lo usa una sola persona a diario.
> Arranca junto a Explorer. Prescindir de Explorer es un ajuste, y viene apagado.
> Los programas aún no están firmados ([política de firma](docs/CODE-SIGNING.md), en inglés). Windows Defender ha parado uno mientras ocupaba el sitio de Explorer.

## De cerca

![Inicio, el panel y los ajustes rápidos sobre una imagen de colinas](docs/images/panels.jpg)

![Una carpeta en el gestor de Shellite](docs/images/folders.png)

## Tus repositorios

![La lista de proyectos, con las ramas del elegido al lado](docs/images/repositories.png)

*Repositorios* muestra los proyectos de `C:\repos`. Los que tienen cambios o commits por subir o bajar aparecen primero.
Con un clic ves el README o las ramas del proyecto. Con dos entras en la carpeta. También puedes abrirlo en tu editor o en un terminal.

![Un README con imágenes locales, código y enlaces en el panel lateral](docs/images/repository-readme.png)

El mismo panel aparece dentro de la carpeta del proyecto. Shellite recuerda tu elección y muestra las ramas si no hay README. Puedes arrastrar su borde izquierdo para cambiar el ancho y hacer doble clic para volver al tamaño automático.
Puedes seguir enlaces a otros archivos Markdown y volver. Las imágenes se leen del proyecto y nunca se descargan de Internet.

![El historial de un proyecto, con las líneas de sus ramas](docs/images/history.png)

En *Ramas*, elige *Cambios* para ver lo que tienes pendiente o un commit para ver qué cambió.
La cruz oculta el panel y *… → Panel de Git* lo recupera. Git lee los datos en segundo plano.
Mirar no cambia nada, y no ejecuta ningún hook ni filtro que venga con un repositorio.

![Lo que ha cambiado en un archivo, línea a línea](docs/images/changes.png)

En el grafo de *Ramas* o en *Historial*, **Fetch** actualiza las referencias, **Pull** avanza la rama sin crear una fusión y **Push** publica la rama sin forzar.
Usa **Ctrl+Mayús+F**, **Ctrl+Mayús+L** o **Ctrl+Mayús+P**, respectivamente. Pull y Push requieren una rama con seguimiento remoto.
Comprueba el destino antes de confirmar. Estas operaciones usan la configuración y los hooks de Git del proyecto.
Para dejar los iconos estáticos, desactiva *Configuración → Apariencia → Animar los iconos*.

Abre **Ramas, etiquetas y stashes** para explorar el historial por referencia. La marca ✓ identifica la rama activa.
En una ventana estrecha, pulsa *Todas las ramas* o el nombre del filtro para desplegar el panel.
Con **Ctrl+B** puedes buscar por nombre, moverte con las flechas y elegir con **Intro**. **Esc** limpia la búsqueda y después devuelve el foco al grafo.
Elegir una referencia solo filtra la vista. No cambia la rama activa, no aplica stashes y no cambia el destino de Pull o Push.
**F5** vuelve a leer las referencias locales. Para actualizar las ramas remotas usa **Fetch**.

En *Cambios*, pulsa **+** para preparar un archivo o **−** para sacarlo del índice conservando tus ediciones.
También puedes seleccionar una fila y pulsar **Espacio**. Con **Tab** alternas entre la lista y el mensaje.
**Commit** (**Ctrl+Intro**) guarda solo lo preparado. Si sigues editando un archivo preparado, verás las dos versiones en filas distintas.
**Commit & Push** (**Ctrl+Mayús+Intro**) crea el commit local y te pide confirmar el destino antes de publicar.
Si cancelas el envío o falla, el commit queda en tu rama.

### Revisar y comparar

Abre un archivo en *Cambios* o un commit en *Historial*. Pulsa **D** para alternar entre la vista unificada y dos columnas.
**W** ignora los espacios al comparar. **F3** y **Mayús+F3** saltan al bloque siguiente o anterior. Usa **←** y **→** para leer líneas largas.
En un commit, **Tab** activa la lista de archivos. Elige uno con las flechas e **Intro** o vuelve a *Todos los archivos*.
En *Cambios*, **Espacio** prepara o retira el archivo completo, incluso si has ocultado diferencias de espacios.

Haz clic derecho en un commit del grafo y elige *Marcar para comparar*. En otro commit, abre el menú y elige *Diff* con los dos identificadores.
El primero es la base y el segundo, el destino. En *Historial* también puedes usar **M** para marcar o desmarcar y **C** para comparar.
**Mayús+F10** abre el menú del commit seleccionado. Desde ahí puedes copiar el SHA, crear una rama local (**B**) o una etiqueta ligera (**T**).
Escribe el nombre, pulsa **Intro** y confirma, o cancela con **Esc**. La rama activa y tus archivos se mantienen como estaban.

> ¿Tienes los proyectos en otro sitio? Pon su carpeta en la variable de entorno `SHELLITE_REPOS`.

## Medido

El 28 de diciembre de 2026 probamos el Explorador de Windows y una compilación de la 0.2.0. Después probamos la 0.1.1
en el mismo ordenador. La tabla muestra medianas. Menos es mejor. **La 0.2.0 medida es anterior al lector de README
y al icono definitivo de las carpetas.** Las cifras de memoria excluyen el consumo del nuevo lector.

| Prueba | Windows | Shellite 0.1.1 | Shellite 0.2.0 (antes del lector) |
|---|---:|---:|---:|
| Abrir `Windows\Web` | 590 ms | 176 ms | **131 ms** |
| Abrir `Windows\System32` | 657 ms | **210 ms** | 217,5 ms |
| Mostrar en carpeta | 708 ms | **207,5 ms** | 229 ms |
| Abrir Inicio | **229 ms** | 261 ms | 260,5 ms |
| Abrir el Mapa de caracteres | 894 ms | **804,5 ms** | 827,5 ms |
| Copiar 1 GiB | 290,5 ms | 245,5 ms | **245 ms** |
| Copiar 2.000 archivos de 20 KiB | 13.919,5 ms | 584 ms | **545,5 ms** |
| Memoria privada residente en reposo | 66,8 MiB | 57,0 MiB | **56,2 MiB** |
| CPU en reposo, porcentaje de un núcleo | **0,0050 %** | 0,0316 % | 0,0283 % |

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
