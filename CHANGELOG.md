# Changes

What is under a version here becomes the text of its release, and what the program shows before it updates. So it is written for
those who use Shellite: what they will notice, in plain words.

## 0.3.10

### Windows settings

- Without Explorer, Win+I opens the settings of Shellite. They have pages for sound, network, Bluetooth, screens, power, startup apps, installed apps, the wallpaper and the time zone. Each page keeps a button that opens the one of Windows.
- A change of the screens goes back by itself after 15 seconds unless you keep it.
- Settings can turn off the search of Windows, which Shellite does not use, to save memory. It asks for an administrator, counts for all users from the next sign-in, and can be undone there. It is not turned off unless you do so.

### Writing

- Without Explorer, Win+. opens a panel of emojis, faces and signs, with a search in your language. Win+Space changes the keyboard layout.

### The desktop

- Without Explorer, the icons on the desktop are drawn by Shellite itself. Undo, redo and small pictures of files work there. If its view cannot start, the one of Windows takes over.
- Rest the pointer on an icon to see what kind of file it is, its size and when it was last changed.
- Moving an icon right after the start no longer changes the places of the others when another program had their file open.

### On the bar

- Shellite tells you when your computer joins a network for the first time, and whether it is hidden from others there.
- Without Explorer, Win+Shift+M brings back the windows that Win+M put away.
- A recent document that is a program or a script is shown in its folder instead of being started.

### Notifications

- If a program hangs while it takes your answer, the notification is free again after 30 seconds and keeps what you wrote.

### Files

- Each window needs about 0.8 MB less memory.

### Effects for windows

- With Drop, Blind, Flight and Funnel, the picture of a window ends exactly where the window is. It was a few pixels off, which showed as a small jump at the end.
- The previews of windows on the bar are no longer cut off by a few pixels on the right.

## 0.3.9

### On the bar

- Right-click an app to see its pinned and recent documents and its own tasks. The pin at the end of a line keeps a document in the list, and Windows shows it there too.
- Without Explorer, apps show their progress, their badges and the buttons of their previews on the bar.
- Shellite tells you when a USB device arrives, and you can remove a drive safely from the bar. A drive that is still in use stays, and Shellite says so.

### Notifications

- The buttons of a notification work, and so does its text field, so you can answer a message right there. A click on a notification reaches its app.
- Some apps do not offer this to other programs. Theirs only show buttons that open an address. Lists to choose from, such as the times to snooze, are not shown.
- Without Explorer, programs hear when their balloon was shown, clicked or is over.

### Windows

- Without Explorer, drag a window to a corner to give it a quarter of the screen, or use Win and the arrows one after the other. An outline shows where it will go.
- If you go to another window while one is still on its way back from the bar, the one you went to keeps the keyboard. The other one comes back behind it.
- If Shellite ends in the middle of an effect, the windows it was playing with are put right again.

### Files

- Without Explorer, 7z, RAR, TAR, GZ and CAB archives, saved searches and search links open in Files. A program you chose for one of them keeps it.
- Pictures that OneDrive makes later arrive again once you reopen or refresh a folder, if the part of Windows that announces them has started anew.

### Safer

- Several kinds of wrong messages from other programs that could end Shellite or Files are now refused. Other programs can no longer give Files its internal orders to delete, open a console or close a tab.

## 0.3.8

### Effects for windows

- Settings → Appearance has six effects for windows that open: Halo, Mist, Drop, Blind, Flight and Funnel. None is chosen at first, so nothing changes until you pick one. A click on one shows it right there.
- They also play when you minimise a window or bring it back from the bar or with the shortcuts of Shellite. A switch turns that part off. Funnel only plays then.
- With Drop, Blind, Flight and Funnel, a window that comes back from the bar is ready as soon as its picture has landed, after two to four tenths of a second.
- Drop and Blind set out before the window is there. For that, Shellite remembers where the window of each app was the last time. It does so while any effect is chosen, and only on your computer.
- Nothing plays in games, over full-screen windows, with the battery saver on, or when animation effects are off in Windows.

### The desktop

