<p align="center"><img src="docs/images/logo.png" width="160" alt="The shell of a crab on top of two blue window panes"></p>
<h1 align="center">Shellite</h1>
<p align="center">Windows 11 without Explorer. A desktop, a bar, Start and folders, written in Rust.<br>And Explorer is always one step away.</p>
<p align="center"><a href="README.es.md">Español</a> · <a href="#install">Install</a> · <a href="#measured">Measured</a> · <a href="#explorer-always-comes-back">Going back</a> · <a href="#thanks">Thanks</a></p>

![The bar, Start, the home panel and the quick settings, dark](docs/images/dark.jpg)

> **State: 0.2, an experiment.** It is one person's daily computer so far. Expect rough edges.
> It starts next to Explorer. Doing without Explorer is a switch, and it is off.
> The programs are not signed yet ([code signing policy](docs/CODE-SIGNING.md)). Windows Defender has stopped one while it took the place of Explorer.

## What it is

- **The desktop.** Wallpaper, icons, trash, `Win` shortcuts, notifications and startup programs, without `explorer.exe`.
- **The bar.** Floating islands instead of the taskbar: apps with live previews, music, timers, clipboard, quick settings, search.
- **Folders.** A small file manager of its own, with tabs, search and ZIP files that open like folders.
- **Repositories.** All your Git projects in one place, each with its branches, its changes and its history.

