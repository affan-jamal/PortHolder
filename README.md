<p align="center">
  <img src="docs/banner.jpg" alt="PortHolder. See what is using your files, drives, camera and ports. Then close it. For Windows and Mac, free." width="100%">
</p>

<p align="center">
  <a href="https://github.com/affan-jamal/PortHolder/releases/latest"><b>Download</b></a> &nbsp;·&nbsp;
  <a href="#what-it-answers">What it answers</a> &nbsp;·&nbsp;
  <a href="#what-it-can-do">What it can do</a> &nbsp;·&nbsp;
  <a href="#private-and-safe">Private and safe</a> &nbsp;·&nbsp;
  <a href="#build-it-yourself">Build it</a>
</p>

<p align="center">
  <a href="https://github.com/affan-jamal/PortHolder/actions/workflows/check.yml"><img src="https://github.com/affan-jamal/PortHolder/actions/workflows/check.yml/badge.svg?branch=main" alt="State of the automatic checks"></a>
</p>

> **"The action can't be completed because the file is open in another program."**

Which program? Windows doesn't say. PortHolder does, and it can close that program for you, or wait and finish the job when the file is free.

It is free, open source, and one file of about 1 MB. Nothing to install.

<p align="center">
  <img src="docs/demo.gif" width="760" alt="Four steps. 1: drop a file on it, and it names the program that has it open. 2: choose to delete, move or rename the file. 3: it asks first, and says what will happen. 4: it waits, and does it once the file is free.">
</p>

## What it answers

<table>
<tr><th></th><th align="left">When</th><th align="left">PortHolder shows</th></tr>
<tr><td width="56"><img src="docs/file.svg" width="28" height="28" alt=""></td><td><b>A file won't delete, move or rename</b></td><td>The program that has it open, and a way to finish the job once it lets go</td></tr>
<tr><td width="56"><img src="docs/folder-open.svg" width="28" height="28" alt=""></td><td><b>A folder is "in use"</b></td><td>Which program, and which files in it</td></tr>
<tr><td width="56"><img src="docs/usb.svg" width="28" height="28" alt=""></td><td><b>A USB drive won't eject</b></td><td>What still uses the drive. It can eject it as soon as it's free</td></tr>
<tr><td width="56"><img src="docs/video-camera.svg" width="28" height="28" alt=""></td><td><b>The camera light is on</b></td><td>Who uses the camera, microphone or location, or records your screen</td></tr>
<tr><td width="56"><img src="docs/speaker-high.svg" width="28" height="28" alt=""></td><td><b>Something is playing sound</b></td><td>Which program, with a mute button</td></tr>
<tr><td width="56"><img src="docs/moon.svg" width="28" height="28" alt=""></td><td><b>The PC won't go to sleep</b></td><td>What keeps it awake (needs administrator)</td></tr>
<tr><td width="56"><img src="docs/plugs-connected.svg" width="28" height="28" alt=""></td><td><b>Port 3000 is already taken</b></td><td>The program <b>and the project</b> behind it, and who can connect</td></tr>
</table>

## Download

