# Shellite guide

[Español](GUIA.md) · [Back to the README](../README.md)

The details of what the README only sums up: [repositories](#your-repositories), [Task Manager](#task-manager), [desktop widgets](#desktop-widgets) and [the bar](#the-bar).

## Your repositories

![The list of projects, with the branches of the selected one beside it](images/repositories.png)

*Repositories* lists the projects under `C:\repos`. Projects with local changes or commits to push or pull come first.
Click a project to see its README or its branches. Double-click to enter the folder, or open it in your editor or a terminal.

![A README with headings, a list and a table in the side pane](images/repository-readme.png)

The same pane appears inside a project folder. Shellite remembers your choice and shows branches if there is no README. Drag its left edge to resize it, or double-click the edge to restore automatic sizing.
You can follow links to other Markdown files and go back. Images load from the project, never from the web.

![The history of a project, with the lines of its branches](images/history.png)

Under *Branches*, select *Changes* to see pending edits or a commit to see what it changed.
The cross hides the pane. *… → Git pane* brings it back.
Git itself does the reading, in the background. Looking changes nothing, and it runs no hooks or filters that came with a repository.

![What changed in a file, line by line](images/changes.png)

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

## Task Manager

Task Manager has its own icon in the title bar, on the taskbar and in the window switcher. Drag an edge to see the list and graphs adjust before you release the mouse. In a narrow window the four graphs form a 2 × 2 grid, with read and write speeds below each name.

![Narrow Task Manager overview with four graphs in two rows](images/tasks.png)

![Shellite Task Manager performance graphs in light theme](images/tasks-performance.png)

Open it from the bar's context menu, Start search, the CPU or memory panels, Shellite's `Win`+`X` menu, or `shellite --tasks`. `Ctrl`+`Shift`+`Esc` still opens Windows Task Manager even if Shellite is not running.

- **Overview** groups running apps on the current desktop and asks them to close normally so they can prompt to save your work.
- **Processes** filters by name or PID (`Ctrl`+`F`), sorts by CPU, private memory or I/O and inspects a process before force-quitting it (with confirmation; elevated, critical and protected processes are left alone).
- **Performance** shows the last minute of system CPU, physical memory, busiest disk and network traffic. Press `F5` to pause or resume. Sampling stops while the window is minimised or hidden.

## Desktop widgets

![Optional Mail widget opened beside desktop icons in dark theme](images/desktop-mail.png)

![Optional GitHub widget showing recent repositories in light theme](images/desktop-github.png)

Turn on *Settings → General → Windows → Desktop widgets* to place read-only account icons directly on the desktop (off by default):

- **Mail** (Gmail and Outlook): your last 4 messages in plain text, with an inline reader.
- **GitHub**: recent repositories and requested reviews, with a button to open the repository or pull request on GitHub.
- **Calendar** (Google Calendar and Microsoft Graph): your next 4 upcoming events and their details.

Widgets sit on an invisible grid without permanent cards, swap cells when dragged (`Esc` cancels) and double-clicking empty space hides or restores the icons. Clicking *Show desktop* (or `Win`+`D`) and hovering *Show desktop* to peek at the desktop both keep the bar and desktop widgets visible. Alongside Explorer, widgets run in a bottom-pinned companion layer clipped to their icons so Explorer's desktop and clicks stay untouched, with no injection or hooks.

Accounts connect through the provider's official read-only OAuth flow in the browser. Shellite never sees a password, stores tokens locally with Windows DPAPI encryption, loads data only when you open a widget and cancels work as soon as it closes (no background polling). *Remove from desktop* hides the icon while keeping the linked account; *Unlink account* asks before deleting the local credentials. Try them offline with sample data via `shellite --desktop-demo`, or read [ESCRITORIO.md](ESCRITORIO.md) (Spanish) for OAuth setup and details.

## The bar

Icons animate subtly on hover and close buttons turn red with a rotating cross; *Settings → Appearance → Animate icons* turns the motion off. Game mode can prioritize performance while playing.

In *Settings → Bar → Islands*, drag performance islands together to group them.

Shellite reads the busiest GPU engine and highest available GPU temperature directly from Windows. Shellite uses a CPU thermal zone if identified by firmware.

On supported CPUs, *Settings → Bar → Islands → CPU temperature* offers an optional machine-wide service. Setup requires an administrator and runs the official PawnIO installer if the driver is missing. Standard users can then read temperatures without elevation. Removing the reader affects all accounts and leaves PawnIO installed. [Modules and licenses](../crates/platform/pawnio/README.md).
