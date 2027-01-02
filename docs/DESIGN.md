# How Smooth works

This is the map: what the parts are, which rules hold them together, and the reasons that cannot be read from the code.

## Rules

1. **The taskbar can always be brought back.** Everything that touches it is written so that the program may die on the next line.
2. **Nothing runs when nothing happens.** The program sleeps in `GetMessageW`. There are no frames, no polling for things that can
   announce themselves, and what must be polled (processor load, for example) is polled only while it is on screen.
3. **What moves is moved by the compositor.** The program says where things should end up; Windows' own compositor gets them
   there, on its own thread and at the refresh rate of each screen. A busy program does not make a movement stutter.
4. **What can be decided without Windows is decided in `core`** and has tests.
5. **No guest code in other programs.** No injection, no hooks inside other processes, no changed system files.

## Crates

```
motion   springs; no dependencies            ┐
shapes   colours, palettes, rectangles       ├ MIT or Apache-2.0, usable on their own
compose  glass, text, small moving parts     ┘
core     settings, dates, search, parsers, which button belongs to which window
platform windows, keys, sound, media, network, notifications, taskbar, tray
shell    state, views, input, and the loop that ties them together
```

`compose` knows nothing about the shell, `platform` draws nothing, and `core` has no Windows in it.

## One screen

Each monitor has a pair of windows covering all of it:

- the **showing** window has no redirection bitmap, holds the tree of visuals and lets every click through;
- the **input** window is invisible and has a region cut to the islands and panels, so clicks elsewhere reach whatever is below.

One pair per screen, however many islands there are, is what makes a pill able to grow into a panel without any window being
resized. With *Floating panels* enabled, the same pair draws the panel separately and leaves the islands in place.
Neither window ever takes part in Alt+Tab, Win+Tab or “show desktop”.

Above the painted content come live window pictures from the window manager (`compose/thumbs.rs`).

## Glass

A `Glass` is a backdrop, a tint, a rim, a shadow and content. All of them are tied by expressions to **five numbers in one property
set**: x, y, width, height, corner radius. The springs run on those numbers. The parts cannot drift apart while the shape
changes, because none of them has a size of its own.

Three backdrops: *live* (blurred windows behind, from the host backdrop brush), *wallpaper* (a blurred picture painted once, the
cheapest that still looks like glass) and *solid* (also used when Windows is told to show no transparency).

The live backdrop shows what is behind the *window*, never the glass below in the same window. So a menu, which opens over panels, has a second
blur between backdrop and tint that takes care of those (`Glass::over`).

What is selected, and the rectangle that selects, are glass of another kind: a small picture in nine parts, without anything live behind it.
`files/look/src/glass.rs` makes its pixels. The bar hands them to the compositor, the folders and the icons of the desktop draw them with
`AlphaBlend`. What touches is one piece: a side that goes on in its neighbour is cut off past the edge, so whoever changes one item repaints
the ones beside it. The sheets are tuned so that text on them keeps a contrast of 4.5 with any accent, under the rectangle too; a test holds
that. With a contrast theme the folders draw as before. The shell takes the four colours of the theme
(`Palette::contrast`), without glass, and `Painter::fill` adds an edge to whatever has the colour of the window.

## Movement

`motion` describes springs by angular frequency and damping, and keeps an exact model of each one that runs. When a movement is
interrupted, the model supplies the position and the velocity at that moment and the next spring starts from there. This avoids asking
the compositor, whose answer would be a frame old.

Measured, because the documentation says otherwise: what the Windows spring animation calls `Period` is `1/ω`, not the time of one
oscillation.

Three things move on layers of their own, so that they never have to know about each other:

- An island sits in a *carrier* (`compose/play.rs`) that takes it over the edge of the screen and back. All islands set out from the pointer: the delay grows
  with the distance to it, and what is close starts smaller and is damped less, so it swings further. That is why the bar looks fullest where the
  pointer is. A carrier that is called back halfway turns around where it is.
- An app icon is two visuals. The outer one glides along the bar and grows under the pointer, by an expression; the inner one is squashed by a click
  and hops.
- The highlight of a button is squeezed, and a round light clipped to the button spreads from the click. It is thrown away afterwards.

To put a moving value somewhere *at once*, start an animation of a millisecond (`glass::put`). Stopping the old one and setting the value looks right
and is wrong now and then: the compositor skips a value it believes to be there already, and does not know where an animation has left it.
For the same reason a spring from a value to the same value is not started at all.

If Windows is set to show no animations, values jump and only short fades remain.

## Windows of programs

`crates/shell/src/effects.rs` decides what plays when a window opens, is minimised or comes back; `compose::Passage` draws it.

A window of another program cannot be hidden for a moment. Cloaking it is refused, and making it transparent waits for the
program: 70 ms with one that was busy for 60, and no effect at all while it did not answer. So the windows are never touched. Glass
and light are drawn above them, in the overlay of the bar, and the picture that flies or folds is the one the window manager has
of the window (`Thumbs::fly`). The only thing told to Windows is to leave out its own movement for 0.7 seconds, which waits
for nobody.

Glass that sets out before the window needs to know where to go. `core::places` keeps the last place of the window of each app and how
long it took to come. After twice that time the glass goes back to the icon. Apps that need longer than 1.2 seconds get no pane; a drop
waits above their icon.

New windows are heard of through the hook that is there anyway, and only with an effect chosen (`wins::OPENED`). There is one
appointment for what comes next (`Tick::Effects`) and none when nothing plays.

For the same reason nothing may cover a window that can be seen already: glass over it and the window again would be a flash. But every
opening has its effect, and there are three ways to it.

- Glass that lay over the place before the window came goes on as it was (`Passage::covers`).
- A window that is there first stays as it is. What comes out of the bar goes in behind it: it is drawn above, like everything of
  ours, with the window cut out of it (`Stage::beside`, `Passage::slip_behind`). A window that leaves no room between itself and
  the icon, as a maximised one, has it above, never more than half opaque.
