# File picker

The picker is part of `shellite-files.exe`. Shellite starts it for supported Open and Save As dialogs when **Settings → General → Windows → Open and save with Shellite** is on. Trial and hands-off sessions leave other programs alone.

The file manager and picker share shortcut labels, Fluent icons and file type icons. Turning on *Colored icons in the left pane* in the file manager also changes the next dialog. Only the visible items request pictures, on a worker that ends with the dialog.

## Using it

- Ctrl+L focuses the address, Ctrl+F searches, Backspace in the list goes up, and F5 refreshes.
- For Save As, edit the suggested name or choose a file in the list. Selecting a folder changes the main button to **Open** and preserves the file name. Use **New folder** or Ctrl+Shift+N to create and enter a folder. Escape cancels the folder prompt first.
- Enter confirms. Escape cancels. **Windows dialog** restores the original window.
- [Dark, Spanish](../../../../docs/images/guardar-como.png) and [light, English](../../../../docs/images/save-as.png) show the same test dialog. The title and file types come from the host application.

## How it works

The library function `choose` asks for one existing file in the calling program. External dialogs go through `shellite-files.exe --picker`. Its standard input closes when Shellite exits. A second process waits on a private pipe and restores a marked dialog if the first process dies.

The picker receives [out-of-process window events](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-setwineventhook). When Windows starts building a file dialog, the picker makes it transparent and prepares one window for that request. It can read the file types, list the first folder and paint under a DWM cloak while the program is still setting up its dialog. Nothing stays preloaded between requests.

When Windows shows the dialog, the picker checks the controls, process, folder and display again. It discards stale work. It uncovers the painted list before asking Windows to hide the original, so the program need not give up the foreground while the list is being drawn. A dialog that was already visible stays with Windows. The picker gives an unrecognised dialog back within about 200 ms of its appearance. A recognised dialog has a separate 1.2 second limit for preparation.

Windows can put the calling program above the picker when it hides the original dialog, even if the picker still has keyboard focus. The picker listens for the hide on the dialog thread and, if necessary, moves just above the caller without activating itself. Other windows above the caller keep their place. Programs that keep their window always on top use the Windows dialog.

When you accept or cancel, the picker keeps its window until the program closes the original dialog. It returns focus to the program only if the picker is still in front and the original owner is still there.

After the program hides its dialog, the picker checks the suggested name and file types again. It checks the original dialog and the answer before posting the click. Type notifications and the click go into the host thread's queue in order. This lets the host call another COM apartment without failing with `RPC_E_CANTCALLOUT_ININPUTSYNCCALL`. The application still receives its own [Common Item Dialog](https://learn.microsoft.com/windows/win32/shell/common-file-dialog) result.

- Only Open queries UI Automation for multiple selection. An Open dialog with a prefilled name stays native.
- Save As accepts a single existing file, or a new name or a whole path in an existing local directory. Only an explicit **Create** writes a directory. The host chooses the final extension, handles conflicts and writes the file. The edit notification matters. Changing only the displayed text can leave the host pointing at its original path.
- If a type label contains no mask, all files are shown. The selected type is returned by index.
- Folder selection, elevated applications, AppContainers, UNC paths, unrecognised locations and detected extra controls keep their own dialog. A rejected selection or an overwrite prompt can also bring it back. Custom application pickers are outside this mechanism.

## Regression check on Windows

Run these commands from the repository root in PowerShell. Use a private desktop for any command that answers dialogs. The test asks for an HTML download, keeps the application busy for 600 ms, navigates into an empty subfolder and checks the path returned by the host. It does not write a download.

```powershell
cargo test --locked --manifest-path files/Cargo.toml -p winrust-picker
cargo test --locked --manifest-path files/Cargo.toml -p winrust-picker -- --ignored --test-threads=1
cargo build --locked --manifest-path files/Cargo.toml -p winrust-picker --example dialog
cargo build --locked -p smooth-platform --example desk
$dialog = (Resolve-Path .\files\target\debug\examples\dialog.exe).Path
$base = Join-Path (Resolve-Path .\target).Path ([guid]::NewGuid().ToString())
$dest = (New-Item -ItemType Directory -Path (Join-Path $base 'destino') -Force).FullName
.\target\debug\examples\desk.exe on - $dialog download $base --name v1.html --busy --with $dialog --into $dest --say informe --expect (Join-Path $dest 'informe.html')
```

The example can act as its own picker. To check the packaged executable, pass the path to `shellite-files.exe` after `--with`. The line "the dialog of Windows could be seen until" must say `0ns` for a dialog the picker answers. `--unseen` watches the dialog until the end and fails if it could be seen at any time. `--asks` makes the application call another apartment when it accepts the file, as packaged apps do. Use `--say cancel`, `--say windows` or `--say die` without `--into` and `--expect` to check cancellation and recovery.