- Selecting icons with a rectangle now draws it in glass, in your accent colour. High contrast keeps the rectangle of Windows.
- Dragging it takes far less work, and it no longer follows the mouse after you let go somewhere else.
- Icons stay where you put them more reliably: when a screen comes back, when another program is busy with the file of their places, and when you leave.

### Opening and saving files

- With the file window of Shellite, the one of Windows no longer flashes up first in most programs. You may still see it for a moment when a program is slow, or when you choose a folder.
- A program that hangs no longer hides the file window of another one.

### Without Explorer

- Settings, web links, special folders, shortcuts to files and ZIP archives open without it. If you chose Explorer for ZIP archives, they still open there.
- Win+Tab shows your desktops with their windows, and you can move windows between them.
- Win+M shows the desktop, like Win+D. Press it again to bring the windows back.
- Bars of other programs keep their space on each screen, and icons next to the clock no longer depend on Explorer.
- Programs that start with Windows start once, after the desktop is there, and Shellite respects those you turned off. Apps from the Microsoft Store that start by themselves do not start yet.
- If the desktop hangs or cannot start, Explorer comes back by itself, and a short local record says why.

### Less work at rest

- Shellite no longer reads all your notifications with every change Windows makes to its list. It does when one comes or goes, and every few minutes to be sure.
- The meters on the bar are painted when a number changes noticeably. Small changes can take about ten seconds to show, and temperatures a little longer.
- Reading a README uses less memory, and closing it gives that back.

## 0.3.7

### Optimium

- Files starts drawing your folders sooner, even when it needs to open a new window from scratch. It prepares the first icons while it builds the window.
- When a window is ready in the background, Shellite can send a folder straight to it. This saves a separate launch each time you open a folder from the desktop.
- Opening a folder in dark mode no longer flashes white while the list appears.
- The bar does less work when redrawing its indicators, and Shellite reads your settings only once at startup.

## 0.3.6

### See your changes on the bar

- In Settings → Bar → Edit, the bar now follows your changes as you drag. Drop an indicator into a group to join it, or drag it into a gap to give it its own island.
- Click the minus sign in the top-left corner of an indicator to hide it. The buttons use a softer shade of your accent colour and disappear while you drag.
- Choose Finish editing to save your layout. Choose Cancel or press Escape to restore the previous layout, including any indicators you hid.

## 0.3.5

### Performance islands

- In Settings → Bar, grouped performance indicators now share a smooth capsule with subtle dividers, while separated indicators sit as distinct circles with clear space between them.
- Dragging an indicator into or out of a group still stretches and pinches a liquid bridge smoothly, and the destination ring only appears when dropping would move it to a new slot.

## 0.3.4

### Performance islands

- Editing, grouping and separating performance islands now happen inside one Edit mode in Settings → Bar. Outside Edit mode, the preview stays calm and nothing moves by accident.
- Click any icon in a group to select that exact icon and separate it with the Separate button underneath, or press Space. Dragging an icon onto another group merges them with a live liquid preview, and dragging into an open gap detaches it into its own island.
- Use Finish editing to apply all changes at once, or Cancel / Escape to discard them.

### Idle efficiency

- Checking Windows notification and agent databases now reads file attributes without opening database contents, reducing idle overhead.
- Start skips drawing and resolving custom icons for app tiles outside the visible scroll strip.

## 0.3.3

### AI limits

- The six-dot drag handle now sits to the left of each account name in Settings → AI limits.
- As you drag, the account follows the pointer and the other rows move aside to show where it will land. Release to save the order or press Escape to cancel.

## 0.3.2

### Reorder AI accounts

- In Settings → AI limits, drag an account to its new position. A line shows where it will land. The bar and the limits panel follow the order you choose.
- You can also click one account and then another, or use Enter or Space to pick up and place an account. Press Escape to cancel.
- Accounts that are temporarily unavailable keep their saved positions.

## 0.3.1

### Performance and notifications

- New windows start reading the folder while the file manager builds the view. Preloaded windows pick up changes to the hidden files setting when you open them.
- The file manager loads thumbnails when you need them and frees their memory when you return to Details view.
- Minimized windows pause background work and refresh when you restore them. Changes to the contents of an existing file can take up to six seconds to appear in a background window.
- The bar redraws less often while idle and skips network readings when the network indicator is hidden.
- If the Windows notification database is unavailable, the notification count can take up to six seconds to update. Opening the panel requests a fresh count immediately.
- Shellite packs icons, animations and translations more tightly to make the download smaller.

