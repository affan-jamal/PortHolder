# Notes

What changed in each update, why, and what is still open. Newest first. [CHANGELOG.md](CHANGELOG.md) is the short version for users.

## 0.6.2, 30 December 2026: PortHolder, and a safe first release

- **New name: PortHolder.** The user chose it. It says what the app answers, who is holding something, and nothing with that name turned up on GitHub or crates.io (trademarks and the Store were not checked). "What's using this?" in the right-click menu stays, because that is the question itself. The file is `PortHolder.exe`, without "-rust", because there is no other edition any more. Nobody else had the old version, so nothing moves old settings over.
- **New icon: a network port** instead of the plug, which gave the wrong idea next to the new name. The user picked it from four and asked for more colour: white rim, dark blue inside, gold contacts, and a green and an amber light like on a real port. The lights are left out below 24 pixels. `store/icons.py` draws every file; `Canvas::port` draws the same shape in the window, on the first page, at the start of each cable and on the cable you drag. In the light theme its rim is blue, because a black one ran into the dark inside. The Mac menu bar has its own two pictures (`mac/bar.png`, and `bar-on.png` while the camera or microphone is on), because Apple has no symbol for a port. "Drag the plug" is now "Drag the port icon" in all six languages; the translations weren't read by native speakers.
- **New README:** a banner, a demo of four steps, and what it answers as a table. The pictures are in `docs/`, made from real windows of the app. Checked on GitHub itself in light, dark and phone width: a picture's cell in a table needs its own width, or it shrinks to a dot on a phone.
- **Security audit before the first release,** by two reviewers who hadn't written the code, and once more by the author. Nothing let an outsider in. Fixed:
  - *Fake DLLs, again.* The linker's flag only covers the libraries we name ourselves. Windows' shell loads more by name later, for an icon or the file dialog, and those still came from the app's own folder. `SetDefaultDllDirectories` in the first line of `main` covers them. What our libraries themselves need still came in before `main`: wevtapi brought `bcrypt.dll` from the app's folder. So `build.rs` now has ten of them load at first use. Tried with 37 real Windows libraries next to the app, also with the file window open: none loads any more.
  - *Messages.* `WM_APP` carried a pointer that we ran; the jobs now wait in a list of our own. A forged file drop made `DragQueryFileW` read outside its block and crash; `first_dropped` reads it itself, within bounds. The filter for programs with fewer rights is only open where it is needed, and the administrator's window only fills in what it is sent.
  - *Delete, move, rename.* `Then::places` remembers where the thing really is when the user agrees, and `run_there` compares just before. Not by file number, because Word replaces a file when it saves. A moment remains between comparing and doing. No longer offered for a whole drive.
  - *The wrong program.* "Force it to close" remembered a place in the list, and the list could change in between.
  - *Names.* `tidy` for all names from outside. "Part of Windows" now goes by the folder. powercfg and the Windows folder no longer come from `%SystemRoot%`.
  - *The stuck thread* is no longer ended while it asks for memory for its answer. What remains is a moment inside Windows' own function; see Open.
  - *Small:* a file name that isn't valid text no longer stops the app from starting; a hanging window can't freeze the tray.
  - Left as it is: any program of the same user can replace the exe. Signing or the Store solves that.