- Our own file manager can wait, and says so (`platform::arrive` and `arrive.rs` in its `ui`). Its window opens as always, has the
  keyboard and takes clicks, but is as good as clear: 1 of 255, since clicks fall through a window with nothing to see. The shell
  hears of it by a message, plays what it plays when a window comes back, and makes the window opaque under the last picture.
  Without an answer within 120 ms, or 200 ms after the time in the answer, the window does that itself. It looks for a mark on the
  window of the shell first, so without an effect nothing of this happens.

Only less movement, a game or something else that fills the screen, and windows that are not those of an app go without. Windows tells
us of apps from the Store by uncovering them, as it does with every window when somebody goes to another desktop. So only a frame of
the Store that was never seen before counts as new.

A minimised window has to stay hidden until its picture is there, or both would be seen. It is brought back after about 205 ms, after
390 ms with the funnel. Mist dissolves the picture in place and asks for the window immediately. Any other action on a window brings it back at once.

When it comes back, the window manager throws its picture away, and there is nothing in the window until the program has painted.
So the last picture is frozen (`FREEZE` in `Thumbs::fly`) and lies above the window for at least 150 ms before it fades. Everything
on the screen waits for a frame for each frozen picture. That is why the 8 strips of the funnel are live ones, and one frozen picture
takes their place when they have unfolded. Their sides are slanted, so 8 look like a curve. There were 48 straight ones once.

These pictures are solid even if the window lets something through. They turn solid and clear again within 90 ms.

Somebody may go to another window in that time, and then that one keeps the keyboard. A change of the window in front does not say so:
Windows makes one by itself when the one in front closes. `Coming::look` wants a click on that very window or the Tab key as well.

Both states are marked on the window itself (`platform::still`), with the process that did it. When that process is gone, the guard, the
supervisor or the next start undoes them. Marks of a copy that still runs are left alone. A window that takes no mark, such as one of
a program that runs as administrator, keeps the movement of Windows.

The last picture has to lie exactly on the real window. Two things see to that. A spring is cut off while it is still up to 2 percent
away, so `passage::way` spreads that over the whole way. And the picture of a window begins with its invisible edges, although its size
leaves them out, so `thumbs::part` skips them. A test compares the last picture with the window pixel by pixel.

The whole of it runs in a test that starts the shell on a private desktop. It needs an empty folder:
`SMOOTH_HOME=<folder> cargo test -p smooth-shell every_effect -- --ignored`.
`nothing_flickers` in place of `every_effect` films every effect on such a desktop, with windows that are slow, clear or maximised, and
looks for holes, flashes and a window manager that stands still. With a folder in `FILM_OUT` it keeps the pictures. Closing hides the
window as a program that stays in the tray would, so the very same window can open again. Only Halo draws anything on close.

`every_opening` films windows that open at once, soon, late, maximised, translucent, unasked and two in a row, `FILM_ROUNDS` times each.
It wants to see the effect every time, and no frame in which a window is covered again. With the path of the file manager in
`FILM_FILES` it opens that instead, with and without one that waits, and says when its window can be used and when it is opaque.

For timings, add `--nocapture` after `--ignored`. Set `FILM_PACE=3` for three rounds without the camera, and `FILM_SCREEN=1` or
`2` for the first or second screen. It measures the time spent starting the effect, the longest turn of the main loop, and the
intervals between returns from `DwmFlush` on a separate thread. The two counts estimate how many refresh periods those gaps
would miss at 60 and 144 Hz. A private desktop does not present to either display. Check actual frame delivery on screen.
`measure_shell` in the examples of `platform` compares what builds and settings cost at rest.
It names the thread behind every read and write. Now and then there are some: 23 reads of 90 KB in all by `notifications`, each time
Windows has written to its own list of them (`notify::listed`). That happens with and without effects.

### Our colours around them

Off at first. `shell/frames.rs` decides which windows get them, `platform/frames.rs` asks Windows for them with `DwmSetWindowAttribute`:
the colour of the line, round corners, and the colours of the title bar. Nothing enters a program, and no style of a window changes. There are
no cases for single programs either. [docs/demo/marcos](demo/marcos/README.md) has the table of what works where.

A program that draws its own title bar gets the line and the corners only. Windows does not tell which colours a program has chosen, so one pixel
of the title bar is looked at before its first change and before every later one. If the colour is somebody else's, it stays. Corners can be
read, so those a program has chosen stay too. **The line cannot be read. A colour a program has given to its own line is lost**, until it sets it
again: switching off gives back the one of Windows. The dark title bar and the material behind windows belong to the programs and are left alone.

Games, windows that fill a screen and the apps in `look.frames_except` are left out. A window that takes no mark, such as one of a program that
runs as administrator, is not touched at all.

It hangs on what is heard anyway: a window came, went, was minimised or got the keyboard, or the colours changed. Only differences are written, each once.
There is a thread for it while it is on, which waits in between, and none while it is off. The marks are like those of the effects: when Shellite has
ended without tidying up, the guard, the supervisor or the next start gives the windows back to Windows.

`cargo test -p smooth-shell frames_on_a_private_desktop -- --ignored` runs it with the shell, with `SMOOTH_TEST=1` and an empty `SMOOTH_HOME`.
`probe_frames` and `probe_halo` in the examples of `platform` are where the table and the delay of a light around windows come from.

## Painting

A view is a function `fn(&mut Ui)`. It draws itself and, in the same pass, records what it is made of: clickable spots with their action and
accessible name, and things that must move (progress, wave, caret, running text). The record is then used for hit
testing, keyboard focus, hover frames and screen readers. There is no tree of widgets that could disagree with the picture.

Everything that changes has a topic (a bit). A message sets bits, and a surface repaints if it cares about one of them. Long lists are
painted in strips, only near what is visible.

