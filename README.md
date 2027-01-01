> ⭐ If you like the idea, a star helps a lot for more people to discover it. Thank you!

<p align="center"><img src="docs/images/logo.png" width="160" alt="The shell of a crab on top of two blue window panes"></p>
<h1 align="center">Shellite</h1>
<p align="center">Windows 11 without Explorer. A desktop, a bar, Start and folders, written in Rust.<br>And Explorer is always one step away.</p>
<p align="center"><a href="README.es.md">Español</a> · <a href="#install">Install</a> · <a href="#measured">Measured</a> · <a href="#explorer-always-comes-back">Going back</a> · <a href="#thanks">Thanks</a></p>

<img src="docs/images/panels.jpg" width="100%" alt="Start, the home panel, quick settings and the Shellite bar">

> **This page describes 0.3.12, an experiment.** What you can download is under [Releases](https://github.com/davidValades/shellite/releases).
> It is one person's daily computer so far. Expect rough edges.
> It starts next to Explorer. Doing without Explorer is a switch, and it is off.
> The programs are not signed yet ([code signing policy](docs/CODE-SIGNING.md)). Windows Defender has stopped one while it took the place of Explorer.

## What it is

- **The desktop.** Wallpaper, icons, trash, notifications you can answer, startup programs and virtual desktops, without `explorer.exe`. While you drag icons, glass shows where each of them will land or which folder takes them.
- **Snap windows with Drop.** Under *Snap windows*, choose Shellite, Windows or turn snapping off. With Shellite, drag a window to the top edge and release it over a zone. Choose halves, a 60/40 split, thirds, a wide centre or quarters.
- **The bar.** Floating islands instead of the taskbar: apps with live previews and their recent documents, music, timers, clipboard, quick settings, search, USB drives to remove safely and memory cleanup.
- **Settings of its own.** Screens, sound, network, Bluetooth, mouse, keyboard, touchpad, power, accessibility, the lock screen and more, without opening the settings of Windows. A screen change that could leave you without a picture goes back after 15 seconds unless you keep it. Settings also works when it lies across two screens of different scales. [What stays in Windows](#what-stays-in-windows).
- **Folders.** A small file manager with tabs, search and ZIP files that open like folders. Files you select next to each other become one piece of glass in your accent colour. [Open and Save As](files/plugins/rust-explorer/picker/README.md) use the same look.
- **Window effects.** Choose Halo, Mist, Drop, Blind, Flight or Funnel when opening, minimising and restoring windows. If a window is already visible, the effect runs behind it or fades when the window is maximised. The file manager opens from its icon. Effects are off by default and pause during games, in battery saver mode or when Windows animations are off.
- **Repositories.** All your Git projects in one place: README reader, branch graph, Fetch, Pull and Push, commits and side-by-side diffs.
- **Task Manager.** See open apps, search processes and track the last minute of CPU, memory, disk and network activity. It has its own icon. As you drag an edge, the list adapts and the four graphs move into two rows if space is tight.
- **Desktop widgets.** Optional icons for Mail, GitHub and Calendar that only read.

The [guide](docs/GUIDE.md) explains repositories, Task Manager, widgets and the bar in detail.

Without Explorer, these keys belong to Shellite:

| Keys | |
| --- | --- |
| `Win`+`I` | Settings of Shellite |
| `Win`+`Tab` | Your desktops with their windows |
| `Win`+`Ctrl`+`D`, `←`, `→`, `F4` | Add, change and close desktops |
| `Win`+`Z` | Open Drop when Shellite handles snapping. Use the arrow keys to choose a zone and `Enter` to place the window |
| `Win`+arrows | Halves and quarters of the screen, like dragging to an edge or a corner |
| `Win`+`.` | Emojis, faces and signs |
| `Win`+`Space` | Keyboard layout |
| `Win`+`D`, `Win`+`M` | The desktop |

## A closer look

![Selected files as one piece of glass in Shellite's own file manager](docs/images/folders.png)

![The page for the screens in the settings of Shellite](docs/images/settings-display.png)

![The list of projects, with the branches of the selected one beside it](docs/images/repositories.png)

[How the pictures were made](docs/images/README.md). Names, files and accounts in them are made up.

## What stays in Windows

Shellite does not replace everything. These still open the settings or a program of Windows:

- **Windows Update, Windows Security**, your Microsoft account, PIN and fingerprint.
- **Permissions and default apps.** Windows wants you to decide these on its own pages.
- **Languages and region, printers, disk cleanup** and the notification settings of Windows.
- **Parts of a page:** fixed IP, proxy and VPN; the accent colour; text size and colour filters; touchpad gestures with three or four fingers; the clock itself; startup apps of all users or from the Store.
- **Casting to another screen**, and the window for choosing a folder in other programs.

Most of our pages have a button that opens the one of Windows. The Microsoft Store and its apps keep working.
[The full list with the reasons](docs/AJUSTES-WINDOWS.md) (Spanish).

When you choose to sign in without Explorer, Shellite also turns off Windows Search and Widgets. Windows asks for administrator approval once. The change applies to all accounts and can be undone in *Settings → Windows → Apps*. If you refuse, it does not ask again. Settings tells you if Windows allows only one of the two changes. Microsoft does not document support for this option on Windows Home.

## Measured

Lower is better. All of it was measured on a single computer, David's: an indication, not a promise. Figures of different days are never in one table.

**0.3.12: Pending.** It will be measured together with Windows, in the same session.

### 0.3.8 in place of Explorer, at rest

The whole session on 31 December 2026, first with Shellite 0.3.8 as the shell and then with Windows Explorer. Medians of five series of 60 seconds without touching the computer. Lower is better.

| Measure | Shellite | Explorer |
| --- | ---: | ---: |
| Resident private memory, the shell alone | **47 MB** | 109 MB |
| Resident private memory, with Start, Search and Widgets of Windows | **258 MB** | 317 MB |
| CPU of the shell alone, of one core | 0.15% | **0.08%** |
| Disk reads and writes of the shell alone | 0 | 0 |
| Processes of the shell alone | 7 | **2** |

The CPU figures vary more between series than they differ from each other. Other programs kept the computer at about 11% in both halves, so it was not fully idle. It is one computer, David's.
The Windows parts for Start, Search and Widgets stay in memory without Explorer, too. That is why the whole saves about 59 MB and not more.

### Earlier measurements

<details>
<summary><b>0.3.7 “Optimium” vs Explorer</b></summary>

| Case | Shellite | Explorer |
| --- | ---: | ---: |
| Already-open window, folder with 20 files | 61 ms | 281 ms |
| Already-open window, folder with 5,000 subfolders | 68 ms | 282 ms |
| New window, folder with 20 files | 261 ms | 648 ms |
| New window, folder with 5,000 subfolders | 343 ms | 738 ms |

Shellite had no preload and Explorer was already running. These figures come from a single machine, so treat them as an indication, not a general benchmark.

</details>

<details>
<summary><b>29–30 December 2026 (David's PC)</b></summary>

Figures measured on 29 and 30 December 2026 on a single PC, David's: they are a reference for that machine, not a promise for every computer. Lower is better. The bars are to scale within each row.

| Measure | Shellite | Explorer | Multiplier |
| --- | --- | --- | ---: |
| Folder navigation | █ **14 ms** | ████████████████████████ **335 ms** | **24× faster** |
| Resident RAM, the bar | ██ **~20 MB** | ████████████████████████ **206 MB** | **~10× less** |
| Idle CPU | ███████ **0.033%** (full bar) | ████████████████████████ **0.114%** (integrated session) | **3.5× less** |

The bar executable is **4.98 MB** in **0.3.2**.

</details>

<details>
<summary><b>Previous full measurement (28 December 2026)</b></summary>

On 28 December 2026 we tested Windows Explorer and a 0.2.0 build, then Shellite 0.1.1 on the same PC.
The table shows medians. Lower is better. **The 0.2.0 build predates the README reader and the final folder icon.**
Its memory figures exclude the cost of the new reader.

Shellite 0.3.0 has not yet been measured alongside Windows and the earlier versions in the same session.

| Test | Windows | Shellite 0.1.1 | Shellite 0.2.0 (before reader) | Shellite 0.3.0 |
|---|---:|---:|---:|---:|
| Open `Windows\Web` | 590 ms | 176 ms | **131 ms** | Pending |
| Open `Windows\System32` | 657 ms | **210 ms** | 217.5 ms | Pending |
| Show in folder | 708 ms | **207.5 ms** | 229 ms | Pending |
| Open Start | **229 ms** | 261 ms | 260.5 ms | Pending |
| Launch Character Map | 894 ms | **804.5 ms** | 827.5 ms | Pending |
| Copy 1 GiB | 290.5 ms | 245.5 ms | **245 ms** | Pending |
| Copy 2,000 files of 20 KiB each | 13,919.5 ms | 584 ms | **545.5 ms** | Pending |
| Idle private working set | 66.8 MiB | 57.0 MiB | **56.2 MiB** | Pending |
| Idle CPU, share of one core | **0.0050%** | 0.0316% | 0.0283% | Pending |

Folders opened faster with both versions of Shellite. Windows opened Start sooner and used less CPU at rest.
We timed eight openings per case and four runs each for *Show in folder* and each copy. Opening times run to the last
significant visual change. Copies used a warm cache on the same drive and finished when counts, sizes and timestamps matched.
We repeated the 0.2.0 copies after the first series failed to focus the destination window. That repeat used the installed profile.
The other Shellite tests used temporary profiles. We did not check physical writes or compare file contents byte by byte.

Idle figures cover three 60-second intervals with no input. They include `explorer.exe`, `shellite.exe`, `shellite-files.exe`
and `ShellAppRuntime.exe` when running. They exclude Start, Search and widgets. We repeated the 0.1.1 idle run after closing
leftover test windows. We did not measure navigation inside an open window or compare memory after opening 20 folders.

The [benchmark script](bench/bench.ps1) describes the tests. The repository timings below are from a separate run.

| Repositories | |
|---|---|
| Find 34 projects | 33 ms |
| The state of all 34 | 1.6 s, in the background |
| The history of a project with its branches | 88 ms, the slowest 332 ms |

</details>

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

- Changing the resolution, and going back on its own after 15 seconds, have been tried on a real computer. Turning, moving and combining screens, and HDR, passed the check of Windows but have not been tried on real screens yet.
- The Control Panel and other places that are not on a disk open in a window of Shellite with the view of Windows inside.
- Apps from the Store that start by themselves do not start without Explorer.
- Not tried yet: games with anti-cheat, days of use without a restart, ARM64, and bars of other programs on several real screens.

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

[docs/DESIGN.md](docs/DESIGN.md) says how the bar and Task Manager work, [docs/MODO-SHELL.md](docs/MODO-SHELL.md) (Spanish) how the desktop does, and [docs/ESCRITORIO.md](docs/ESCRITORIO.md) (Spanish) covers the optional desktop widgets and OAuth setup.

## Privacy

No account. [Optional statistics](tools/telemetry/README.md) are off by default. In supported builds, Privacy lets you share a random identifier, version and feature switches once a day. CPU, memory and crash indicators are separate choices. A few times a day Shellite asks GitHub whether there is a new version; you can turn that off. Everything
else that talks to the network does so only once you switch it on: weather, calendars, GitHub activity, the limits of AI plans, and the
optional read-only desktop widgets for Mail, GitHub and Calendar (whose OAuth tokens are encrypted locally with Windows DPAPI and only
queried while a widget panel is open).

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
<p align="center">Follow development: <a href="https://x.com/ShelliteWin">@ShelliteWin</a> on X</p>