## 0.3.0

### Performance islands

- In Settings → Bar → Islands, drag CPU, memory, GPU and temperature indicators together to group them. Open a group to see its live charts side by side.
- The GPU indicator shows the busiest engine. The thermometers show the latest CPU and GPU readings when your hardware provides them.
- On supported PCs you can install an optional CPU temperature reader for all accounts. Setup requires administrator access and may install PawnIO.
- Game mode has its own gamepad indicator and can favour performance while you play.

## 0.2.10

### Icons

- Slowed icon animations to 460 ms (360 ms in Calm style) across the bar, panels and file manager so each gesture reads clearly.
- Restored the classic wide Wi-Fi icon shape while keeping the progressive signal animation up to the active level.
- Added a short hover cooldown and layout-shift tolerance so icons do not repeatedly re-trigger while moving across or resting on the bar and file manager.

## 0.2.9

### Icons

- Redesigned 104 icons across the bar, panels, Task Manager, file manager and Git views with single-shot 300 ms animations on hover and click.
- Status icons reflect their real state during motion: Wi-Fi animates up to the active signal level, volume animates only the active sound waves, and battery fills up to the current charge.
- Turn off *Animate icons* in Settings → Appearance to keep all icons static.

## 0.2.8

### AI limits

- Use the arrows next to each account in Settings → AI limits to change the order on the bar and in the panel. Shellite remembers the order when you restart.

## 0.2.7

### Open and Save As

- Shellite can now show its own Open and Save As windows for standard file dialogs, including browser downloads. Change the name, folder or file type, or create a folder with Ctrl+Shift+N. The app still handles the download and any overwrite prompt.
- The sidebar, toolbar and file list use the same icons as the file manager, including the option for coloured sidebar icons.
- Choose *Windows dialog* to return to the app's original window. Turn the selector off under *Settings → General → Windows → Open and save with Shellite*.

## 0.2.6

### File manager

- Repositories now has a Git branch icon in the sidebar and the More menu. Hover over Repositories in the sidebar to see the branch grow once. The icon stays still when animations are off.

## 0.2.5

### Notifications

- Notifications now drop down from the top centre of the screen like a notch attached to the top edge, leaving the pill free for the greeting, music and timers.
- Hover over a notification to keep it on screen, click to open it, or right-click or press × to dismiss it. When the bar is placed at the top and visible, notifications clear the bar.

## 0.2.4

### Desktop widgets

- Optional desktop widgets for Mail, GitHub and Calendar, rendered with Direct2D and true per-pixel transparency over any wallpaper.
- Toggle or close each widget individually from its own Shellite right-click menu, the bar context menu, or Settings → General.
- Customise widget size (Small, Medium, Large), style (Minimal, Glass, Card) and label visibility globally or per widget.
- Drag widgets with a live floating preview and rounded snap-target guide, with Escape or right-click to cancel.

### Desktop and Bar

- Hover the Show Desktop button on the bar to peek at the desktop without hiding the bar; clicking keeps the bar visible and restores your windows cleanly.

### File Manager and Git

- Compare Git commits and navigate split diffs directly in the file manager.
- Faster folder window opening and inline diff highlighting.

## 0.2.3

### Appearance

- Hover over a close button in window previews, panels or Task Manager and the white cross turns a quarter turn as the red background appears.
- The close button in the file manager's Git sidebar now animates too. Turn off Animate icons in Settings → Appearance to keep the red highlight without the rotation.

## 0.2.2

### Git

- Fetch, Pull and Push in the Branches pane and the History tab, or with Ctrl+Shift+F, Ctrl+Shift+L and Ctrl+Shift+P. Pull only fast-forwards and Push never forces, and Shellite shows the destination before contacting the remote.
- Browse local branches, remotes, tags and stashes in History, or press Ctrl+B to filter references by name. Selecting a reference filters the commit graph without switching branches, applying a stash or touching your files.
- Stage and unstage individual files in Changes with + and −, or press Space on the selected row, while keeping your working edits intact.
- Write a commit message and run Commit (Ctrl+Enter) or Commit & Push (Ctrl+Shift+Enter) directly from Changes. If you cancel or cannot push, the local commit stays on your branch.
- The new Git buttons animate on hover and stay static when Animate icons is turned off under Settings → Appearance.