Settings, the Microsoft Store and its apps keep working. With [MiniMonitor](https://github.com/davidValades/minimonitor) there is also an
island for temperatures and fans; turn it on under *Settings → Bar → Islands*.

## A closer look

![Start, the home panel and the quick settings over a picture of hills](docs/images/panels.jpg)

![A folder in Shellite's own file manager](docs/images/folders.png)

## Your repositories

![The list of projects, with the branches of the selected one beside it](docs/images/repositories.png)

*Repositories* in the left pane shows every project under `C:\repos`. What has something pending comes first: changes, commits to push
or to pull. One click shows the branches of a project. Two clicks go in, and it opens in your editor or a terminal from there.
Shellite finds the editors you have, and you can pick any other program.

![The history of a project, with the lines of its branches](docs/images/history.png)

It does not matter how you got there: a folder of a Git project opens like any other, with its branches on the right. *Changes* below
them shows what is different, and a click on a commit what it did. The cross puts the branches away, *… → Git pane* brings them back.
Git itself does the reading, in the background. Looking changes nothing, and it runs no hooks or filters that came with a repository.

![What changed in a file, line by line](docs/images/changes.png)

> So far this only looks: commit, pull and push come later.
> Projects somewhere else? Set the environment variable `SHELLITE_REPOS` to their folder.

## Measured

The same steps on the same computer, first with Windows as it comes, then with each big version of Shellite. Medians. Lower is better.
The last column compares the newest one with Windows.

| | Windows | Shellite 0.1 | |
|---|---|---|---|
| Copy 2,000 small files (20 KB each) | 11.3 s | **0.52 s** | 22× |
| Copy one 1 GB file | 0.28 s | **0.25 s** | 1.1× |
| "Show in folder" from another program | 0.57 s | **0.17 s** | 3.4× |
| Open a folder, until it is complete | 466 ms | **158 ms** | 3.0× |
| Open a folder with thousands of files | 489 ms | **190 ms** | 2.6× |
| Memory of the shell, at rest | 142 MB | **58 MB** | 2.5× |
| Memory of the shell, after opening 20 folders | 437 MB | **63 MB** | 6.9× |
| Start answers the Windows key | 102 ms | 101 ms | same |
| Start stands still | **238 ms** | 600 ms | our animation is longer |
| A program starts | 607 ms | 551 ms | up to the program |
| Processor at rest, of one core | **0.4 %** | 0.7 % | |

Memory is `explorer.exe` against `shellite.exe`, `shellite-files.exe` and the part of Windows that runs Store apps
(`ShellAppRuntime.exe`). Start, Search and other parts of Windows stay loaded in both cases and are not counted. The copies were
pasted with <kbd>Ctrl</kbd>+<kbd>V</kbd>, from and to the same disk, with the source already in memory.

Ryzen 7 PRO 6850U, 32 GB, NVMe, Windows 11 build 26300, one 1440p screen, 27 December 2026.
[`bench/bench.ps1`](bench/bench.ps1) is what measured it. Run it on yours and tell us, also when Windows wins.

The table is from 0.1.0. Repositories did not make folders slower: opened in turns with 0.1.1 on the same day, a folder took
0.16 s with both and one with thousands of files 0.26 s against 0.27 s. The computer was busier than for the table, so those
numbers only compare with each other.

| Repositories | |
|---|---|
| Find 34 projects | 33 ms |
| The state of all 34 | 1.6 s, in the background |
| The history of a project with its branches | 88 ms, the slowest 332 ms |

## Install

In PowerShell, without administrator rights:

```powershell
irm https://raw.githubusercontent.com/davidValades/shellite/main/install.ps1 | iex
```

It asks nothing. If you use Smooth, your settings come along and Smooth starts again if you remove Shellite.

**What that line does.** It runs [`install.ps1`](install.ps1) from this repository, less than a hundred lines you can read first:

1. It downloads `shellite.exe`, `shellite-files.exe`, the licences and `SHA256SUMS.txt` from the
   [latest release](https://github.com/davidValades/shellite/releases/latest), and nothing from anywhere else.
2. It compares the SHA-256 of each file with that list. If one differs, it stops and nothing has been installed.
3. It copies them to `%LOCALAPPDATA%\Programs\Shellite`, adds Shellite to Start and to *Installed apps*, and starts it. Explorer stays.

To read it before it runs:

```powershell
irm https://raw.githubusercontent.com/davidValades/shellite/main/install.ps1 -OutFile install.ps1
notepad install.ps1
powershell -ExecutionPolicy Bypass -File .\install.ps1
```

**Windows may warn you.** The programs are not signed yet, so SmartScreen or Windows Defender can stop them. The sums show that
a download is whole, not who made it. For that, GitHub keeps a record of the commit each file was built from. With
[its command line tool](https://cli.github.com) you can check a file from the release yourself:

```powershell
gh attestation verify shellite.exe --repo davidValades/shellite
```

If the warning makes you uneasy, wait for a signed version. Please do not turn your antivirus off for this.

To sign in without Explorer: *Settings → General → Sign in without Explorer*, or `shellite --desktop on`.

## Explorer always comes back

Nobody should end up without a desktop, so there is more than one way:

- Hold <kbd>Shift</kbd> while signing in: Explorer, for that once.
- Two failed starts in a row: the switch turns itself off.
- Half a minute after signing in, Windows itself checks. If neither Shellite nor Explorer is there, it brings Explorer.
- Quit Shellite, or let it crash three times in a minute: Explorer starts right away.
- Safe mode and other accounts never see any of this. No system file is touched.

Remove it under *Windows Settings → Apps → Shellite*.

## Updates

Shellite tells you when there is a new version, and one click brings it. If the new one does not start, the one before comes back.
Nothing is installed by itself. *Settings → General → Look for new versions* turns even the looking off.

## Known limits

- Virtual desktops: there is no overview yet. `Win`+`Tab` only shows the windows of the desktop you are on.
- The Control Panel and other places that are not on a disk still open in Explorer.
- Bars of other programs that reserve space on the screen.
- Not tried yet: games with anti-cheat, days of use without a restart, ARM64.

## Build it

[Rust](https://rustup.rs) and the Visual Studio C++ build tools.

```
cargo build --release -p smooth-shell          target\release\shellite.exe
target\release\shellite.exe --try              next to the Windows taskbar, no keys taken
```

The file manager is a workspace of its own, see [files/ORIGIN.md](files/ORIGIN.md). `shellite.exe` looks for it next to itself:

```
cargo build --release --manifest-path files/Cargo.toml -p rust-explorer
copy files\target\release\rust-explorer.exe target\release\shellite-files.exe
```

[docs/DESIGN.md](docs/DESIGN.md) says how the bar works, [docs/MODO-SHELL.md](docs/MODO-SHELL.md) (Spanish) how the desktop does.

## Privacy

No telemetry and no account. A few times a day Shellite asks GitHub whether there is a new version; you can turn that off. Everything
else that talks to the network does so only once you switch it on: weather, calendars, GitHub activity and the limits of AI plans.

## Thanks

Shellite stands on the work of others:

- **[Smooth](https://github.com/fursonek/smooth)** by fursonek and contributors, GPL-3.0. The bar, Start, the panels and all of their
  look. Shellite is a modified version of Smooth 0.6.0. If you want the bar and not the rest, use Smooth.
- **[WinRust](https://github.com/HuhDept/WinRust)** by HuhDept and contributors, MIT or Apache-2.0. The file manager, and how to live
  without Explorer.

## Licence

[GNU GPL, version 3](LICENSE). `motion`, `shapes` and `compose` can also be used under MIT or Apache 2.0, as in Smooth.
Weather data by [Open-Meteo](https://open-meteo.com), CC BY 4.0.

Not affiliated with Microsoft, the Rust Foundation or the projects above. Windows is a trademark of Microsoft.
