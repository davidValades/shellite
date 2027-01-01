# Changing Shellite

Thank you for looking in. To tell us that something is broken, go to [Reporting a problem](#reporting-a-problem); you need not build anything for that.
To change something, start with [docs/DESIGN.md](docs/DESIGN.md); it says which rules must hold. For anything big, open an issue first.
Questions, bugs and changes belong here on GitHub. What concerns only the bar is best sent to [Smooth](https://github.com/fursonek/smooth), where it comes from.

## Building

Windows 11, [Rust](https://rustup.rs) and the Visual Studio C++ build tools are all that is needed.

```
cargo build -p smooth-shell --profile fast     builds in seconds, runs like the release
target\fast\shellite.exe --try                 beside your taskbar, no keys taken
```

Please use `--try` while working. If you do hide the taskbar and something goes wrong, `shellite --restore` brings it back.

The folders are a second program with a workspace of its own. `shellite.exe` looks for it next to itself:

```
cargo build --release --manifest-path files/Cargo.toml -p rust-explorer
copy files\target\release\rust-explorer.exe target\fast\shellite-files.exe
```

### Packaging the optional CPU reader

The published shell embeds a dedicated service executable. To build the same
package locally from the repository root in PowerShell, use the same profile
for both steps. No service is installed by building or running the bar.

```powershell
cargo build --locked --profile fast -p smooth-platform --bin shellite-temperature
$env:SHELLITE_TEMPERATURE_EXE = (Resolve-Path target/fast/shellite-temperature.exe).Path
cargo build --locked --profile fast -p smooth-shell
Remove-Item Env:SHELLITE_TEMPERATURE_EXE
```

A plain development build can read an existing service. Without the embedded
binary it retains the session reader for local debugging. See
[the reader notes](crates/platform/pawnio/README.md) for the installation test.

## Where things are

Some names are still those of the projects Shellite comes from.

| | |
|---|---|
| `crates/shell` | `shellite.exe`: the bar, Start, the panels, installing and updating |
| `crates/core` | Logic without a window: settings, texts, languages, versions. Most tests are here |
| `crates/platform` | What talks to Windows, the desktop included |
| `crates/motion`, `shapes`, `compose` | Animation, shapes and drawing |
| `files/plugins/rust-explorer` | `shellite-files.exe`: folders, repositories. [Its files, one by one](files/plugins/rust-explorer/AGENTS.md) |
| `files/common` | What the file manager builds on |
| `docs`, `bench`, `packaging` | How it works, the measurements, what goes into a release |

## Before you send a change

```
cargo fmt --all
cargo clippy --workspace --all-targets
cargo test --workspace
```

And if you have touched the folders:

```
cd files
cargo clippy --workspace --all-targets
cargo test -p rust-explorer
```

No `cargo fmt` in `files`: that code is formatted by hand, so that changes of [WinRust](files/ORIGIN.md) can still come along.


- Logic belongs in `core`, with a test. A bug that can be tested gets a test that failed before the fix.
- A change to a view comes with a picture: `shellite --render home out.png`, dark and light, and once with `de` or `ru`, whose texts are
  longer. It also says which texts did not fit.
- Nothing may run while nothing happens. After a change to timers or animations, look at the processor time of an idle copy.
- Anything near the taskbar must survive `taskkill /F` at any moment.
- `unsafe` stays in `platform`, `compose` and the few window files of `shell`, close to the call that needs it.
- Texts of the interface go through `tr("…")`. English is the key; the other languages are files in `crates/core/src/lang/`, one line each.
  A sentence with a value in it is one text with `{}`, never pieces put together, because the order of words differs.
- New dependencies need a reason. There are few on purpose.

## Languages

A better translation is a change to one line in one file, and very welcome. Another language is a copy of `lang/pl.txt` and its name in
`languages!` in `i18n.rs`; the list in the settings, the detection of the language of Windows and `--render` pick it up, and a test checks that the file has
everything the others have. At the top of a file:

- `@tags`: what Windows calls the language, such as `zh-TW|zh-HK`. Only needed when it is not the name of the file.
- `@plural`: how many forms a number has: `one`, `one-other`, `french`, `czech`, `polish` or `east-slavic`. The texts with `one|many` as the key need as many forms.
  The number goes in front, or where a form has `{}`.
- `@long_date`, `@month_year`, `@months` (as in a date), `@months_nominative` (on their own), `@days`, `@days_short`, `@units`.
- `@add_…`: words that are understood when somebody adds an appointment or starts a timer, with commas between them. `@add_short` are those names of days
  that are also ordinary words, `@add_joiners` the words in front of a day or a time ("on", "at"), `@add_at` those of them that only stand before a time.

Look at the result with `shellite --render settings-general out.png de`, and at narrow places such as `quick`, `home`, `settings-bar` and `settings-ai`.
The command names the texts that were cut.

## Making a release

1. Write a section `## x.y.z` at the top of [CHANGELOG.md](CHANGELOG.md). It is the text of the release and what people read before they update.
   Use headings, lists and plain sentences; the program shows nothing else.
2. A big version (0.2, 0.3 and so on) gets a column of its own under *Measured* in [README.md](README.md) and [README.es.md](README.es.md), next to
   Windows and the big versions before it. Measure all of them on the same day and the same computer with [`bench/bench.ps1`](bench/bench.ps1), also
   Windows itself: it changes, too. Rows where Windows wins stay in the table.
3. Set the same version in `Cargo.toml`, and run `cargo check` so that `Cargo.lock` follows.
4. Commit, then `git tag vx.y.z` and `git push origin main vx.y.z`.

[The workflow](.github/workflows/release.yml) compares the three, tests, builds and publishes a pre-release. Running
copies ignore it. Download it, try it, and then offer it to everybody with
`gh release edit vx.y.z --prerelease=false --latest`; running copies find it by themselves within hours. To take a release back, delete it on GitHub and publish a higher number: nobody goes back to a lower one.

## Reporting a problem

[Open an issue](https://github.com/davidValades/shellite/issues/new/choose); the form asks for what helps:

- **Windows**: the version and build that `winver` shows, how many screens and at what scaling.
- **Shellite**: the version under *Windows Settings → Apps*, or what `shellite --version` prints. Next to Explorer, or signing in without it?
- **What happened**, what you expected, and the steps to see it again. Does it also happen with `--try`?
- **Whether Explorer came back**, if the desktop or the taskbar went away. By itself, with <kbd>Shift</kbd> while signing in, or not at all?

If Shellite ended by itself, add `%LOCALAPPDATA%\Shellite\crash.txt`. Read it first: it can contain folder names.

No desktop right now? <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Esc</kbd> opens the Task Manager; *Run new task* and `explorer` bring Explorer.

## Licence

Contributions to `motion`, `shapes` and `compose` are under MIT or Apache-2.0, at the choice of whoever uses them; everything else is under GPL-3.0.