### Appearance

- Close and delete buttons across window previews, panels, settings, notifications, tasks, calendar events, saved clips, timers and folder tabs now turn red with a white cross on hover. Cancel and clear-search buttons keep their neutral style.

## 0.2.1

### Task Manager

- Right-click the bar and choose Task Manager, or search for it in Start. Ctrl+Shift+Esc still opens Windows Task Manager.
- Overview groups the applications on your desktop. Close an application here to give it a chance to ask you to save your work.
- In Processes, search by name or process ID, sort by resource use and inspect a process before ending it. Forcing it to quit can lose unsaved work.
- Performance shows the last minute of CPU, memory, disk and network activity. Press F5 to pause or resume the graphs.
- Task Manager runs in its own window and stops collecting samples while minimised.

## 0.2.0

### New

- Repositories: all your Git projects under `C:\repos` in one list. What has something pending comes first.
- Click a project to see its README or branches. Double-click to enter the folder, or open it in an editor or terminal.
- The same pane appears inside a project folder. Shellite remembers your choice and shows branches when there is no README.
  Drag its left edge to make it wider or narrower; a double-click goes back to the automatic width.
- Follow links between Markdown files, go back or open the project website. The reader loads pictures from the project only.
- Under Branches, see pending changes or select a commit to see what it changed. The graph shows where branches split and meet.
- Looking at a repository never changes it, and never runs a program that came with it.
- Several desktops when Shellite is your desktop: `Win`+`Ctrl`+`D` makes one, `Win`+`Ctrl`+`←` and `→` switch, `Win`+`Ctrl`+`F4` closes
  the one you are on and hands its windows to its neighbour. `Win`+`Tab` shows the windows of the one you are on.
- If Shellite ends or fails, the windows of the other desktops come back, all on one desktop.
- A cleaner bar in the folders: cut, copy, paste and the rest are in the menu.
- The folders look like the bar now. Light or dark, the colour and the transparency under Settings change them too, also those that
  are open. Whoever has picked a theme of their own in a folder keeps it.
- They also speak the language you pick in Settings, and everything about Git is in it. Italian, Hungarian and Vietnamese are still
  missing in the folders, which stay in English there.
- The menus of a right click, on the desktop and in the folders, look like the rest of Shellite, and so does the box for a new name on the
  desktop. What other programs add to them is still there.
- So do the questions before something is deleted or the recycle bin is emptied. What cannot be taken back is red, and Enter does not do it.
- When a name is taken you decide before anything is copied: leave it out, replace it or keep both, for one file or for all of them.
- The same goes for what is too large for the recycle bin, for a new name that is taken, for dragging with the right button, for the
  checksum of a file, for shutting down and for removing Shellite.
- Icons move a little when the pointer is over them, in the bar, its panels and the folders. *Settings → Appearance → Motion* turns that off.
- *Clean…* in the memory panel lists the open programs. It closes those you tick, as their X would, and says how much memory came free. It
  never forces a program to close: one that asks whether to save stays open, and you are told. It deletes no files, and remembers what you
  ticked.

### Changed

- `install.ps1 -ReplaceExplorer` goes all the way: Explorer and the taskbar leave at once, and Shellite is your desktop, also after signing
  in. Without it everything stays as it was: Shellite starts next to Explorer.
- Folders with thousands of files open faster, and those that lie open in the background do less.
- The bar does less while nothing happens. It paints the processor, the memory, the disk, the network and the temperatures only when
  what you see of them changes, and each on its own.

### Fixed

- Without Explorer nothing could be dropped on the desktop, and its icons could not be moved. Both work, also on a folder, on the
  recycle bin and with the right button.
- In a menu, the first press of the arrow keys chose nothing. It takes the first line now.
- When a file cannot be deleted because another program has it open, it says so.
- Closing the terminal after installing without Explorer could also end the part of Shellite that brings the desktop back after a crash.
- After an update, the next folder could still open in the version before.
- Projects showed nothing with a Git older than 2.45.
- After installing over a running Shellite, every folder opened slowly until the next sign-in.
- Windows shows the name and the version of the file manager, under Properties and in the task manager.
- The file manager and the imported Explorer pin now use the folder icon with the Rust gear. Your original Windows shortcut stays as it was.