Direct2D draws into composition surfaces. The device is WARP, Windows' software rasteriser: the pictures are small and
rarely change, and on the computer this was written on the driver of a hardware device alone took the program from 31 to 110 MB. The blur, the springs and the blending are done by
the compositor on the graphics card either way. The device can be lost at any time, so everything on it can be rebuilt.

Icons are taken straight from the files they are in. The usual way, `IShellItemImageFactory`, leaves every icon it has touched in a list of the shell's, at
256×256 and for as long as the process lives, which made 48 MB for some 230 apps.
A program with no icon in its file is asked for the one its window shows.

## The loop

```
wait → window procedures write events into a queue → events and messages from
threads change the state and set topics → repaint what cares → publish names
for screen readers → wait
```

A window procedure only writes down what happened. Nothing re-enters the program halfway through a change, which is what makes one
mutable `App` possible without locks.

Four things learned the hard way:

- wait in `GetMessageW` with a timer, not in `MsgWaitForMultipleObjects`: the compositor sends out changes from inside `GetMessageW`;
- `GetMessageW` handles *sent* messages without returning, so an event written down there is followed by a posted one;
- the dispatcher queue controller must live as long as its thread;
- do not touch the compositor in a tick that changes nothing, because every touch makes it draw a frame.

Slow work (files, network, icons, sound, media) lives on other threads and answers with messages.

## Keys

The low-level keyboard hook has a thread to itself and only runs a small state machine (`platform/keys.rs`, tested key by key). If the hook did
not return within the time Windows allows, it would be removed without notice, so nothing else may happen there. The machine also compares
its idea of the held keys with the real one, since key releases disappear behind the lock screen and administrator prompts. And a release always
goes where its press went: if Windows saw Ctrl go down and not come up, it would stay down for every program.

Windows opens its own Start when Win is released and no other key came in between, so a key without a meaning is slipped in. While some games
run, even minimised, Windows takes no keys from other programs. That is tried out at every press of Win. If it fails, Windows never hears
that Win is down, and what it would have done with Win+E and the like is done by the shell (`Key::Native`). In a game only Win on its own and Alt+Tab
are taken, everything else stays with Windows.

Not everything that changes the volume is a key. A gesture on the touchpad goes straight to Explorer, which shows its bubble. When that window
appears and the volume changes at the same moment, the window is hidden and the pill speaks instead (`core/bubble.rs`). One without the other is
somebody else's business: a program that sets the volume by itself, or the brightness, which has the same window.

## Handing on the keyboard

Start needs the keyboard, so its window is the one in front when something is launched from it. Windows lets a program we start take over from there,
but takes that right back at the next key, and the release of Enter is one. A browser that is running already never had it. The new window would then
lie on top without the keyboard. So whoever starts something says so (`App::expect`), and the first window that is new, or that flashes because it may
not come forward, is brought to the front by us. If the keyboard has moved on in the meantime, nothing happens. If no window comes, the keyboard
goes back to where it was before Start.

## Emojis and signs

`core/emoji.rs` has the list, the names and the way the arrows go; `shell/emoji.rs` is the panel. Unlike all others it leaves the keyboard where it is:
the program keeps its caret and its selection, the hook hands over what is typed (`keys::pick`), and what is chosen is typed with `SendInput`,
not pasted. Clicks elsewhere close the panel. They are heard as raw input, which is only asked for while it is open. If 32 keys wait
without an answer, the hook lets go of the keyboard. Where nothing can be typed, as in programs of an administrator, the clipboard is the last resort.

The names come packed in the program and are unpacked when the panel opens. They go when it closes. `tools/emoji/build.mjs` makes the files
from the data of Unicode. An emoji is drawn from its flat layers (`Painter::emoji`). The gradients that Windows 11 has as well took 6 ms for each one, every time: 64 of
them took 394 ms and 40 MB, the layers 4 ms and 3 MB.

Without Explorer nobody answers Win+Space either. `platform/layouts.rs` asks Windows for the layouts and the input methods, chooses the next one and tells
the window in front. [What still depends on TextInputHost.exe](ENTRADA-DE-TEXTO.md) has the rest, in Spanish.

## What was copied

`core/stash.rs` keeps the list, `shell/clips.rs` does everything with it. Pictures are saved the way they were copied, each in a folder
of its own, so that the file can have a name that says something wherever it is dragged to. The folder is named after the
picture, so the same one is never there twice. There is room for 60 pictures and 150 other things; what is kept for good does not count.

Pasting is a short wait rather than an action. The thing goes on the clipboard, the window from before gets the keyboard back, and Ctrl+V is only
pressed once that window has had it for a moment and *every key is up*. An Enter still held down would repeat in the other window, and in a chat that
sends the message. If the window does not come, or runs as administrator, it stays with copying, and the pill says so.

A picture counts as a screenshot if it comes from a program that takes them, or right after the keys for one. It then flies from
the pointer to its place in the pill. While the editor of the Snipping Tool is in front, each stroke copies the picture again;
only the last version is worth keeping, so it replaces the one before.

Windows runs a drag in a loop of its own until the button is let go. That loop has a thread for itself (`shell/take.rs`), which borrows the state of the
mouse from ours, or the bar would stand still for as long. Only copying is offered, so no program can take the file out of the list.
The picture on the pointer is ours: Windows draws one only over programs that ask for it, and none on the way there. It leans back from the way it
goes, and a screenshot that nobody took flies back into the pill.

## Taskbar

1. `hide` writes the current state of the taskbar to `taskbar.txt`, then sets it to hide itself and hides its windows. While the file
   exists there is something to put back.
2. The guard process waits for the main one to end, for whatever reason, and puts it back. It is started by an intermediate process that ends at once,
   so it does not belong to the process tree of the main one and “End process tree” does not reach it.
   If Explorer is down at that moment, the guard keeps trying for ten minutes.
