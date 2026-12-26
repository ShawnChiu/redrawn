# redrawn

Your windows, redrawn.

![The same three windows, on the left as Windows draws them and on the right with redrawn](docs/comparison.png)

redrawn draws every window on the Windows desktop again, the way you like it: with other corners, borders and shadows,
with blur behind it, in other colours, and with animations of your own. The real windows stay where they are and take
every click and key. Nothing about them is changed, so when redrawn ends, all is as it was.

## What you can do

### Give windows another look

All windows change as soon as you save the settings. Corners can be round, squircle, square, bevel, scoop, notch,
anything in between, or a curve that you draw yourself.

![Settings are typed, and with every line the windows look different](docs/look.webp)

### Choose how they move

Windows open, close, move and change their size the way you like. Take one of the built-in animations and set its time
and its curve, or use a spring that swings as much as you want.

![New windows come from below, and all of them swing to their places](docs/motion.webp)

### Make rules

Any setting can be for some windows only: by program, title or time of day, for dark or light windows, for the one with
the focus or for all others. Going from one look to the next can take as long as you like.

![Windows without the focus turn pale, but the music keeps its colours](docs/rules.webp)

### Draw the rest yourself

For everything else there are HLSL files. They can change the whole picture of a window at any time, or draw how it
opens, closes, moves or changes. The folder [docs/examples/shaders](docs/examples/shaders) has some to begin with, such
as [burn.hlsl](docs/examples/shaders/open/burn.hlsl):

![Windows burn away when they close, and come back the same way](docs/shaders.webp)

Every part of all this can be switched off.

## Getting started

redrawn needs Windows 11 24H2 or later. There is nothing to download yet, so you have to build it:

1. Install [Rust](https://rustup.rs). On Windows, Rust needs Microsoft's C++ tools as well. If they are missing, its
   installer offers to get them. By hand, they are "Desktop development with C++" in the
   [installer of Visual Studio](https://visualstudio.microsoft.com/downloads/).
2. Run this in the folder of redrawn:

   ```
   cargo build --release
   target\release\redrawn.exe
   ```

Ctrl+Alt+Backspace hides redrawn and shows it again. Ctrl+C in its console ends it.

## Settings

redrawn begins with a look of its own. For another one, copy [docs/examples/config.toml](docs/examples/config.toml) to
`%APPDATA%\redrawn\config.toml`. That file has all settings and says what they do. If there is a mistake in it, redrawn
says where, and windows stay as they are.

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

There are some options for the command line, too:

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
  and one screen.
- Only the primary screen is drawn.
- Whatever is always on top, such as the taskbar, menus and tooltips, is still drawn by Windows.
- redrawn steps aside while a program is full-screen. It does not draw the lock screen or the prompts of User Account
  Control.
- For ten windows over a wallpaper that never stands still, the built-in look took about 1 % of a GeForce RTX 3070 Ti at
  2560×1440 and 120 Hz. Windows that go through an HLSL file all the time take more, and are seen one frame late.
- The programs in the pictures are mock-ups. What redrawn makes of them is real.

## Thanks

To [ADeltaX](https://blog.adeltax.com/dwm-thumbnails-but-with-idcompositionvisual/), whose article shows how to get live
pictures of other windows.

## License

Copyright (C) 2026 ShawnChiu

redrawn is free software under the [GNU General Public License, version 3](LICENSE).
