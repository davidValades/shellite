# File picker

Our window for choosing files to open, in the look of the folders. It is a library and part of `shellite-files.exe`.

Ctrl+L goes to the path, Ctrl+F to the search, Backspace in the list goes up, F5 reads again, Enter opens and Esc cancels. A click on a head
sorts by it. **Windows dialog** always brings back the one of Windows.

## In our own programs

`choose` asks for one file. There is no other process, and the last folder is kept for the thread only.

## In all other programs

`shellite-files.exe --picker` (`src/companion.rs`), which Shellite starts and ends: it runs until the other end of its standard input is
closed, so it never outlives Shellite. Settings → General → Windows switches it off.

Nothing is put into other programs, hooked or registered. Windows says [when a window opens](https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-setwineventhook).
When it is a dialog for opening files with everything in its place, it is hidden and ours is shown. The answer is written into the hidden one and
its own button is pressed, so the program may still refuse it, and then its dialog comes back. A second process sleeps until the first one ends
and brings back the dialog that was hidden, should something go wrong.

- Folders are recognised by the names Windows gives them, in any language, and the button by the text of Windows itself.
- Whether several files may be chosen is asked through UI Automation once our window is open. Until the answer comes it is one.
- Many programs, browsers too, name a kind of files without saying which endings it has. Then every file is shown.
- These keep the dialog of Windows: saving, choosing a folder, a proposed name, buttons or boxes that the program has added, programs that run
  as administrator or in a sandbox, network folders and places without a path.
- Windows shows its dialog before it tells anybody, so it can be seen for about a tenth of a second.

## Trying it

On a desktop nobody sees, never on the one in use: there it would answer the dialogs of whoever is working.

```powershell
cargo test --locked -p winrust-picker
cargo test --locked --release -p winrust-picker -- --ignored --nocapture
cargo build --locked -p winrust-picker --example dialog
```

`examples/dialog.rs` opens dialogs of Windows and answers in our window; it says how long everything took. `crates/platform/examples/desk`
runs it on such a desktop. `PICKER_FILES`, `PICKER_RUNS` and `PICKER_FILTER` change what the second line measures.
