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

The picker receives [out-of-process window events](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-setwineventhook). Windows only reports a dialog once it is on screen, but creates its controls some hundred milliseconds earlier. The picker makes an unshown file dialog transparent at that moment, so the original does not flash before ours. It stays transparent for as long as ours takes its place, because many programs show their dialog a second time once they are idle. It becomes opaque again if the picker leaves it alone, cannot decide within 200 ms, hands it back, or dies. The picker verifies its controls, hides it, and checks the owner process, controls, folder, suggested name and file types again before answering. It posts the click on the button of the dialog and does not wait for it: COM refuses calls out of a program that handles a message somebody waits for (`RPC_E_CANTCALLOUT_ININPUTSYNCCALL`), and the host of the dialogs of packaged apps makes one before it takes the file. The application still receives its own [Common Item Dialog](https://learn.microsoft.com/windows/win32/shell/common-file-dialog) result.

- Only Open queries UI Automation for multiple selection. An Open dialog with a prefilled name stays native.
- Save As accepts a single existing file, or a new name or a whole path in an existing local directory. Only an explicit **Create** writes a directory. The host chooses the final extension, handles conflicts and writes the file. The edit notification matters. Changing only the displayed text can leave the host pointing at its original path.
- If a type label contains no mask, all files are shown. The selected type is returned by index.
- Folder selection, elevated applications, AppContainers, UNC paths, unrecognised locations and detected extra controls keep their own dialog. Hiding the original can bring another window in front of the program for a moment, until ours appears. A rejected selection or an overwrite prompt can also bring it back. Custom application pickers are outside this mechanism.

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
