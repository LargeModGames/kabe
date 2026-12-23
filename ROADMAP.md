# Roadmap

This file says where kabe is going. It is a direction, not a plan with dates.

## First version

- Windows, and Wayland compositors with `wlr-layer-shell`.
- More than one monitor.
- WGSL shaders, Shadertoy-style GLSL and HLSL pixel shaders, with one pass or several.
- A frame limit and pause rules.
- A separate GUI program to pick a wallpaper.

## End goal: the kinds of wallpaper

1. **Procedural shaders.** Fluid simulations, fractals, flowing gradients, mathematical
   patterns and abstract animations, made in real time.
2. **Photorealistic environments.** Oceans, clouds, black holes, mountains and whole
   landscapes, made mathematically on the GPU.
3. **Music-reactive wallpapers.** MilkDrop 2 and 3 presets through tidewarp, which react
   to the music that plays. Existing presets can be imported.
4. **Animated artwork.** Pictures with animated rain, hair, water, lighting, particles
   and parallax. This needs a layered scene system.
5. **Interactive wallpapers.** Water that ripples around the cursor, particles that
   follow the mouse, objects to interact with.
6. **Real-time simulations.** Solar systems, ecosystems, Conway's Game of Life, physics
   simulations and procedural worlds that keep changing.
7. **Functional wallpapers.** Clocks, calendars, weather, system temperatures, the
   playing music and its album art, through data integrations.
8. **Game-powered wallpapers.** A running game or game-engine scene as the background
   (Godot, Unity, Bevy, Minecraft), through embedding or capture of a separate program.
9. **Video wallpapers.** MP4, WebM, GIF and looping footage, with hardware-accelerated
   decoding.

## What each kind needs

| Kind | Needs |
| --- | --- |
| 1 | The shader host of the first version. |
| 2, 5, 6 | More than one pass and buffers that keep their content between frames (done), picture files as inputs. Kind 5 also needs mouse buttons. |
| 3 | Audio capture and tidewarp. |
| 4 | A scene format, picture decoding, particles. |
| 7 | Data sources and text drawing. |
| 8 | A second process, with window embedding or capture. |
| 9 | A video decoder with hardware support. |

## Features

"Possible" means that nothing in the design blocks it. It is not a promise.

| Feature | State |
| --- | --- |
| Windows support | Done |
| Native Linux support (Wayland) | Done (tested on Hyprland) |
| Open source (GPL-3.0) | Yes |
| Standalone WGSL shaders | Done |
| CLI control | Done (`kabe run`, `kabe restore`), more commands planned |
| A window to choose wallpapers | Done (`kabe-gui`: library, values, settings, editor) |
| Shadertoy imports | Partly: shaders with buffers, and no picture files as inputs |
| Steam Workshop | Planned |
| Native MilkDrop 2 and 3 | Through tidewarp |
| HLSL shader imports | Partly: pixel shaders with one pass and no textures, through wgslift |
| Multi-pass shaders | Possible |
| Compute shader wallpapers | Possible |
| Audio reactivity | Possible |
| Animated 2D scenes | Possible |
| Real-time 3D scenes | Possible |
| Video wallpapers | Possible |
| Web wallpapers | Possible |
| Application wallpapers | Possible |
| Visual wallpaper editor | Partly: layers of text and pictures over a shader, and the shader as text. A node graph for the shader is planned |

