# kabe

Live shader wallpapers for Windows and Linux. *Kabe* (壁) is Japanese for "wall".

kabe draws a GPU shader as your desktop wallpaper: behind the desktop icons on Windows,
and on the background layer of Wayland compositors that have `wlr-layer-shell`.

> **Status:** early development. This repository has the project skeleton only, and
> nothing draws yet.

## Plan for the first version

- Windows, and Wayland compositors with `wlr-layer-shell` (tested on Hyprland).
- One wallpaper for each monitor.
- Shaders in WGSL, and GLSL shaders in the Shadertoy form (single pass).
- A frame limit, and pause rules for a full-screen window and for battery power.
- A separate GUI program to browse and select wallpapers. The renderer runs alone, so
  the GUI uses no resources when it is closed.

## Build

```bash
cargo build --release
```

## License

kabe is licensed under the GNU General Public License, version 3 or later
([LICENSE](LICENSE)), with an additional permission to link the Steamworks SDK
([LICENSE-EXCEPTION](LICENSE-EXCEPTION)). Contributions are licensed the same way.