### Measured

On one PC, the 0.2.0 build opened `Windows\Web` in 131 ms against 590 ms for Windows Explorer. At rest it used 56.2 MiB
of private working memory against 66.8 MiB. Windows opened Start sooner (229 vs 260.5 ms) and used less CPU at rest
(0.0050% vs 0.0283% of one core). These medians predate the README reader and the final icon. Both READMEs give the
full comparison with Windows and 0.1.1. The reader's 5% memory target remains unverified.

## 0.1.1

### New

- One file manager, Shellite's own. The installer asks nothing any more.
- Shellite tells you when there is a new version, and one click brings it, also when it is the desktop. If the new one does not start,
  the one before comes back. You can turn the looking off under Settings → General. Whoever comes from 0.1.0 has to turn it on there.
- An update brings the file manager along, not only the bar.

### Fixed

- Leaving Shellite after it had shown its mark, as it does at the first start, could end like a crash. Then it came back by itself.

### Changed

- rustyfiles and its Ferry are no longer part of Shellite. If you chose it in 0.1.0, folders open in Shellite's own file manager now. If you
  want to go on with rustyfiles, get it from its own page; what 0.1.0 has brought goes away when you remove Shellite.

## 0.1.0

The first version of Shellite, on top of Smooth 0.6.0. **It is an experiment**: so far it has run on one computer. It starts next to
Explorer, and doing without Explorer is a switch that is off. The programs are not signed, so Windows may warn about them.

### New

- Signing in without Explorer: a desktop with wallpaper, icons, trash, startup programs, notifications and the usual keys.
- Several ways back to Explorer, some of which do not need Shellite at all.
- A file manager of its own, and rustyfiles in its place for those who want it. Its next window is ready before you ask for it, and
  many small files are copied much faster.
- An island for temperatures and fans.

What follows is the history of Smooth.

## 0.6.0

### New

- Smooth speaks 16 languages: English, Czech, German, Spanish, French, Italian, Hungarian, Polish, Portuguese, Vietnamese, Turkish,
  Russian, Japanese, Korean, and Chinese in both ways of writing. It follows the language of Windows, or the one you choose under
  Settings → General.
- "Dentist tomorrow 3pm" works in all of them, and so does a timer. Smooth also understands the languages of the keyboards you have
  installed.
- A button in the corner shows the desktop, and a second click brings your windows back. Turn on "Show desktop" under Settings → Bar →
  Islands. It can be dragged along the bar like the others.
- Win and Alt+Tab can open Smooth in full-screen games too. They follow what you chose under Settings → Shortcuts.
- Win+N opens the notifications, Win+Ctrl+V the volume of each app, and Ctrl+Esc opens Start.
- The clipboard list has a button that clears everything you did not keep, and buttons to copy, keep and delete on the chosen row.
- The limits of Claude can come from the Claude app, without Claude Code. Choose it under Settings → AI limits.
- A click on the cover or the title of a song opens its player.
- Alt+Tab shows a picture of minimized windows.
- Your own events count down in the pill, not only those from calendar links.
- The list of Wi-Fi networks has a button to look again.
- Every download comes with a checksum and a proof that it was built from the public code.

### Better

- The settings stay open next to other windows, so you can look something up while you change them.
- Login codes from notifications are not written to the disk, unless you keep one. Those that older versions kept there are removed.
- Notifications are read only while something shows them, and only when there are new ones.
- The bars of the player follow the music, also when it is quiet or plays on another output.
- Live wallpapers keep moving while a panel is open.
- Panels leave the disks and the power settings alone until something shows them, so they open faster.
- Search finds names with more accents without typing them, and knows more kinds of web addresses.
- Chinese, Japanese and Korean text is drawn inside the field while you compose it.
- Removing Smooth leaves nothing behind that it added elsewhere.
- The language no longer depends on your region. With Windows in English, Smooth is in English.

### Fixed