- **GitHub:** `main` only changes through a pull request with green checks, version tags can't be changed or removed, releases neither. Strangers' pull requests only run after approval. Secret scanning, code scanning and private reports are on.
- **The wheel now scrolls over folded-out details.** Each value there is a text box, so it can be selected and copied. A text box of several lines keeps the wheel for itself, even when it has nothing to scroll. `words_proc` hands it to the list. A test sends the wheel to such a box: on 0.6.1 the list stays where it is, now it moves as it does elsewhere.
- **The rare crash on a press is fixed.** Many presses remove the button that was pressed. That happened while Windows was still working on it, so Windows wrote into memory that was already used for something else. It is at least as old as 0.6.1 and showed as a sound test that sometimes failed. A crash dump showed the cause. Now the press is handled just after Windows is done. Pressing buttons for half a minute crashed the old build in 5 of 17 runs and the new one in none of 11, with about 3,000 presses each.
- **A program that has just ended no longer counts as running.** Windows can still list it for a moment and give its start time, which is what the app compares. GitHub's PC caught it in the first check; it never showed in 320 tries here. `fill` now asks whether the program has ended.
- **The first run on GitHub:** the Mac edition was built and tried on real Macs (macOS 15 and 26) and passed. The camera test is skipped there, because that Windows is a server and has no such record.
- **Open:** `open_files` ends a thread that is stuck inside Windows. If a very busy PC pauses that thread for 60 ms at the wrong moment, that could hang the app. Never seen.
- **UI audit:** nothing changed in the look. Selecting and copying in the details goes through the same text box as before.

## Before the first push, 30 December 2026

- **Fixed: a fake DLL next to the app was loaded.** Windows looks in a program's own folder first for eight of the libraries we use, such as `version.dll` and `dwmapi.dll`. Someone who runs the app from Downloads could run a stranger's DLL with it, even as administrator. `build.rs` now sets `/DEPENDENTLOADFLAG:0x800`: only System32. Tried with a copy of two DLLs next to the old and the new build: the old one loads them, the new one doesn't.
- **The first version in C# is gone** from the project. Its manifest, which the Windows app uses, is now `rust/app.manifest`. One unused feature of `windows-sys` is gone too.
- **Workflows:** every action is pinned to one exact commit, the login isn't kept after the checkout, and jobs stop after 30 minutes. The Store package builds with `--locked`.
- **Releases only from GitHub.** A build from someone's own PC holds the path of their user folder.
- New: `SECURITY.md` and Dependabot.

## 0.6.1, 29 December 2026: the emptied list, movement, icons

**What changed**

- **The list no longer empties on "Check again".** `everything()` replaced all rows with new ones, which are empty until the next layout, and then skipped that layout when nothing had changed. Now the old rows stay in that case. The window never really froze: it answered within 5 ms during a check.
- **Movement follows the screen.** A Windows timer gives about 60 frames a second at best. Now a small thread waits for the screen (`DwmFlush`) and asks for one frame at a time, only while something moves.
- **The wheel glides** to its place instead of jumping 68 pixels.
- **Less is drawn per frame:** the tabs only where the highlight passes, the list only where scrolling uncovers it. Buttons share one picture in memory.
- **The arrows on "Check again" turn**, always at least one round, so a check that finds nothing new still shows that it ran.
- **Icons: Phosphor** (MIT), the same family everywhere. Outlined at rest, filled when chosen or in use. `rust/icons/make.py` puts only the 36 that are used in one 17 KB font, under the numbers of Windows' own icons.
- **One accent, blue.** Amber, green and violet are gone. Red is left for camera, microphone, screen and location, and for what cuts something off.
- **New app icon:** the plug from the window, white on blue. The old one still had the brown, green and yellow wires of 0.3.
- **Tray menu:** the same icons, and dark or light like the app. Windows has no official way to colour a menu, so this uses functions 135 and 136 of `uxtheme.dll`. Where they are missing, the menu looks as before.
- **The turning arrows are drawn as a shape,** not as a letter. As a letter from our own font, Windows kept something for every angle: about 140 KB per check. Keeping the font open did not help, and made the app hang when it was quit, so don't. A test now does 40 checks and compares the memory.
- **Settings:** both rows of choices share their columns, and choices and switches end at the same edge. In the list, Eject and "Check as administrator" stand in the column of Stop and Close.

**Measured** on the 165 Hz screen, middle value

| | 0.6.0 | 0.6.1 |
|---|---|---|
| Changing tabs | 57 frames a second | 165 |
| Scrolling | jumps | 164 |
| Frames later than 9 ms | nearly all | 0 to 5 % |
| From pressing a tab to the first movement | 30 ms | 30 ms |

