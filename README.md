> ⭐ If you like the idea, a star helps a lot for more people to discover it. Thank you!

<p align="center"><img src="docs/images/logo.png" width="160" alt="The shell of a crab on top of two blue window panes"></p>
<h1 align="center">Shellite</h1>
<p align="center">Windows 11 without Explorer. A desktop, a bar, Start and folders, written in Rust.<br>And Explorer is always one step away.</p>
<p align="center"><a href="README.es.md">Español</a> · <a href="#install">Install</a> · <a href="#measured">Measured</a> · <a href="#explorer-always-comes-back">Going back</a> · <a href="#thanks">Thanks</a></p>

<picture>
  <source media="(prefers-reduced-motion: reduce)" srcset="docs/images/dark.jpg">
  <img src="docs/images/shellite-demo.gif" width="100%" alt="Shellite opens a repository, compares commits side by side, drafts a commit, displays the README and opens Task Manager from Start.">
</picture>

<p align="center">Development preview · 25 seconds · <a href="docs/images/dark.jpg">Still image</a> · <a href="docs/demo/README.md">How it was made</a></p>

> **State: 0.3.9, an experiment.** It is one person's daily computer so far. Expect rough edges.
> It starts next to Explorer. Doing without Explorer is a switch, and it is off.
> The programs are not signed yet ([code signing policy](docs/CODE-SIGNING.md)). Windows Defender has stopped one while it took the place of Explorer.

## What it is

- **The desktop.** Wallpaper, icons, trash, `Win` shortcuts, notifications, startup programs and virtual desktops (`Win`+`Ctrl`+`D`, `←`, `→`, `F4`), without `explorer.exe`.
- **The bar.** Floating islands instead of the taskbar: apps with live previews, music, timers, clipboard, quick settings, search, memory cleanup (*Clean…*) and a *Show desktop* button that peeks on hover without hiding the bar.
- **Desktop widgets.** Optional icon-sized widgets on the desktop for Mail, GitHub and Calendar, working both alongside Explorer and in shell mode.
- **Task Manager.** Its own window for open applications, live process search and 60-second CPU, memory, disk and network graphs, while `Ctrl`+`Shift`+`Esc` keeps opening Windows Task Manager.
- **Folders.** A small file manager of its own, with tabs, search, ZIP files that open like folders, and menus styled like the rest of Shellite. [Open and Save As](files/plugins/rust-explorer/picker/README.md) use the same icons, including for supported browser downloads.
- **Repositories.** All your Git projects in one place: README reader, branch graph, Fetch/Pull/Push, reference filter, local staging and commits, side-by-side diffs and commit comparison.

Settings, the Microsoft Store and its apps keep working. Icons animate subtly on hover and close buttons turn red with a rotating cross; *Settings → Appearance → Animate icons* turns the motion off. In *Settings → Bar → Islands*, drag performance islands together to group them. Shellite reads the busiest GPU engine and highest available GPU temperature directly from Windows. Shellite uses a CPU thermal zone if identified by firmware. On supported CPUs, *Settings → Bar → Islands → CPU temperature* offers an optional machine-wide service. Setup requires an administrator and runs the official PawnIO installer if the driver is missing. Standard users can then read temperatures without elevation. Removing the reader affects all accounts and leaves PawnIO installed. [Modules and licenses](crates/platform/pawnio/README.md). Game mode can prioritize performance while playing.

## A closer look

![Start, the home panel and the quick settings over a picture of hills](docs/images/panels.jpg)