3. If both die, the next start (or `shellite --restore`) finds the file.
4. If Explorer restarts, it broadcasts `TaskbarCreated`. The new taskbar is hidden again.

Whoever asks Explorer for something waits for its answer. That is what the thread `taskbar` is for: the interface only ever leaves a
request there and goes on, even if Explorer never answers. On the way out it waits two seconds, and leaves the rest to the guard.

The bar reserves just the height of the tallest island and its distance to the screen edge. Maximised windows meet that island
on either edge, at the scale of each screen. A bar that hides by itself reserves nothing.
When our tray host forwards an app bar message to Explorer, it re-allocates the shared `APPBARDATA` block for Explorer's process and
copies Explorer's updated rectangle back, so in-process, elevated, and third-party app bars work without spawning helper processes.

Without Explorer, the tray answers app bar requests directly. It packs registered strips in registration order on each monitor,
after Shellite's own strip. Auto-hide ownership is per edge and monitor. Screen changes, full-screen windows and client removal
trigger notifications. The taskbar worker records original and requested rectangles in `appbars.json` before changing the work area.
At takeover, a single bottom inset of 48 logical pixels can still be there from the Windows 11 taskbar, even in an old journal.
Only when Explorer and its bars are gone can the tray reclaim that exact footprint. An unregistered program that already reserved
exactly the same area is indistinguishable at handoff. Registered app bars are packed afterwards. This is decided once per screen and process, at the first look without Explorer. Later changes are
left alone, also when the screens change or Shellite goes back to Explorer.
The supervisor restores matching edges after a crash. It leaves changed display layouts alone. When the journal cannot be read,
every present screen gets its whole area back. `appbars.seen` lists those screens, so one that was away, such as the monitor of an
undocked laptop, is given its whole area once when it returns. Nothing is touched if Explorer owns the desktop by then. Requests to change Shellite's
own settings through ABM_SETSTATE are unsupported.

## Hiding

What a screen shows of the bar is one of four things (`Side` in `shell/overlay.rs`): all of it, only the pill, only a panel in the middle
of the screen, or nothing. A pure function decides, from whether the bar is unwanted there (a full-screen window, the setting, a window that
reaches it), whether the pointer called it back, whether something of it is open, and whether the pill has something to say.

- The islands are one row in the middle of the screen. A pill that comes out alone takes the middle itself, and slides to its place in the row
  if the rest of the bar follows.
- With nothing to show, the window is hidden too, so the system can hand the screen to a video or a game directly.
- The input window keeps a thread of two pixels along the edge. Touching it lights up the place at once, and 30 ms later the bar comes out
  from there. It leaves once the pointer is 80 units away.
- What is full screen has the edge to itself, without the thread. A video has buttons down there, and in many games the pointer wanders about
  unseen while the mouse turns the view.
- The space between an island and the edge belongs to the island. The pointer that called the bar is right there, so it already points at something,
  and the edge is easy to hit.
- To notice windows that come close, Smooth listens to the end of every move, and to changes of place only from the thread of the window in
  front: listened to globally, they are reported for everything that moves, the pointer included. A look every two seconds catches the rest.

## Moving windows

A preview dragged out of the bar becomes a card of its own (`Overlay::haul`). It follows the pointer without a spring, on every
screen it touches, so between two screens each shows its part. The outline is where the window will go; no outline means that
letting go changes nothing: over the bar, over the place the preview came from, or on the same screen for a maximised window.

`wins::landing` works that out from the window as it is now, and `wins::move_to` does it. An ordinary window keeps its size,
corrected for the scale of the other screen, and its invisible edges do not count. A maximised one has to be restored first:
Windows keeps it on its screen otherwise. Everything is posted, never sent, so a program that hangs cannot take the bar with it.

The live picture is moved, not registered again, or it would blink with every step of the mouse.

Settings can stay between screens. One overlay holds the surface, including the scroll position, text and focus.
Each neighbour it reaches shows that surface through a CompositionVisualSurface with its own local backdrop.
The input windows keep their own regions. A hit on the neighbour is translated through desktop pixels to the
surface that holds the controls. Menus open on the screen where their anchor is visible.

The surface changes hands only if more of it is on the other screen at both the old size and the new one.
At a tie it stays where it is. This keeps a change of scale from sending it straight back. A different scale
requires one new painting, and the same part of the title stays under the pointer. Letting go leaves at least
120 units of the title within reach. A change to the set or size of the screens centres the page again.

Run the check on a private desktop with an empty `SMOOTH_HOME` and `SMOOTH_TEST=1`:
`cargo test -p smooth-shell settings_across_a_private_desktop -- --ignored`. For the time to handle the same
pointer trace and the private bytes of the test process use `--release` and `measure_settings_drag` with
`--ignored --nocapture`. The latter omits services and uses a quiet interval without input.

## Halves and quarters

Without Explorer, Win and the arrows are ours. `core/tiles.rs` has the rules: from a half to a quarter and back, over the edge to the screen
beside it, up to maximised and down to minimised. Where a window is now is read from its place, not remembered, so it does not matter who put it
there. Remembered is the size it had before, to give it back.

`platform/tiles.rs` places it like any other window, by a request it may take its time for. A few looks follow, 30 ms apart and at most 12: a window that
changed its size on its way to a screen with another scale is put right, and one that cannot be that small is moved in until all of it is on the screen.

Windows reports when somebody begins and ends to move a window. In between, and only then, a timer looks at the pointer every 30 ms. An edge
shows the outline of the place, the first and the last sixth of a side count as corners, and letting go puts the window there. If Windows turns out to have
done that by itself, the outline is left to Windows from then on.

### The drop

While a window moves, a small handle hangs from the top of the screen under the pointer. Near the top it opens into five layouts: halves,
60/40, thirds, 25/50/25 and quarters. `core/zones.rs` has their shapes. Neighbours share the same rounded boundary, so there is neither a gap nor
an overlap between them. On an upright screen the parts are rows, read from top to bottom. The very edge of the screen still maximises.
Win+Z opens the same choices for the window in front, for the arrows, Tab, Enter and Escape. A preview dragged out of the bar has them too.