- The Start menu of Windows should no longer open together with ours. That happened with games like Counter-Strike 2, on a busy PC, and
  next to PowerToys. If it still does for you, tell us in which game.
- Start opens only when Win was pressed alone, not after a longer shortcut.
- The taskbar of Windows hides also when Smooth starts before it. A restart of Explorer is no longer held up, and icons in the background
  come back after it.
- With space reserved for the bar, windows end where it begins again.
- The bar stays while the menu of an icon in the background is open. Their menus open next to them, and a double click reaches them.
- Notifications of Windows make their sound again.
- Smooth joins WPA3 and older WPA networks, and keeps a saved network when joining fails.
- The brightness of a laptop screen is right on battery, and quick settings notice the charger and waking up.
- Previews of windows come back after the graphics driver was reset.
- A window closed in Alt+Tab no longer leaves a gap, and a last row that is not full stands in the middle.
- "Draw on it" opens the picture in newer versions of the Snipping Tool.
- Space on a button no longer types a space into the search field as well.
- Cleared notifications stay cleared.
- The pill names only programs that really use the microphone.
- The limits of Codex come from the newest session of the account you use.
- Events that repeat once a quarter, every two weeks or on extra dates show on the right days.
- Login codes that look like a year are found, and telephone numbers are not taken for one.
- The calculator reads 5,000 as five thousand, and a price is no longer taken for a time.
- A copy of more than 500 files is kept whole.
- "Run as administrator" keeps what a shortcut hands to its program.
- Steam games are in Start once, not twice.

More than fifty people made this version. For the languages, thank you @AlexBrin, @ltwpzhg3794-cmyk, @NikolaJyun, @giorno3247, @nazunamoe,
@networkchannel, @pavelsiller, @ardakrt, @aquirozdev, @DeadforKen, @miguepaintball, @VitorAf0nso, @luh3o, @recn1, @23xjzjdfqif123175,
@Carpethuret and @Taekominami! For everything else, thank you @4i8, @9050nasser, @AakashMutum, @adityasinha-4real, @akashsaladi,
@benoitzelsmann, @BlackSoul1337, @CJKaufman, @cremedebacuri, @Danielxpj, @daviddimi, @demacrook, @DizaDesire, @dxrk666, @fransobral,
@GOLDSTEALTH, @Hasher95, @Incognito391, @Istiak-ahamed, @lemon079, @lunar-me, @mirpri, @MMETehrani, @Normolo, @p4c1f1cu5, @pyrosensei,
@RevKM, @rudycelekli, @saltlake002, @ssh-gaurav, @uqruu8, @vijaydotin, @vladimirdeynichenko, @VoolFI71, @webtools-dotcom, @X1nDi, @Xiasts,
@yrCodem, @yuvrajsarvaiya505-lgtm, @damian5602, @melkor2193 and @brnmadalena, and everyone who wrote down what went wrong!

## 0.5.0

### New

- Icons of programs in the background can be pinned to the bar. Choose "Pin icons" in quick settings, or go to Settings → Bar → Tray
  icons.
- With a bar on every screen, each can show only the apps that have a window there. It is "Open apps" under Settings → Bar.
- Panels can float beside the bar, so nothing on it moves when they open. Turn on "Floating panels" under Settings → Bar.
- The preview of a player has buttons for previous, pause and next, and they reach that player and no other.
- The volume of each app is one click away: the arrow next to the volume in quick settings.
- The size of the app icons on the bar can be chosen, from 16 to 32 pixels.
- A middle click can close an app instead of opening a new window. There is a switch for it under Settings → Bar.
- The disk island can show how busy the disk is instead of the free space.
- The accent can be the one of Windows. That also follows programs with moving wallpapers when they set it.
- The brightness of a screen that shows HDR can be changed.

### Better

- Search finds files on all disks when Windows is set to index them.
- New programs show up in Start within seconds, and uninstalled ones leave it.
- A click on a notification opens what it is about when the program says where that is.
- The bar steps aside for more games, not only those from Steam.
- Another tab or another page of the settings changes only what is new, and the rest no longer blinks. Changing a colour or a size no
  longer takes you back to the top of the page.
- Icons in the notification area are sharp.
- A picture of the wallpaper stands in for the glass on Windows 10, and the icons there are no longer empty boxes. Smooth is still made
  for Windows 11.