![A folder in Shellite's own file manager](docs/images/folders.png)

## Desktop widgets

![Optional Mail widget opened beside desktop icons in dark theme](docs/images/desktop-mail.png)

![Optional GitHub widget showing recent repositories in light theme](docs/images/desktop-github.png)

Turn on *Settings → General → Windows → Desktop widgets* to place read-only account icons directly on the desktop (off by default):

- **Mail** (Gmail and Outlook): your last 4 messages in plain text, with an inline reader.
- **GitHub**: recent repositories and requested reviews, with a button to open the repository or pull request on GitHub.
- **Calendar** (Google Calendar and Microsoft Graph): your next 4 upcoming events and their details.

Widgets sit on an invisible grid without permanent cards, swap cells when dragged (`Esc` cancels) and double-clicking empty space hides or restores the icons. Clicking *Show desktop* (or `Win`+`D`) and hovering *Show desktop* to peek at the desktop both keep the bar and desktop widgets visible. Alongside Explorer, widgets run in a bottom-pinned companion layer clipped to their icons so Explorer's desktop and clicks stay untouched, with no injection or hooks.

Accounts connect through the provider's official read-only OAuth flow in the browser. Shellite never sees a password, stores tokens locally with Windows DPAPI encryption, loads data only when you open a widget and cancels work as soon as it closes (no background polling). *Remove from desktop* hides the icon while keeping the linked account; *Unlink account* asks before deleting the local credentials. Try them offline with sample data via `shellite --desktop-demo`, or read [docs/ESCRITORIO.md](docs/ESCRITORIO.md) (Spanish) for OAuth setup and details.

## Task Manager

![Shellite Task Manager overview in dark theme](docs/images/tasks.png)

![Shellite Task Manager performance graphs in light theme](docs/images/tasks-performance.png)

Open it from the bar's context menu, Start search, the CPU or memory panels, Shellite's `Win`+`X` menu, or `shellite --tasks`. `Ctrl`+`Shift`+`Esc` still opens Windows Task Manager even if Shellite is not running.

- **Overview** groups running apps on the current desktop and asks them to close normally so they can prompt to save your work.
- **Processes** filters by name or PID (`Ctrl`+`F`), sorts by CPU, private memory or I/O and inspects a process before force-quitting it (with confirmation; elevated, critical and protected processes are left alone).
- **Performance** shows the last minute of system CPU, physical memory, busiest disk and network traffic. Press `F5` to pause or resume. Sampling stops while the window is minimised or hidden.

## Your repositories

![The list of projects, with the branches of the selected one beside it](docs/images/repositories.png)

*Repositories* lists the projects under `C:\repos`. Projects with local changes or commits to push or pull come first.
Click a project to see its README or its branches. Double-click to enter the folder, or open it in your editor or a terminal.

![A README with local images, code and links in the side pane](docs/images/repository-readme.png)

The same pane appears inside a project folder. Shellite remembers your choice and shows branches if there is no README. Drag its left edge to resize it, or double-click the edge to restore automatic sizing.
You can follow links to other Markdown files and go back. Images load from the project, never from the web.

![The history of a project, with the lines of its branches](docs/images/history.png)

Under *Branches*, select *Changes* to see pending edits or a commit to see what it changed.
The cross hides the pane. *… → Git pane* brings it back.
Git itself does the reading, in the background. Looking changes nothing, and it runs no hooks or filters that came with a repository.

![What changed in a file, line by line](docs/images/changes.png)

In the *Branches* graph or *History*, **Fetch** updates remote references, **Pull** fast-forwards the branch and **Push** publishes it without forcing.
Use **Ctrl+Shift+F**, **Ctrl+Shift+L** or **Ctrl+Shift+P**, respectively. Pull and Push require an upstream branch.
Check the destination before confirming. These operations use the project's Git configuration and hooks.
For static icons, turn off *Settings → Appearance → Animate icons*.

Open **Branches, tags and stashes** to browse history by reference. A check mark identifies the current branch.
In a narrow window, click *All branches* or the active filter to open the panel.
Press **Ctrl+B** to search by name, then use the arrow keys and **Enter** to choose. **Esc** clears the search and then returns focus to the graph.
Selecting a reference only filters the view. It never switches branches, applies a stash or redirects Pull or Push.
**F5** rereads the local references. Use **Fetch** to update remote branches.

In *Changes*, click **+** to stage a file or **−** to unstage it while keeping your edits.
You can also select a row and press **Space**. **Tab** moves between the list and the message.
**Commit** (**Ctrl+Enter**) records only staged changes. If you edit a staged file again, the two versions appear in separate rows.
**Commit & Push** (**Ctrl+Shift+Enter**) creates the local commit and asks you to confirm the destination before publishing.
If you cancel the push or it fails, the commit stays on your branch.

### Review and compare

Open a file in *Changes* or a commit in *History*. Press **D** to switch between unified and side-by-side views.
**W** ignores whitespace. **F3** and **Shift+F3** jump to the next or previous hunk. Use **←** and **→** to read long lines.
In a commit, **Tab** focuses the file list. Choose a file with the arrow keys and **Enter**, or return to *All files*.
In *Changes*, **Space** stages or unstages the whole file, including any hidden whitespace changes.

Right-click a commit in the graph and choose *Select for comparison*. On another commit, choose *Diff* with both IDs.
The first commit is the base and the second is the target. In *History*, **M** marks or unmarks the base and **C** compares.
**Shift+F10** opens the selected commit’s menu. You can copy the SHA, create a local branch (**B**) or add a lightweight tag (**T**).
Type a name, press **Enter** and confirm, or cancel with **Esc**. The current branch and working files stay unchanged.

> Projects somewhere else? Set the environment variable `SHELLITE_REPOS` to their folder.

## Measured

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

### 0.3.7 “Optimium” vs Explorer

| Case | Shellite | Explorer |
| --- | ---: | ---: |
| Already-open window, folder with 20 files | 61 ms | 281 ms |
| Already-open window, folder with 5,000 subfolders | 68 ms | 282 ms |
| New window, folder with 20 files | 261 ms | 648 ms |
| New window, folder with 5,000 subfolders | 343 ms | 738 ms |

Shellite had no preload and Explorer was already running. These figures come from a single machine, so treat them as an indication, not a general benchmark.

### 29–30 December 2026 (David's PC)

Figures measured on 29 and 30 December 2026 on a single PC, David's: they are a reference for that machine, not a promise for every computer. Lower is better. The bars are to scale within each row.

| Measure | Shellite | Explorer | Multiplier |
| --- | --- | --- | ---: |
| Folder navigation | █ **14 ms** | ████████████████████████ **335 ms** | **24× faster** |
| Resident RAM, the bar | ██ **~20 MB** | ████████████████████████ **206 MB** | **~10× less** |
| Idle CPU | ███████ **0.033%** (full bar) | ████████████████████████ **0.114%** (integrated session) | **3.5× less** |

The bar executable is **4.98 MB** in **0.3.2**.

### Previous full measurement (28 December 2026)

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
