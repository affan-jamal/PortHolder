# PortHolder

**See what is using your files, drives, camera and ports.**

Windows says "this file is open in another program", but not in *which* one. This small app tells you, and lets you close it.

![A document is dropped on the window, and it says which program has it open](store/screenshots/3-file.png)

You may need it when:

- you want to delete, move or rename a file or folder, and Windows says it is open somewhere
- a USB drive won't eject, and you don't want to just pull it out
- the camera light is on, or the microphone icon shows, and you didn't expect it
- something plays sound and you can't find where
- the PC doesn't go to sleep by itself
- you are a developer, and port 3000 is already taken

It answers for:

- **Files and folders** that can't be deleted, moved or renamed
- **USB drives and SD cards** that won't eject
- **Camera, microphone, location and screen recording**: which program is using them right now
- **Sound**: which program is making it, with a mute button
- **Sleep**: what is keeping the PC awake (needs administrator)
- **Ports**: which program, and which project, is on port 3000

Free, open source, and one file of about 1 MB. It never uses the internet.

## Download

| | |
|---|---|
| **Windows 10 and 11** | `PortHolder-windows-x64.exe` from the [latest release](../../releases/latest). Nothing to install, just run it. |
| **Windows on ARM** | `PortHolder-windows-arm64.exe` |
| **Mac** (macOS 14.2 or later) | `PortHolder-mac.zip`. This is an early version, see [below](#on-a-mac). |

The files aren't signed yet, so Windows warns you the first time: choose **More info**, then **Run anyway**. Every file is built on GitHub from the code you see here. To check one yourself: `gh attestation verify <file> --repo affan-jamal/PortHolder`.

## What it can do

![Port 39000 is used by Node.js, with the project's name, who can connect and the program's place](store/screenshots/5-port.png)

- **Ask about something**: drop a file or folder on the window, or type a path, a port number or a program's name.
- **See everything at once**: the tabs at the top light up for what is in use. Press one to see only that.
- **Drag the port icon** onto any window to see what that program is using.
- **Fold out the details**: each port and who can reach it, the open files, where the program is and how long it has been running.
- **Check again** looks once more. The arrows turn while it does.
- **Close it**: a program is asked to close, so it can offer to save first. If it doesn't, you can force it. The app always asks first, and says what will be cut off or lost.
- **Don't want to wait?** Let it tell you when a file is free, or delete, move, rename or eject as soon as nothing uses it any more. Deleting uses the Recycle Bin, and nothing is ever replaced.
- **Win + Alt + U** opens it from anywhere.

The gear at the top has the rest:

- **Light or dark**, or the same as Windows
- **See what's in use at a glance**: a small bar on the desktop, or a panel at the icon next to the clock, with a red dot while something private is in use. Blue means in use; red is kept for the camera, microphone, location and screen
- **Right-click menu**: "What's using this?" on files, folders and drives in File Explorer
- **Start with Windows**

It is in English, Spanish, German, French, Brazilian Portuguese and Hindi. Native speakers haven't checked the translations yet, so corrections are welcome.

## On a Mac

The Mac edition is a small port in the menu bar. Its menu shows who uses the microphone, who plays sound, what is on which port, what keeps the Mac awake and what stops a drive from ejecting. **Check a File, Folder or Drive…** answers for anything else.

It is new, in English only, and tested mostly by GitHub's own Macs, so please [say](../../issues) what doesn't work. Good to know:

- The first time, macOS refuses to open it, because it isn't notarized by Apple. Go to **System Settings > Privacy & Security** and choose **Open Anyway**.
- macOS doesn't tell apps which program has the camera, only that it is on. Location and screen recording aren't shown at all.
- It sees your own programs, not those of other users or most of the system's.

## Privacy

It collects nothing, keeps no history and writes no logs. [PRIVACY.md](PRIVACY.md) lists what it looks at and what it saves.

## Build it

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

## Known limits on Windows

- Programs that run as administrator, or as another user, only show up fully after **Check as administrator**. Parts of Windows can't be closed from here.
- If several copies of a program are running, Windows doesn't say which one has the camera, so the app won't close one for you.
- Dragging files in doesn't work while it runs as administrator, because Windows blocks it. Paste the path instead.
- Windows doesn't always say which program is behind a refused eject.
- "Delete, move or rename" works on paths of up to 260 letters.

## Licence

[MIT](LICENSE). The icons are from [Phosphor](https://phosphoricons.com), also [MIT](rust/icons/LICENSE).
