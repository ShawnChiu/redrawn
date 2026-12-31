# redrawn

Your windows, redrawn.

![The same three windows, on the left as Windows draws them and on the right with redrawn](docs/comparison.png)

redrawn draws every window on the Windows desktop again, the way you like it: with other corners, borders and shadows,
with blur behind it, in other colours, and with animations of your own. The real windows stay where they are and take
every click and key. Nothing about them is changed, so when redrawn ends, all is as it was.

## What you can do

### Change it all in a small panel

The panel floats over your desktop. Move a slider or drag a point of a corner, and your real windows change while you do
it. Every step can be undone, and with one button you see the windows as Windows draws them.

![The panel, on the left with a corner that is drawn by dragging its points, on the right with a new rule for a window](docs/panel.png)

### Give windows another look

Corners can be round, squircle, square, bevel, scoop, notch, anything in between, or a curve that you draw yourself.
Whoever would rather write settings can do so, too: windows change as soon as the file is saved.

![Settings are typed, and with every line the windows look different](docs/look.webp)

### Choose how they move

Windows open, close, move and change their size the way you like. Take one of the built-in animations and set its time
and its curve, or use a spring that swings as much as you want.

![New windows come from below, and all of them swing to their places](docs/motion.webp)

### Make rules

Any setting can be for some windows only: by program, title or time of day, for dark or light windows, for the one with
the focus or for all others. For a new rule, say in the panel which windows it is for, or just click one of them. Going
from one look to the next can take as long as you like.

![Windows without the focus turn pale, but the music keeps its colours](docs/rules.webp)

### Draw the rest yourself

For everything else there are HLSL files. They can change the whole picture of a window at any time, or draw how it
opens, closes, moves or changes. The folder [docs/examples/shaders](docs/examples/shaders) has some to begin with, such
as [burn.hlsl](docs/examples/shaders/open/burn.hlsl):

![Windows burn away when they close, and come back the same way](docs/shaders.webp)

Every part of all this can be switched off.

## Getting started

redrawn needs Windows 11 24H2 or later. There is nothing to download yet, so you have to build it:

1. Install [Rust](https://rustup.rs) 1.100 or later. On Windows, Rust needs Microsoft's C++ tools as well. If they are missing, its
   installer offers to get them. By hand, they are "Desktop development with C++" in the
   [installer of Visual Studio](https://visualstudio.microsoft.com/downloads/).
2. Run this in the folder of redrawn:

   ```
   cargo build --release --workspace
   target\release\redrawn-gui.exe
   ```

This opens the panel, which can start redrawn, also each time you sign in. While redrawn runs, it has an icon in the
notification area: a click opens the panel, and its menu pauses or ends redrawn. Ctrl+Alt+Backspace hides redrawn and
shows it again.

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
opacity = 0.72
blur = 24
```

To let windows burn, too, copy [burn.hlsl](docs/examples/shaders/open/burn.hlsl) to the same folder and add these lines:

```toml
open = { style = "burn.hlsl", time = 1, curve = "linear" }
close = { style = "burn.hlsl", time = 1, curve = "linear" }
```

`redrawn.exe` can also be started by itself, with these options:

| Option | |
|---|---|
| `--config <file>` | settings from another file |
| `--shader <file>` | an HLSL file for all windows, or with `notepad.exe=<file>` for those of one program, unless the settings say otherwise |
| `--no-xray` | windows in between show through as well, not only the wallpaper, unless the settings say otherwise |
| `--no-glass` | nothing shows through windows |
| `--no-motion` | no animations |
| `--plain` | windows as Windows draws them |

## Good to know

- This is an early version. It has only been tested on one computer, with Windows 11 build 26300, a GeForce RTX 3070 Ti
  and two screens.
- Whatever is always on top, such as the taskbar, menus and tooltips, is still drawn by Windows.
- redrawn steps aside on a screen while a program is full-screen there. It does not draw the lock screen or the prompts
  of User Account Control.
- If a program that runs as administrator keeps a window on top, redrawn may have to step aside on that screen, too. A
  notification tells you if that lasts. Run redrawn as administrator as well, and it doesn't have to.
- For ten windows over a wallpaper that never stands still, the built-in look took about 1 % of a GeForce RTX 3070 Ti at
  2560×1440 and 120 Hz. Windows that go through an HLSL file all the time take more, and are seen one frame late.
- The programs in the pictures are mock-ups. What redrawn makes of them is real.

## Thanks

To [ADeltaX](https://blog.adeltax.com/dwm-thumbnails-but-with-idcompositionvisual/), whose article shows how to get live
pictures of other windows.

## License

Copyright (C) 2026 ShawnChiu

redrawn is free software under the [GNU General Public License, version 3](LICENSE).
