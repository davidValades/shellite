# Shellite in 25 seconds

The [README loop](../images/shellite-demo.gif) follows [the recording brief](https://github.com/davidValades/shellite/issues/2). It previews the development build, including Git features that may be ahead of the latest release.

| Time | Guion |
|---|---|
| 0–3 s | Desde la barra, abrir Repositorios. Dejar que se vea qué proyectos tienen cambios. |
| 3–8 s | Abrir la carpeta de Shellite, pasar al historial, filtrar por una rama y volver a todas. |
| 8–14 s | Marcar la base, abrir el menú de otro commit y comparar. Pasar de la vista unificada a dos columnas y elegir un archivo. |
| 14–19 s | Escribir un borrador junto a los cambios preparados. Volver a Archivos y leer el README en el panel lateral. |
| 19–25 s | Buscar el Administrador de tareas desde Inicio, mostrar Rendimiento y cerrar con la X roja. Volver al escritorio inicial. |

## Rebuild on Windows

Use the [development setup](../../CONTRIBUTING.md), 100% display scaling, Spanish Windows for the explorer labels, Python 3.10+ with Pillow and FFmpeg with libx264 on PATH. From the repository root, run

```text
py -3 docs/demo/build.py
```

The capture uses a private desktop and temporary repositories under `target/demo`. The explorer example captures its own windows, including the native context menu, without sending a commit or pushing anything. The shell exports the bar, Start, search, close animation and Task Manager with its built-in sample data. The script crops the path bars, adds the wallpaper and pointer, and edits the timing. This is a staged tour. Use the benchmarks for performance comparisons.

Edit `timeline()` in [build.py](build.py) to change the cuts or pointer path. Run `py -3 docs/demo/build.py --reuse` to encode the latest take again without recapturing. Change [demo.rs](../../crates/platform/examples/verify_repos/demo.rs) for a different explorer scene.

Both exports are silent at 1280 × 720 and 15 frames per second. The looping GIF goes in `docs/images/shellite-demo.gif` with a 10 MB limit. The MP4 for social posts stays in `target/demo/shellite.mp4`. Review the entire take before publishing, especially if window metrics, the language or the sample projects change.