| Your computer | File |
|---|---|
| **Windows 10 or 11** | [**PortHolder-windows-x64.exe**](https://github.com/affan-jamal/PortHolder/releases/latest/download/PortHolder-windows-x64.exe) |
| **Windows on ARM** | [PortHolder-windows-arm64.exe](https://github.com/affan-jamal/PortHolder/releases/latest/download/PortHolder-windows-arm64.exe) |
| **Mac**, macOS 14.2 or later | [PortHolder-mac.zip](https://github.com/affan-jamal/PortHolder/releases/latest/download/PortHolder-mac.zip), an early version: [read this first](#on-a-mac) |

> [!NOTE]
> The files aren't signed yet, so Windows warns you the first time. Choose **More info**, then **Run anyway**. Every file is built on GitHub from the code you see here, and you can [check that yourself](SECURITY.md).

## What it can do

<table>
<tr>
<td width="50%"><img src="docs/port.png" alt="Port 39000 is used by Node.js. Below it: the project's name, who can connect, and where the program is."></td>
<td width="50%"><img src="docs/choices.png" alt="What should happen to Packing list.docx when it's free? Delete it, move it or rename it."></td>
</tr>
<tr>
<td valign="top"><b>Names the project, not just "node.exe"</b><br>Each port, who can reach it, the open files, where the program is and how long it has been running.</td>
<td valign="top"><b>Finishes the job for you</b><br>It tells you when a file is free, or deletes, moves, renames or ejects as soon as nothing uses it. Deleting uses the Recycle Bin, and nothing is ever replaced.</td>
</tr>
</table>

**Ask in the way that suits you**

- **Drop** a file or folder on the window, or type a path, a port number or a program's name.
- **Drag the port icon** onto any window to see what that program is using.
- **Right-click** a file, folder or drive in File Explorer: *What's using this?*
- **Win + Alt + U** opens it from anywhere.
- Or ask nothing: the tabs at the top light up for everything that is in use now.

**Close it carefully**

A program is asked to close first, so it can offer to save. Only if it doesn't, you can force it. PortHolder always asks you before, and says what will be cut off or lost.

**Keep an eye on it**

A small bar on the desktop, or a panel at the icon next to the clock, shows what is in use. Blue means in use. Red is kept for the camera, microphone, location and screen.

It comes in light and dark, and in English, Spanish, German, French, Brazilian Portuguese and Hindi. Native speakers haven't checked the translations yet, so corrections are welcome.

## Private and safe

- **It collects nothing.** No account, no history, no logs, and no code to go online. [PRIVACY.md](PRIVACY.md) lists what it looks at and what it saves.
- **It asks first.** Nothing is closed, deleted, moved or renamed without your yes.
- **You can check it.** All the code is here, and every download carries GitHub's proof that it was built from it. [SECURITY.md](SECURITY.md) shows how to check that, and how to report a problem privately.

## On a Mac

The Mac edition is a small port in the menu bar. Its menu shows who uses the microphone, who plays sound, what is on which port, what keeps the Mac awake and what stops a drive from ejecting. **Check a File, Folder or Drive…** answers for anything else.

It is new, in English only, and tested mostly by GitHub's own Macs, so please [say](../../issues) what doesn't work. Good to know:

- The first time, macOS refuses to open it, because it isn't notarized by Apple. Go to **System Settings > Privacy & Security** and choose **Open Anyway**.
- macOS doesn't tell apps which program has the camera, only that it is on. Location and screen recording aren't shown at all.
- It sees your own programs, not those of other users or most of the system's.

## Good to know

<details>
<summary><b>Known limits on Windows</b></summary>

- Programs that run as administrator, or as another user, only show up fully after **Check as administrator**. Parts of Windows can't be closed from here.
- If several copies of a program are running, Windows doesn't say which one has the camera, so the app won't close one for you.
- Dragging files in doesn't work while it runs as administrator, because Windows blocks it. Paste the path instead.
- Windows doesn't always say which program is behind a refused eject.
- "Delete, move or rename" works on paths of up to 260 letters.

</details>

## Build it yourself

<details>
<summary><b>What you need, where things are, and how to test and release</b></summary>

You need [Rust](https://rustup.rs). On Windows you also need the Microsoft C++ Build Tools, and on a Mac Xcode's command line tools.

```
cd rust && cargo build --release       Windows: target\release\PortHolder.exe
sh mac/bundle.sh                       Mac: dist/PortHolder-mac.zip
```

| Folder | What is in it |
|---|---|
| [rust](rust) | The Windows app. It talks to Windows directly; its only dependency is `windows-sys`. |
| [rust/icons](rust/icons) | The icons, as one small font. `make.py` makes it again if you add one. |
| [mac](mac) | The Mac app |
| [store](store) | The Microsoft Store package |

`cargo test --workspace` in `rust` and `cargo test` in `mac` run the tests. `sh mac/try.sh` tries the built Mac app for real. The words are in [rust/src/lang.rs](rust/src/lang.rs); set `PORTHOLDER_LANG=de` to try a language. A test fails if a translation is missing.

To release, raise the version in the three `Cargo.toml` files, describe it in [CHANGELOG.md](CHANGELOG.md) and push a tag such as `v0.6.1`. GitHub builds everything and prepares a draft release.

</details>

Found something wrong, or missing? [Tell me](https://github.com/affan-jamal/PortHolder/issues). What changed is in [CHANGELOG.md](CHANGELOG.md).

## Licence

[MIT](LICENSE). The icons are from [Phosphor](https://phosphoricons.com), also [MIT](rust/icons/LICENSE).
