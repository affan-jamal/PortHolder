# Changes

## 0.6.2

The first published version, and the first one called PortHolder. Until now it was called What's using it?

- New icon: a network port with gold contacts, in place of the plug. You drag it onto a window as before.
- Fixed: with the details of a program folded out, the mouse wheel did nothing while the mouse was on their text.
- Fixed: the app could crash when a button was pressed.
- Fixed: a program that had just ended could still count as running for a moment.
- Safer, after a security audit:
  - Windows' own libraries are only loaded from the system folder, so a fake one lying next to the app, in Downloads for example, can't run.
  - Other programs can't crash the app with a forged message, and can't make its administrator window look at something by itself.
  - Delete, move and rename do nothing when the place was swapped for another one while the app waited.
  - "Force to close" always acts on the program it names.
  - A program that merely calls itself svchost.exe no longer passes for a part of Windows. Names can't add lines to a question or hide their ending.

## 0.6.1

It was never published.

- Fixed: pressing **Check again** when nothing had changed emptied the list.
- Scrolling, tabs and dialogs now move at your screen's own refresh rate, such as 165 Hz.
- New icons everywhere, one accent colour, and a new app icon. The menu next to the clock has icons too, and is dark or light like the app.
- In the settings, every choice and switch ends at the same edge.

## 0.6.0

The first complete version. It was never published.

- **Windows**: shows which program is using a file, folder, USB drive, camera, microphone, location, screen recording, sound or port, or keeps the PC awake, and lets you close it.
- Can wait until a file or drive is free, then tell you, or delete, move, rename or eject it.
- A small bar on the desktop or a panel next to the clock shows what is in use at a glance.
- **Mac**: an early version for the menu bar. Please report what doesn't work.
