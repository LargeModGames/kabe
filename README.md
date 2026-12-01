# kabe

Live shader wallpapers for Windows and Linux. *Kabe* (壁) is Japanese for "wall".

kabe draws a GPU shader as your desktop wallpaper: behind the desktop icons on Windows,
and on the background layer of Wayland compositors that have `wlr-layer-shell`.

> **Status:** early development. `kabe run` draws a WGSL shader as the wallpaper of each
> monitor on Windows and on Wayland compositors with `wlr-layer-shell`.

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

On Linux, the build needs the Wayland client library (the package `wayland` on Arch).

## Run

On Windows 11 (24H2 or newer), or on a Wayland compositor with `wlr-layer-shell`:

```
kabe run <shader.wgsl> [--fps N]
```

Ctrl+C ends the run. `kabe restore` in another terminal ends it too.

On Wayland:

- A monitor that is slower than the frame limit draws at its own rate.
- `kabe.mouse` follows the pointer only where no window covers the wallpaper.
- Stop other wallpaper programs first. A surface of another program on the background
  layer can cover the shader.

A wallpaper shader is a WGSL file that defines `main_image`. It reads the uniform block
`kabe`:

```wgsl
// kabe.resolution: vec2<f32>  size of the monitor in pixels
// kabe.mouse: vec2<f32>       cursor position in pixels, origin at the top left
// kabe.time: f32              seconds since the start, back at 0 after each hour
// kabe.delta: f32             seconds since the previous frame
// kabe.frame: u32             frame counter

fn main_image(frag_coord: vec2<f32>) -> vec4<f32> {
    let uv = frag_coord / kabe.resolution;
    return vec4<f32>(uv, 0.5 + 0.5 * sin(kabe.time), 1.0);
}
```

## License

kabe is licensed under the GNU General Public License, version 3 or later
([LICENSE](LICENSE)), with an additional permission to link the Steamworks SDK
([LICENSE-EXCEPTION](LICENSE-EXCEPTION)). Contributions are licensed the same way.