After a window is placed, a list next to each empty part offers the other windows. A part that has a window already is left out.
Escape, the cross or a click elsewhere ends it. Win+Shift and an arrow put a placed window in the same part of the next screen.
The same looks as above follow each window on its own, so filling one part does not stop putting the one before right.

It all hangs on the move that Windows reports. Nothing looks at the pointer and no surface exists for it in between.

### Instead of the snapping of Windows

Two sets of outlines would appear otherwise. Where Shellite is the desktop, the settings have one choice for it, `general.snapping`: Shellite,
Windows or off. Without a choice it is Shellite, or off if the user has turned off snapping in Windows.

| | Our edges, drop and Win+Z | Windows docks what is moved |
| --- | --- | --- |
| Shellite | Yes | No |
| Windows | No | As its own switch says |
| Off | No | No |

Win and the arrows are ours in all three: the hook takes the keys before Windows gets them, and nobody knows that Windows would act on them
without Explorer. With "off", only up and down do something. With "Windows", Win+Z goes to Windows. While a window that runs as
administrator is in front, the hook hears nothing and Windows is on its own.

`platform/arranging.rs` turns off `SPI_SETDOCKMOVING` only, and only for this session. `SPI_SETWINARRANGING` above it stays on, because a
maximised window would not come loose any more when it is dragged by its title. `SPI_SETDRAGFROMMAXIMIZE` and `SPI_SETSNAPSIZING` are not touched.
The bar that Windows 11 shows at the top of the screen has no documented switch. Whether it still comes without docking has to be seen.

The supervisor makes an event before it starts the desktop. The desktop sets it before it changes anything, and whoever finds it set turns docking
on again: the desktop when it ends, the supervisor when it crashed. Without that way back nothing is changed, and ours stays off too.
If both are ended at once, `arranging.txt` in the data folder identifies the process that turned docking off. The next start, `--restore` and
the uninstaller restore docking only if the owner is gone, the profile wants it on and Windows confirms it is off. A failed query keeps the
note for a later attempt. The note covers only `DockMoving`. Recovery leaves `WindowArrangementActive` alone.

What the user wants is read from the profile and not from the session, which may be our own doing. We change the profile only when the user
turns a switch. "When dragged to an edge" counts for our edges too, not for the drop. Turned while ours is in charge, it goes into the profile and
Windows still does not dock in this session. To choose "Windows" turns on `SPI_SETWINARRANGING` for good if it was off.

`cargo test -p smooth-shell drop_and_fill_on_a_private_desktop -- --ignored` checks the drop, the keyboard and the list, with `SMOOTH_TEST=1`
and an empty `SMOOTH_HOME`. It does not change the setting of Windows.

## Notification-area icons