The scrolling number is from a 0.6.1 build before the last two fixes (the arrows' memory, quitting). In the final run the list was too short to scroll, so nothing was measured there.

**Tests:** all pass on the final build, except that `drive12.ps1` once didn't find "Keep waiting" while other tests ran. It passed three times side by side afterwards. Cause not found.

**UI audit.** Photos of every page in dark and light, the dialogs, the bar, and the tray's menu and panel.

| Severity | Finding | Result |
|---|---|---|
| High | "Check again" emptied the list | Fixed, with a test that fails on 0.6.0 |
| High | The new icon font was refused without a word and showed empty boxes | Fixed, with a test that looks up every icon in the code |
| Medium | Theme choices ended right, "at a glance" choices began left | Fixed |
| Medium | Five colours at once, and an app icon in an older style | Fixed |
| Low | A quick check gave no sign that it ran | Fixed: the arrows turn |
| Low | Contrast of coloured words | At least 4.5 everywhere, by calculation |
| Medium | Windows' contrast themes are ignored | Open |

**Open:** a name; contrast themes; 30 ms before a tab starts to move.

## 0.6.0, 29 December 2026: glass

**What changed**

- Everything is opaque frosted glass over a soft light from above, in light and dark. The desktop never shows through, so text stays readable on any wallpaper. The one real blur is behind a question.
- Corners: 9 for panes, 6 for buttons, 5 for small parts.
- A first tab, **All**. The highlight slides to the tab you press (0.26 s) and the list fades over (0.18 s). Both are off when Windows' animations are off.
- Questions fade in over a blurred window.
- Rows of one kind lie together on one pane. A row that is open stays open when the list is checked again.
- The default window is a little wider (760), so "Microphone" fits its tab.

**What the colours meant** (until 0.6.1)

| Colour | On a button | On an icon |
|---|---|---|
| Blue | Goes on, nothing is lost (Close, Tell me when it's free) | |
| Red | Cuts something off (Stop, Delete) | Camera, microphone, screen, location |
| Violet | Mute | Sound, sleep |
| Amber | | Files and drives |
| Green | | Ports |

Buttons have four levels: filled (the main action of an answer or question), tinted glass, clear glass, words only. In a long list the Stop buttons are clear glass with red words and fill when the mouse is on them, because a column of red buttons shouted.

**UI audit.** Verdict: ready, with the open points below.

| Severity | Finding | Result |
|---|---|---|
| High | Pressing a tab took about 110 ms and the highlight jumped | Fixed: about 28 ms, and it slides |
| High | Coloured words on glass, and buttons under the mouse, had a contrast of 4.0 to 4.4 | Fixed: at least 4.5 everywhere, by calculation |
| Medium | A column of red Stop buttons drowned out the program names | Fixed: calm until the mouse is on them |
| Medium | Light theme: the chosen setting hardly stood out | Fixed: choices lie in a groove |
| Low | Taskbar panel: program names stood 6 px left of the headings | Fixed |
| Medium | Windows' contrast themes are ignored | Open |

**Measured on this PC**

| | |
|---|---|
| Opens in | 0.4 s |
| Memory | 7 MB (peak 12) |
| Processor at rest | nothing in 8 s |
| Redrawing the whole window | about 26 ms. Earlier, on a busy PC: 30, and the old look 24 |
| 75 questions opened and closed | memory stays the same |

**Not tested:** the Store package installed, a real ARM PC, a drive that really refuses to eject, a screen reader by ear, the translations by native speakers, and the Mac edition on a Mac.

**Tests:** the scripts that drive the real app moved from a temporary folder to `local/ui-tests` (not published). `all.sh` there runs everything; all pass.

**Open:** a simpler name; contrast themes; the Mac edition keeps the system's own menu look, on purpose.

## 0.5.0, 29 December 2026: dialogs

- Every question is a dialog in the middle with the details, instead of a panel that pushed the list down.
- The taskbar option works: Windows 11 hides new icons behind the arrow, so the app now shows its own. In the Store edition it can't, and gives a hint.
- The headline follows the chosen tab.
