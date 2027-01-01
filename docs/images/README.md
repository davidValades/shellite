# How the screenshots were made

These are development builds of Shellite 0.3.11 from 1 January 2027. The README and guide use English screenshots by default and Spanish ones with the `-es` suffix. Each pair shows the same scenario. The interface follows the selected language. Some sample app names, messages and events keep their original wording.

All projects, accounts and documents are examples. The shell drew the panels off screen. The file manager and dialogs ran on a private Windows desktop with temporary settings. Nothing here is a performance measurement.

| Pictures | Source |
| --- | --- |
| `panels.jpg` | Start, Home, Quick Settings and the bar rendered separately with `shellite --render`. Each used its part of the [demo wallpaper](../demo/build.py) and `accent=#86afff`. The four views were assembled at their original sizes on a 1920 × 1080 canvas. |
| `settings-display.png` | `shellite --render settings-display out.png en` with two simulated displays. Replace `en` with `es` for Spanish. |
| `tasks.png`, `tasks-performance.png` | Task Manager from `b4919a1e`. Use `shellite --render tasks out.png en compact` for the two rows of graphs and `shellite --render tasks-performance out.png en light` for the wide view. Both use sample readings. |
| `desktop-mail.png`, `desktop-github.png` | `shellite --desktop-demo render mail out.png en` and `shellite --desktop-demo render github out.png light en`. Neither needs an account. |
| `folders.png` | Two tabs, with sample files selected in `C:\Demo\Trip` or `C:\Demo\Viaje`. Drives and Network are collapsed. |
| `save-as.png`, `guardar-como.png` | The [picker example](../../files/plugins/rust-explorer/picker/examples/dialog.rs) with a fictional title and file name. English uses the light theme and `C:\Demo\Downloads`. Spanish uses the dark theme and `C:\Demo\Descargas`. |
| `repositories.png`, `history.png`, `changes.png`, `repository-readme.png` | Run `cargo run --locked -j 1 -p smooth-platform --example verify_repos -- <shellite-files.exe> --demo en` or use `--demo es`. The screenshots come from the project list, history, file comparison and README reader. Only the content area is included so the temporary path, drives and status bar stay out of the picture. |

The header uses stills while the new recording is pending. The [older loop](../demo/README.md) shows the previous folder and selection designs.