Programs send their icons to the window of class `Shell_TrayWnd`. Smooth has one of the same name in front of Explorer's, reads each request, and
passes it on unchanged, so Explorer stays up to date and takes over without a gap when Smooth ends. The layout of those requests is
not documented by Microsoft; the notes of the [ManagedShell](https://github.com/cairoshell/ManagedShell) project (Apache-2.0) were the source.
The parser accepts any bytes without panicking.

Nothing is looked at periodically (`tray/watch.rs`). Windows reports when a process with a taskbar changes the order of its windows, when a
window with an icon or a place at the edge is gone, and when a taskbar appears, and each report leads to one look. Listening is limited to
those threads and processes. A timer runs only while something is unfinished: a new taskbar of Explorer that has no list of tasks yet, programs
that may still bring their icon back, or a window that takes its time to close. It gives up after 15 looks, until there is news.

### What other programs send

Any program can send any number to our windows, so a message is never believed. What it points to is copied through
`foreign::peek`, where Windows does the reading and only says no. Shared memory goes through `foreign::Shared`: `SHLockShared` takes
every number that is no atom for an address of ours and reads there, which ended the whole shell. An address is good only for a
block that this process made itself. In the file manager a payload is unboxed only if `Msg::post` really sent it (`wm.rs`).
`tray::quiet` has a second process that sends all kinds of nonsense, with and without Explorer.

Orders inside of the file manager, such as deleting what is selected or opening a console, travel as plain numbers. `wm::order` notes each one it sends and
the window obeys only what `wm::ordered` finds there. Back, forward, up and the list of projects are open to everybody, because they only change what is shown and
the measurements use them. Windows itself keeps programs without its rights from sending anything to a file manager that runs as administrator.
Among equals a program can still pretend to be the keyboard or the mouse; nothing in a window can tell those apart.

Notices of the shell between programs (`SHChangeNotify`) go through one relay window for the whole desktop, which belongs to the program that owns the desktop
window: Explorer, or `ShellAppRuntime.exe` under Shellite. The file manager needs them for pictures OneDrive finishes later (`sh/later.rs`). A relay that starts
again forgets its listeners, so every listing registers anew. Folder contents do not depend on it; those are watched through the file system.

`ShellAppRuntime.exe` stays for the whole session. Other programs open Store apps, `ms-*` links and notices without asking Shellite, and Windows refuses those without
it, so there is no moment at which Shellite could still start it. It also has to come before any other program owns the desktop window.
The Apps page can turn off the Windows Search interface and Widgets together. A single administrator request sets `DisableSearch` to 1
and `AllowNewsAndInterests` to 0 (`search_policy.rs`). A configured policy is left alone. Each policy is on its own: what Windows refuses for one, or
somebody else manages, does not hold up the other, and the settings say which one is left. Some Windows guard `AllowNewsAndInterests` against every
program, administrators included. That is reported and not worked around.
A mark is written before the policy and then records the last write time of its key. If that no longer fits but the value is still ours, because the key
was written to or the process died in between, the origin is doubtful: it is only removed after a question that says so. Any other value belongs to
somebody else and is never removed. The legacy Search mark has no timestamp.
The same request comes by itself when the user chooses the desktop of Shellite: with the switch in the settings, with `--desktop on` or with
`--install --desktop`. It comes after the desktop is there, so the answer never holds it up. An update that the user started asks once,
for those who had this desktop before. Signing in never asks. Somebody who refuses, or takes
the two back on the Apps page, is not asked again (`windows-parts-kept.txt` in the data folder). Turning them off there forgets that.
Returning permanently to Explorer or uninstalling offers to restore our changes, and asks about doubtful ones. Crash recovery and Shift never wait for approval.

Phones, players and media servers appear under This PC without a drive. Listing This PC to find them loads 25 DLLs and 1.1 MiB into every window of the
file manager, so `sh/portable.rs` first asks the Plug and Play manager whether any such device is present at all.

## What programs put on their buttons

Without Explorer the list of tasks is ours (`tray/tasks.rs`). `ITaskbarList3` sends it progress, a small picture with a text, and buttons for the
preview. The messages are not documented by Microsoft; they were read off by calling every method on a private desktop, and a check does so again
with a real program. Each window is told `TaskbarButtonCreated` when it appears, because many programs wait for that. Progress is only passed on
when the percentage changes, and work without a measure is a still line, so nothing moves on the bar for it. For several windows of one app
an error comes first, then a pause, then the one with most left to do. An app that Shellite already shows player keys for keeps those instead of its own.

Shared memory between processes is named by an atom. Any other number is refused: Windows would read it as an address and crash.
Next to Explorer its own list gets all this, and the bar shows none of it.

## Removable drives

One thread (`platform/src/usb.rs`) sleeps until Windows reports that a USB device, a disk or a volume came or went
(`CM_Register_Notification`). Only then are the drives listed, after a short pause, because one stick is reported several times. Nothing is
looked at periodically and nothing is read from the drives themselves. `core/src/usb.rs` decides what is one drive, leaves out the disk of
Windows and gives each device one message.

“Safely remove” asks Windows once with `CM_Request_Device_EjectW`. A program with a file open there may object, and then the drive stays and the
message says that it is in use. Nothing is forced or closed. A run with `SMOOTH_TEST` set never sends the request.

## Limits and faces

Plan limits are read, never asked for. `core/usage.rs` turns each source into the same accounts: the files T3 Code refreshes in
`~/.t3/caches` (only the limits; the rest of those files is left alone), the sessions Codex writes down, what Claude Code hands to its status
line, the history the Claude app keeps of its percentages (without when they start over; that is taken from another reading if one knows), and files or addresses in a format of our own. The same account from two sources is one account, with the newer numbers. An
account T3 Code has not refreshed for a day longer than the others is a leftover and is not shown. Numbers, bars and rings say what is left, unless the settings ask for what is used.

The agents of T3 Code come from its database, `userdata/statev2.sqlite`. It is opened read-only and only for the length of one query (3 ms on a
database of 1.2 GB), because T3 Code replaces the file when it tidies up, and only after its write-ahead log has changed. The query asks for
titles and states, never for messages. `core/agents.rs` decides what they mean, by the rules T3 Code applies itself. A database this does not
understand is the same as none.

Windows gives other programs the words of a notification but not its picture. That is in the original text, which Windows keeps in
`wpndatabase.db`; it is opened read-only, with the SQLite that comes with Windows, and only when there is a new notification. That there is one shows in the size and
the time of that file and its write-ahead log: asking Windows for the list takes several calls into another process for every notification in it, which with
50 of them was all the work an idle Smooth did (`core/looks.rs`). If reading ever stops working, the icon of the app
is shown instead.

The same text can say where a click leads. An address that anybody can open is opened; what only the sender understands is not guessed at, and the app
comes forward instead. A message never puts a window away, as a click on the icon does.

Its buttons and its field for an answer are in there too. Windows has no call to press them for somebody else, but it documents what it does itself:
`INotificationActivationCallback`, an interface of a class that each program declares, in the registry, on its shortcut in the Start menu or in the
description of its package. Any program of the same user may ask for that class, so `platform/activator.rs` does, starts the program if need be and hands
it the words. Only classes that run as a program of their own are asked for; nothing is loaded into Smooth. The search happens once for each sender, on the
thread for notifications, and again when nobody is there under the class it found, as after an update. The answer then goes to the new one. Without such a class only buttons that open an address are shown and the rest is done in the app. Choices from a list are not shown, and
neither are the buttons that would send one. A notification stays until its program has taken the answer, and so does a text that nobody took. A program that
says nothing for 30 seconds, its start included, no longer holds the notification up: it can be answered again or put away, with the text still there. If the
answer is taken later after all, the notification goes then, unless the text has been changed in the meantime.

Balloons of the notification area are older and need none of that: the program hears through its icon that one was shown, clicked or is over.
Next to Explorer the first and the last come from there.

## Jump lists

The menu of an app opens at once. A thread then reads the two files Windows keeps for that app (`core/jumps.rs`), and what it finds
is added on the far side of the menu, so no line moves away from under the pointer. Nothing is read before a menu asks for it, nothing is watched, and
the list is forgotten when the menu closes. Reading takes a few milliseconds, or some 50 for the list of Explorer.

The files are named after a checksum of the id of the app. A program without an id goes by its path, in which Windows writes the well-known folders
as ids. A document opens in the app whose list it is from, if that app has told Windows that it opens such files, and otherwise in the usual one. A program or
a script among the documents is shown in its folder instead, because the usual way would run it. A task is
started the way its shortcut says. Those of Store apps have a made-up path, so there the app is activated with what the task has to tell it.

The same thread then loads the pictures (`platform/jumps/icons.rs`), and until one arrives its line has a symbol in the same place. Files on other computers get
the picture of their kind, because asking a computer that is off would hold up the rest. At most 48 are kept, they go when the menu
closes, and the thread stops with it.

The pin at the end of a line changes the list of Windows itself, and the menu stays open and shows what came of it. Windows does the
writing, through the class its own taskbar uses (`platform/jumps/pins.rs`). That class is not documented and its id changes between versions, so
where it is missing there are no pins to press. A list that cannot be read is never handed to it, and one that comes back damaged or
without anything that was in it, other than what was to be taken off, is put back as it was. The tests give Windows a profile of its own, so no real list is written.

## Pages instead of the settings of Windows

Opening the Settings app wakes up `ShellAppRuntime`, and with it the Start menu and the search of Windows. What is used every day has a page of its own:
`Page::WINDOWS` in `shell/state.rs`, drawn in `views/control.rs`. `shell/control.rs` has what they know (`Control`) and what they can change (`Ask`).
Each page reads on a thread when it opens, forgets everything when it closes, and keeps a button that opens the one of Windows, except those with
the screens and for snapping, where nothing is missing. Nothing is read on a timer.
Documented interfaces come first. Where there is none, as for the scale of a screen or the night light, what Windows says has to make sense before
anything is offered, what was set is read again, and a format that is not known byte for byte is left alone.
The mouse, the keyboard, snapping and the aids go through `platform/params.rs`: a value is set, read again, and the earlier one is put back if it did
not take. An aid somebody may depend on is only switched after a question. `shell/search.rs::PAGES` is the one list of what leads where, for Start
and for the field above the pages.
[AJUSTES-WINDOWS.md](AJUSTES-WINDOWS.md) lists the interfaces, the links that stay and why, and what has to be tried by hand.

A change of the screens is on trial for 15 seconds (`core/screens.rs`, `platform/displays.rs`). A thread of its own waits for the answer and puts the
screens back, so it works even if the panel is gone or the interface hangs. Windows is told to remember the change only once it is confirmed, so a
restart brings the old one back in any case. Two changes are written down by Windows itself at once: HDR, so the note below says what to put back, and
showing something else on every screen, where a crash leaves them all on.

On the map of the page (`views/control.rs::arrangement`) a screen is dragged as `Moving`. `core/screens.rs` decides where it may lie: always against
another one, never on top of one, and in line with an edge that is near. Windows closes gaps by its own rules, so none is ever sent.

That thread dies with the process, so a note stays on disk during the trial (`display-trial-<session>.json`), and without a note nothing is changed.
Whoever watches the process reads it when the process ends and asks Windows for the setup it has written down (`displays::recover`): the guard
(`shell/guard.rs`) next to Explorer, the supervisor (`shell/alone.rs`) without it. The note names the process by its number and the moment it
started, so one of another session or from before a restart changes nothing. The guard is not always there: `--try` starts none, and it can fail to
start or be ended itself. If it is gone and the process dies too, the screens stay as they are until they are set up again or the computer restarts.

While the computer is locked, or somebody asks for an administrator, another desktop has the input and Windows lets nobody else touch the screens
(error 5). That counts as nothing: the trial and `recover` look once a second whether the desktop is back, without asking for a change, and then go on.
Any other refusal counts, and ten in a row end it as `Stuck`, with the note still there. `recover` comes back after 2.5 seconds at most, so the guard
and the supervisor look after the rest, and they wait for it before they end themselves. A lock on `display-trial-<session>.lock` belongs to the one who
is at it. After Windows accepts a layout the worker adds the active paths to the note with an atomic replacement. That lets the guard
recognise a later choice even if the desktop locked before the first attempt. If the layout differs from the last one seen, that choice stays.

HDR counts as back only when Windows says so, for which a monitor gets three seconds. Windows remembers HDR for a monitor that is unplugged during its
trial, so what it had before goes to `display-owed.json` and is set when the screens change or Shellite starts and that monitor is there again. Nobody
waits for it in between.

An entry of the user that is switched off at startup is moved out of the place Windows looks at and kept whole in the folder `startup` of our data
(`platform/startup.rs`). It is written there and read back before it is deleted, a list that cannot be read is never replaced, and uninstalling puts
all of it back. Every switch runs on a thread of its own, and uninstalling is another process, so all of them take a lock on `startup/run.lock` first.
Whoever does not get it within five seconds changes nothing and says so.

## Uninstalling

Windows has a list of apps and a list of uninstallers, and nothing that ties one to the other. `core/removal.rs` does, by the name without its
version, the program the entry shows as its icon, and the folder. A folder that holds several entries proves nothing, and two entries that fit equally
well are none. Then, and for everything without an entry, the menu leads to the page *Apps*, which shows the whole list of Windows.

Packages are removed by Windows directly, games by Steam, and the rest by their own uninstaller. Quite a few of those ask nothing, so Smooth does, and
names what the entry says: “Git”, not the “Git Bash” that was clicked. As uninstallers copy themselves elsewhere and end at once, the end of the
process means nothing. An app counts as gone when its entry is, and only then do its pins go.

## Updating

`shell/update.rs` does it, `core/release.rs` reads what GitHub says. Smooth looks for a new version 40 seconds after it starts and every six hours, and tells about each
version once. It never installs anything by itself.

A release counts if it is neither a draft nor a preview, its number is higher, and it has a file `shellite.exe` in this repository with a
SHA-256 sum. The sum is the one GitHub works out for every uploaded file, and nothing is run before it matches. It guards against a broken download, not
against somebody who can publish releases here; that would take a signature.

A running program cannot be overwritten, but it can be renamed. So:

1. The download goes next to the program as `shellite.new.exe`, and has to answer `--version` with `Shellite x.y.z`, the version it was announced as.
   A file for another processor, or one that a virus scanner took away, fails here, while nothing has changed yet.
2. The program is renamed to `shellite.old.exe`, the new one to `shellite.exe`.
3. `shellite.old.exe --handover` waits for the running copy to end, starts the new one and watches it for 20 seconds. If it ends badly or has no
   windows by then, the names are changed back, the old version starts, and says what happened.
4. The new copy deletes `shellite.old.exe` once that is over.

So two things have to stay as they are, because older versions rely on them: the name of the file in a release, and the answer to `--version`.

GitHub answers “not found” for a repository that is not public. In that case Smooth asks `gh`, GitHub's own command line tool, if it is installed;
it signs in by itself, and Smooth never sees a token.

## Files

In `%LOCALAPPDATA%\Shellite` (or the folder in `SMOOTH_HOME`):

| | |
|---|---|
| `config.toml` | settings; a wrong value falls back alone, an unreadable file is kept as `config.broken.toml` |
| `todos.json`, `events.json`, `stash.json`, `screen.json` | your data |
| `emoji.json` | the emojis you used last, and their skin tone |
| `stash` | the pictures that were copied |
| `taskbar.txt` | there only while the taskbar is hidden |
| `timer.json` | there only during an update: the timer that was running |
| `update.json` | which version ran last, and which one you have been told about |
| `claude.json` | the last plan limits Claude Code reported |
| `crash.txt` | the last panic, if there was one; it is not sent anywhere |

Every file is written next to the old one and then swapped in, so a power cut leaves either the old or the new version.

## Task Manager

The bar menu, Start search, the processor and memory panels and Shellite's Win+X menu launch
`shellite --tasks`. This opens a separate, resizable window without taking over the desktop.
Ctrl+Shift+Esc still reaches Windows Task Manager even if Shellite fails.

The manager paints a single window at a low refresh rate. It requests WARP
without parallel rendering workers to reduce private memory. If this fails,
it uses the same device choices as the shell. Hiding or minimising the window
trims graphics caches once, even if sampling was already paused.

The manager has its own window icon (resource 2). The bar and switcher use a
separate picture key for this window so the icon of `shellite.exe` stays intact.
During an interactive resize Windows dispatches messages in a nested loop.
Only the standalone manager paints from `WM_SIZE` in that loop. The outer loop
releases the frame before dispatch, and a nested paint cannot borrow it twice.
On exit the manager checks for a sample that arrived during the drag. No resize
timer runs. At narrow widths the four graphs use two rows and the I/O rates move
below each name. The arrow headings still sort the rates.

Use `--render tasks out.png es compact` to see the smallest layout. Run
`verify_tasks` with `--measure` after the executable path to compare previous
builds. It checks four intermediate sizes per drag and reports process CPU
during resizing and while paused on the private desktop. Use `--memory` instead
to compare private bytes and CPU time across the three tabs, minimisation and
restore. Run it on both release builds in the same sitting. The timing checks
use UI Automation, so they include polling and do not measure displayed frames.

Overview groups processes by executable path when the program has a window on the current desktop.
Closing an application requests a normal close from the windows in the confirmed snapshot. In Processes,
ending a task means force-quitting one process, with a separate confirmation and a warning about unsaved work.
The process handle used to end it must still match its creation time and image path. Elevated, critical and
protected programs cannot be forced to quit here.

The list shows private committed memory. Read and write are process I/O rates, including non-disk I/O.
Performance shows system CPU, physical memory, the busiest fixed disk and traffic on the default network interface.
The graphs keep a minute of samples. A dash means a reading is unavailable or still needs a second sample.
Ctrl+F focuses the filter, F5 pauses or resumes sampling and Escape leaves a detail view.
Only one sample can be in flight. Minimising, hiding, pausing and opening a detail view stop the timer.

Run `cargo run --locked -p smooth-platform --example verify_tasks -- <shellite.exe>` on Windows to exercise
UI Automation and measure the minimised process on a private desktop. The test only ends its own disposable child.
The [dark overview](images/tasks.png) and [light performance view](images/tasks-performance.png) use sample data.
Render these views with `--render tasks` and `--render tasks-performance`. The other views are
`tasks-processes` and `tasks-detail`.

## Trying things

- `shellite --try` starts beside the taskbar and takes no keys.
- `shellite --render <view> out.png [light] [pl|ru] [scale=1.5] [wall=picture.jpg] [scroll=300] [effect=drop]` paints one view with made-up data and no window: `bar`, `home`,
  `month`, `notes`, `start`, `search`, `clips`, `clips-pictures`, `emoji`, `emoji-search`, `emoji-kaomoji`, `emoji-signs`, `emoji-empty`, `shot`, `quick`, `wifi`, `sound`, `weather`, `switcher`, `overview`, `overview-empty`, `settings-look`, `widget-ai`, `pill-timer`, `update`, `updating`…
- `shellite --render overview out.png es previews=docs/images` uses four sample screenshots from the repository for the Win+Tab thumbnails. It never captures open windows.
- `shellite --render layers <folder> <view>…` takes views apart: the content without the glass, icons on their own, and `layers.json` with where it all goes.
  Views can have a value there, such as `pill-volume:0.4` or `search:timer 10`. Pictures and the film are put together from these.
- `SMOOTH_HOME` is the data folder. Two copies with different folders can run at once.
- `SMOOTH_SCREEN=1` uses that monitor only, counted from 0; `1,2` uses both. `SMOOTH_TEST=1` is for automatic checks: the program takes neither the focus nor the clipboard.
- `cargo run -p smooth-platform --example probe -- <part>` prints what the platform layer sees.

## Left out on purpose

- An assistant to chat with: not before 1.0. It needs keys, a renderer for answers, and a good reason to be in a shell.
- Updates that install themselves: a shell should not restart in the middle of something.
- Managing Windows' own virtual desktops through private APIs. Shellite supports [local window groups](escritorios-virtuales.md) when running on its own. Win+Tab lists windows across all groups and requests live thumbnails only for visible windows on the current group.