### Fixed

- SourceTree and other programs that show their progress on the taskbar no longer crash at their start.
- Menus of icons in the background stay open, and the bar no longer covers their last entries.
- Pinned profiles of Chrome and Brave have their own icon, open, and keep their windows to themselves.
- The bar comes back over maximized windows that draw their own title bar.
- Programs that dim the screen or draw on it no longer make the bar go away.
- Alt+Tab goes to the previous window even when the pointer lies over another one.
- Turning off the bar on other screens no longer crashes Smooth when the settings are open on one of them.
- A laptop beside a bigger screen has its brightness back, and a screen that cannot be dimmed no longer dims another one.
- Events made in other time zones show at the right time. Events on weekdays stay away from the weekend, and those that give their length
  have one.
- "timer 1.5h" runs for an hour and a half, not for fifteen hours.
- A screenshot flies into the pill once, not twice.
- The preview of a colour stays in sight while you pick it.

Most of this was made by people who joined in since the last version. Thank you @yanexx01, @W4L0KI, @marotherwise, @ardakrt, @till-tus,
@AetherLapse, @usopp-sama, @VitorAf0nso, @desmonub, @juminai, @MihCWats, @samu-el, @Kukzze, @yrCodem, @uqruu8, @arex6240,
@Jnyananjan, @dlndaii, @n3vzery, @electr0x0 and everyone who wrote down what went wrong!

## 0.4.1

### Fixed

- Maximized windows end where the bar begins. The space for the bar was not kept before, so it covered their edge.
- Pinned programs like Steam and Proton VPN have their icon back, and open with a click.
- Icons of programs in the background stay in the list. Some of them, Proton VPN for one, were gone after a moment.
- Windows of programs that run as administrator come back when you click them on the bar.
- Pins keep the order they have on the Windows taskbar, also when some of the programs are open already.
- Smooth no longer closes right after its start on some versions of Windows when there are a few notifications.
- The bar no longer waits for the Windows taskbar to answer. That could make it hang, most of all on older versions of Windows 11.
- Events that repeat every month show all their dates, and "the second Tuesday" or "the last working day" are understood.

### Better

- Win+B goes to the icons of programs in the background. The arrow keys move between them, and Shift+F10 or the menu key opens their
  menu.

Most of this comes from people who found the cause or sent the fix. Thank you @sakazux, @sh-ayu, @pyrosensei, @pabloescobar-reborn,
@sivasaiboggu and @MortezaFp!

## 0.4.0

### New

- Win+V opens what you copied: texts, links, colours, files, and pictures large enough to see. Type to search, and Enter puts it
  right where you were typing. What you need often can be kept for good.
- A screenshot flies into the pill and waits there for a few seconds. Drag it into a chat or a folder, or point at it for a closer
  look and draw on it. It goes away by itself and stays in the list. If you would rather not see it, there is a switch under
  *Settings → Notifications*.
- Everything in the list can be dragged out into any program.

### Better

- The bar no longer comes out over a game or a video in full screen when the pointer gets to the edge of the screen.

## 0.3.1

### Better

- A program started from Start, from search or from the bar has the keyboard at once. Before, you often had to click into it first,
  most of all with browsers.

## 0.3.0

### New

- The menu of an app in Start and in search opens the location of its file, and uninstalls it after a question. Apps from the Store
  also have a way to their settings there.
- The menu of an app on the bar opens the location of its file too.

### Better

- Menus over a panel are frosted, so that the text under them no longer shines through.

## 0.2.0

The first version to download, and the first that can replace itself with the next one.

### New

- Smooth looks for new versions. The pill says when there is one, a click shows what is new, and one more click brings it. If the
  new version does not start, the old one takes its place again.
- Windows can be moved by dragging their preview out of the bar, also to another screen.
- The agents of T3 Code can speak up in the pill when they need an answer. It is off until you switch it on under Notifications.
- Apps found by searching can be pinned to Start.

### Better

- Alt+Tab lays windows out wider than tall, so two or three of them are next to each other.
- A bar that hides comes back faster, and spreads out from where the pointer is.
- AI limits take less room: small rings on the bar, everything else after a click.
