<div align="center">

<img src="assets/redrawn.svg" width="112" alt="The icon of redrawn">

# redrawn

Your windows, redrawn.

[![CI](https://img.shields.io/github/actions/workflow/status/ShawnChiu/redrawn/ci.yml?branch=main&label=CI&labelColor=1f2527)](https://github.com/ShawnChiu/redrawn/actions/workflows/ci.yml?query=branch%3Amain)
[![Windows 11 24H2 or later](https://img.shields.io/badge/Windows_11-24H2%2B-5e696b?labelColor=1f2527)](#getting-started)
[![License: GPL 3.0](https://img.shields.io/badge/license-GPL--3.0-5e696b?labelColor=1f2527)](LICENSE)

</div>

![Three windows, on the left as Windows draws them and on the right with redrawn](https://github.com/user-attachments/assets/72ea7d5a-e71b-4157-b0a1-87ccf8bee671)

redrawn draws every window on the Windows desktop again, on all your screens, the way you like it. Windows can have
other corners, borders and shadows, blur behind them, other colours, and animations of your own. The real windows stay
where they are and take every click and key. Nothing about them is changed, so when redrawn ends, all is as it was.

## What you can do

### Give windows another look

Corners can be round, squircle, square, bevel, scoop, notch, anything in between, or a curve that you draw yourself. You
set all this in a small panel, and your real windows change while you move a slider. Every step can be undone, and with
one switch you see the windows as Windows draws them. Whoever would rather write settings can do so, too, and windows
change as soon as the file is saved.

![Sliders in the panel change the borders, corners and opacity of all windows, until all is undone](https://github.com/user-attachments/assets/ef60cb84-f1f9-403a-9e8c-6e03983e88db)

### Choose how they move

Windows open, close, move and change their size the way you like. Take one of the built-in animations and set its time
and its curve, or use a spring that swings as much as you want.

redrawn does not arrange windows, but it works together with tiling window managers. It has been tested with
[GlazeWM](https://github.com/glzr-io/glazewm), [komorebi](https://github.com/LGUG2Z/komorebi) and
[LeopardWM](https://github.com/jcardama/LeopardWM), and others should work, too. In this film, GlazeWM puts the windows
in their places.

![New windows come from below, and all of them swing to their places](https://github.com/user-attachments/assets/ec122149-c342-4454-9f86-8a43cf8e7d60)

### Make rules

Any setting can be for some windows only. Choose them by program or title, by whether they are dark or light, or by
whether they have the focus. A rule can also be for a time of day. For a new rule, say in the panel which windows it is
for, or just click one of them. Going from one look to the next can take as long as you like.

![A slider in the panel turns windows without the focus pale, but the favourites keep their colours](https://github.com/user-attachments/assets/c6278a51-0868-4bd6-97f0-8ce9135d4f8b)

### Draw the rest yourself

For everything else there are HLSL files. They can change the whole picture of a window at any time, or draw how it
opens, closes, moves or changes. The folder [docs/examples/shaders](docs/examples/shaders) has some to begin with, such
as [burn.hlsl](docs/examples/shaders/open/burn.hlsl) below. The panel can also start a new file for you from an example.

![A window burns away when it closes, and comes back the same way](https://github.com/user-attachments/assets/c5122df8-093d-4b15-ad3c-682530fe5cd1)

Every part of all this can be switched off.

## Getting started

redrawn needs Windows 11 24H2 or later. A first version for testing is among the
[releases](https://github.com/ShawnChiu/redrawn/releases). Install it with the `.msi` and open redrawn from the Start
menu, or unpack the `.zip` into any folder and start `redrawn-gui.exe`. The files are not signed, so Windows warns about
an unknown publisher.

You can also build the newest redrawn yourself:

1. Install [Git](https://git-scm.com/downloads/win) and [Rust](https://rustup.rs). On Windows, Rust needs Microsoft's
   C++ tools as well. If they are missing, its installer offers to get them. By hand, they are "Desktop development with
   C++" in the [installer of Visual Studio](https://visualstudio.microsoft.com/downloads/).
2. Run this. The first time, it also gets the version of Rust that redrawn needs.

   ```
   git clone https://github.com/ShawnChiu/redrawn
   cd redrawn
   cargo build --release --workspace
   target\release\redrawn-gui.exe
   ```

Either way, the panel opens. It can start redrawn, also each time you sign in. While redrawn runs, it has an icon in the
notification area. A click on it opens the panel, and its menu pauses or ends redrawn. Ctrl+Alt+Backspace pauses redrawn
and resumes it. If another program uses these keys already, that menu and `redrawn.exe toggle` do the same.

To update, install the new `.msi`, which ends redrawn and closes the panel first. Without the `.msi`, do that yourself,
and then unpack the new `.zip` into the same folder, or run `git pull` and the build again. Afterwards, start redrawn
from the panel.

If redrawn does not start, or is suddenly gone, look into `%LOCALAPPDATA%\redrawn\redrawn.log`. It writes there what
goes wrong. The panel's own settings, behind the gear, have a button that opens it.

## Settings

redrawn begins with a look of its own. What you change in the panel is written to `%APPDATA%\redrawn\config.toml`. You
can write that file yourself, too, and the panel leaves your comments and everything that it does not know in place.
[docs/examples/config.toml](docs/examples/config.toml) has all settings and says what they do. If there is a mistake in
your file, the panel and redrawn say where, and windows stay as they are.

This is the look from the top of this page:

```toml
[look]
corner = "squircle"
radius = 28
border = 2
border_color = ["#ffffffa0", "#ffffff20"]
shadow_size = 26
opacity = 0.6
blur = 24
```

To let windows burn, too, copy [burn.hlsl](docs/examples/shaders/open/burn.hlsl) to the same folder and add these lines:

```toml
open = { style = "burn.hlsl", time = 1, curve = "linear" }
close = { style = "burn.hlsl", time = 1, curve = "linear" }
```

## Commands

`redrawn.exe` can also be started by itself, and with `--config <file>` it reads its settings from another file. While it
runs, these commands are for shortcuts and scripts, such as those of a tiling window manager:

| Command | |
|---|---|
| `redrawn.exe pause` | shows windows as Windows draws them |
| `redrawn.exe resume` | draws them again |
| `redrawn.exe toggle` | pauses or resumes |
| `redrawn.exe quit` | ends redrawn |

## Good to know

- Whatever is always on top, such as the taskbar, menus and tooltips, is still drawn by Windows. So is the panel, until
  you turn off "Keep panel on top" in its settings.
- redrawn steps aside on a screen while a program is full-screen there. It does not draw the lock screen or the prompts
  of User Account Control.
- If a program that runs as administrator keeps a window on top, redrawn may have to step aside on that screen, too. A
  notification tells you if that lasts. Run redrawn as administrator as well, and it doesn't have to.
- For ten windows over a wallpaper that never stands still, blurred behind all of them, redrawn took about 1 % of a
  GeForce RTX 3070 Ti at 2560×1440 and 120 Hz, with one screen. Windows that go through an HLSL file all the time take
  more, and are seen one frame late.

## Thanks

To [LeopardWM](https://github.com/jcardama/LeopardWM). Working on
[a layout for its overview](https://github.com/jcardama/LeopardWM/pull/267) gave me both the idea for redrawn and the
way it draws windows.

To [ADeltaX](https://blog.adeltax.com/dwm-thumbnails-but-with-idcompositionvisual/), whose article shows how to get live
pictures of other windows.

The paintings in the pictures are by Johan Christian Dahl and in the public domain. The wallpaper is his
[View of Dresden by Moonlight](https://commons.wikimedia.org/wiki/File:Johan_Christian_Dahl_-_View_of_Dresden_by_Moonlight_-_Google_Art_Project.jpg)
from 1839.

## License

Copyright (C) 2026 redrawn contributors

redrawn is free software under the [GNU General Public License, version 3](LICENSE).
