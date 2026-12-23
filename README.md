<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/icon/kabe-lockup.svg">
    <img src="assets/icon/kabe-lockup-light.svg" alt="The kabe mark: the kanji for wall on a tile of dark glass, beside the name KABE" height="96">
  </picture>
</p>

# kabe

Live shader wallpapers for Windows and Linux. *Kabe* (壁) is Japanese for "wall".

kabe draws a GPU shader as your desktop wallpaper: behind the desktop icons on Windows,
and on the background layer of Wayland compositors that have `wlr-layer-shell`.

> **Status:** early development. `kabe run` draws a WGSL shader, a GLSL shader in the
> Shadertoy form or an HLSL pixel shader as the wallpaper of each monitor on Windows and on
> Wayland compositors with `wlr-layer-shell`. `kabe-gui` is a window to choose a wallpaper and to change its
> values. Version 0.1.0 is the first one to try, as a download for Windows.

## Plan for the first version

- Windows, and Wayland compositors with `wlr-layer-shell` (tested on Hyprland).
- One wallpaper for each monitor.
- Shaders in WGSL, GLSL shaders in the Shadertoy form, and HLSL pixel shaders, with one
  pass or several.
- A frame limit, and pause rules for a full-screen window and for battery power.
- A separate GUI program to browse and select wallpapers. The renderer runs alone, so
  the GUI uses no resources when it is closed.

## Install

On Windows 11 (24H2 or newer):

1. Download `kabe-0.1.0-windows-x64.zip` from the
   [releases](https://github.com/LargeModGames/kabe/releases) of this repository.
2. Unpack it into a folder of your choice, such as `Documents\kabe`. Keep the two programs
   and the folder `wallpapers` together.
3. Start `kabe-gui.exe`. The programs are not signed, so Windows can show "Windows
   protected your PC": choose "More info" and then "Run anyway".
4. Click a wallpaper, and then "Start".

The switch "Start kabe at login" is in the Settings of the window. To remove kabe, turn
that switch off, click "Stop", and delete the folder. Your settings and your own
wallpapers are in `%APPDATA%\kabe`.

On Linux, build kabe from its source.

## Build

```bash
cargo build --release
```

This builds two programs: `kabe`, the renderer, and `kabe-gui`, the window (see "The
window"). On Linux, the build needs the Wayland client library (the package `wayland` on
Arch).

## Run

On Windows 11 (24H2 or newer), or on a Wayland compositor with `wlr-layer-shell`:

```
kabe run [wallpaper] [--fps N] [--scale N] [--aa METHOD] [--covered RULE] [--battery RULE]
         [--config FILE]
```

A wallpaper is a shader file, a wallpaper folder or the name of a wallpaper of the library
(see below). The end of the file name says which language a shader has: `.wgsl` is WGSL,
`.glsl` and `.frag` are GLSL, and `.hlsl` is HLSL. Ctrl+C ends the run. `kabe restore` in another terminal
ends it too (see "Commands for a run").

`--fps N` is the frame limit (60 when it is not given). A monitor that is slower than
the frame limit draws at its own rate.

`--scale N` draws the picture at N percent of the width and the height of the monitor,
and the system makes it large again. The picture is softer, and a heavy shader costs much
less: at 50 the graphics card draws a quarter of the pixels. On Windows this needs DX12
(the default), and on Wayland the compositor needs `wp_viewporter`. Without them kabe
says so and draws at the full size. A shader gets the size of the smaller picture as its
resolution.

`--aa METHOD` smooths the jagged edges of the shader (anti-aliasing). Text and pictures
over the shader are not touched. The methods:

| Method | What it does | Cost |
|---|---|---|
| `off` | nothing | none |
| `fxaa` | one pass that softens the edges it finds; fine lines can still shimmer | very low |
| `smaa` | three passes that follow the shapes of the edges; fine lines can still shimmer | low |
| `ssaa` | the shader draws four points in each pixel: the smoothest picture | four times the shader |
| `taa` | the shader draws at a moving point in each pixel, and the frames are blended (the default) | low; a short trail behind fast motion |

On Wayland:

- `kabe.mouse` and `iMouse` follow the pointer only where no window covers the wallpaper.
- Stop other wallpaper programs first. A surface of another program on the background
  layer can cover the shader.

### Pause rules

kabe stops drawing when nobody can see the wallpaper, and on battery power. The last
picture stays on the screen. The clock of the shader does not stop, so the picture jumps
ahead when kabe draws again.

- **A covered monitor.** A monitor draws nothing while a window covers it. The other
  monitors draw on. `--covered draw` turns this rule off.
  - On Windows, a full-screen window and a maximized window are covers. kabe looks at the
    windows two times a second, so the picture can stand still for half a second after
    the window goes. A window that lets the desktop show through, such as a terminal with
    a see-through background, counts as a cover too.
  - On Wayland, the compositor tells kabe for each frame if it was shown
    (`wp_presentation`). A covered monitor draws two frames a second to ask again. With a
    compositor that does not have this protocol, no monitor pauses.
- **Battery power.** On battery power kabe draws nothing (`--battery pause`, the
  default). A run that starts on battery power shows its first picture and stops there.
  `--battery draw` draws as on mains power, and `--battery N` draws at most N frames per
  second.

### Settings file

`kabe run` reads its settings from the file `kabe.toml`. It looks for the file in
`%APPDATA%\kabe` on Windows, and in `$XDG_CONFIG_HOME/kabe` or `~/.config/kabe` on Linux.
`--config FILE` names another file.

```toml
shader = "survey-massif"   # a name of the library, or a path from the folder of this file
# shader = 'C:\wallpapers\star.glsl'   # a path with backslashes needs single quotes
fps = 60
scale = 100            # the picture size in percent, from 1 to 100
aa = "taa"             # or "off", "fxaa", "smaa", "ssaa"
covered = "pause"      # or "draw"
battery = "pause"      # or "draw", or a number: the frame limit on battery power
```

Each key is optional, and an option of the command line wins over the file. With `shader`
in the file, `kabe run` needs no argument.

A table `[monitor.NAME]` gives one monitor its own wallpaper, frame limit and
anti-aliasing:

```toml
[monitor.DISPLAY2]
shader = "calm.wgsl"
fps = 30
aa = "taa"
```

NAME is the name that the system gives the monitor, such as `DISPLAY1` on Windows and
`eDP-1` on Wayland. The end line of a run and `kabe status` show the names. A monitor with
no table draws the main wallpaper. A wallpaper, `--fps` or `--aa` on the command line
holds for each monitor.

The table `[values]` gives values to the wallpapers, in place of the `[define]` values of
their `wallpaper.toml` (see "Wallpaper folders"). A wallpaper takes each value whose name
it has, so one table sets the colours of each wallpaper that reads these names. A table
`[wallpaper.NAME]` is for the wallpaper in the folder NAME only, and it wins:

```toml
[values]
background = "#282828"
foreground = "#ebdbb2"
accent = "#fabd2f"

[wallpaper.survey-massif]
speed = 3.0
```

A value keeps its kind: a colour stays a colour, and only a whole number can stand for a
number with a fraction. A value of `[wallpaper.NAME]` that the wallpaper does not have is
skipped, and `kabe run` prints a line about it. `kabe shot` does not read the settings
file, so its picture has the values of the wallpaper.

### Commands for a run

A second `kabe` changes the run that is active:

```
kabe status
kabe state
kabe set <wallpaper> [--monitor NAME]
kabe reload [--config FILE]
kabe pause
kabe resume
kabe restore
```

- `kabe status` says what each monitor draws.
- `kabe state` says the same in a fixed form for a script, with a tab between the parts:
  one line for the run (`run`, the render scale, `drawing` or `paused`), then one line for
  each monitor (`monitor`, its name, its size, its frame limit, `drawing` or `paused`, the
  part of the monitor that no bar of the system covers as `left,top,right,bottom` in
  pixels, the path of its wallpaper).
- `kabe set` draws another wallpaper, on each monitor or with `--monitor` on one. A
  wallpaper with an error leaves the old one in place. The settings file does not change.
- `kabe reload` makes the run read its settings file again. The run takes what differs:
  the wallpapers, their values, the frame limits, the anti-aliasing and the pause rules. With `--config FILE`
  the run reads that file in place of its own, and the next plain `kabe reload` goes back
  to its own file. A file with an error changes nothing. An option that the run got on its
  command line still wins over the file. A new render scale needs a new run.
- `kabe pause` stops the drawing until `kabe resume`.
- `kabe restore` ends the run.

Only one run can be active for a user.

### Wallpaper folders

A wallpaper can be a folder with its shader and the file `wallpaper.toml`. `kabe run
<folder>` draws it, and the `shader` key of the settings file can name the folder.

```toml
name = "Star field"
author = "A name"
license = "MIT"
source = "https://example.com/star-field"
shader = "star-field.glsl"   # a path counts from this folder
fps = 30                     # this wallpaper needs no more frames in a second

[define]
speed = 0.25
steps = 20
accent = "#7aa2f7"
```

Only `shader` is needed. With `fps`, a monitor whose own frame limit is higher draws the
wallpaper at that rate: a picture that moves slowly costs less so. Each value of `[define]` is a number, `true`, `false` or a colour
in the form `"#rrggbb"`. The shader reads it by its name: kabe puts `#define speed 0.25`
before a GLSL shader and `const speed = 0.25;` before a WGSL shader. A colour is a `vec3`
with parts from 0 to 1. A shader that defines one of these names
itself gets an error, so take that line out of the shader. In GLSL, `true` and `false`
work in the code of the shader (`if (fast)`), but not in `#if`: use `1` and `0` there. An
HLSL shader declares these names itself, see "HLSL pixel shaders".

### Text over the picture

A table `[[text]]` in `wallpaper.toml` puts one line of text over the shader, such as a
clock. A wallpaper can have more than one:

```toml
[[text]]
text = "%H:%M"         # the local time, in the parts of strftime
x = 50                 # percent of the free width, from the left
y = 36                 # the top of the line, in percent of the free height
size = 16              # the height of the line, in percent of the shorter free side
align = "centre"       # the point of the line at x: "left" (default), "centre" or "right"
colour = "foreground"  # a colour of [define], or a colour such as "#c0caf5"

[[text]]
text = "%A %-d %B %Y"
x = 50
y = 54
size = 3
align = "centre"
font = "Inter"         # the family name of a font of the system
colour = "#7aa2f7"
```

`text`, `x`, `y`, `size` and `colour` are needed. The free part of the picture is the part
that no bar of the system covers: on Windows the monitor without the taskbar, and on
Hyprland the output without the edges that its bars keep. On other compositors it is the
whole picture. The wallpaper itself still fills the whole monitor. The `%` parts in `text` are those of
`strftime`: `%H:%M:%S` is the time, `%A` the day of the week, `%B` the month, and `%%` a
percent sign. The names of days and months are English. A colour that names a value of
`[define]` follows the settings file, so the palette of `[values]` colours the text too.
Without `font`, and for a font that the system does not have, kabe takes the sans-serif
font of the system. The text has the render scale of the picture, so it is softer below
100.

A line can show the track that a media player plays:

```toml
[[text]]
text = "{media.artist}: {media.title}   {media.position} / {media.length}"
x = 3
y = 90
size = 2
colour = "accent"
```

The parts are `{media.title}`, `{media.artist}`, `{media.album}`, `{media.position}` and
`{media.length}`. The last two are times such as `1:05`. A line with such a part is empty
while no player has a track. kabe reads the track from the media players of the system:
on Linux the players on the session bus (MPRIS), such as spotatui, a browser or mpv with
its MPRIS plugin, and on Windows the players that the media controls of Windows show. When
more than one player runs, kabe takes the one that plays. kabe looks once a second, and
only when a wallpaper shows the track.

Two more parts show the lyrics in time with the track: `{media.line}` is the line that is
sung now, and `{media.next}` the line after it. kabe asks LRCLIB (`lrclib.net`) for the timed
lyrics of each track: it sends the title, the artists and the length of the track there,
and only for a wallpaper with such a part. The two parts are empty for a song that LRCLIB
has no timed lyrics of, and while the song has not reached its first line.

A table `[[picture]]` puts the cover of the playing track over the shader, under the text:

```toml
[[picture]]
picture = "media.art"  # the cover of the playing track: the only picture for now
x = 3                  # percent of the free width, from the left
y = 73                 # the top of the cover, in percent of the free height
size = 10              # the side of the cover, in percent of the shorter free side
align = "left"         # the point of the cover at x: "left" (default), "centre" or "right"
round = 8              # how round the corners are: 0 (default) is a square, 100 a circle
```

`picture`, `x`, `y` and `size` are needed. The cover is a square: kabe takes the middle of
a cover that is not one. It is not there while no player has a track, and while the player
names no cover or kabe cannot load it. On Linux a player names its cover as a file or as an
address of the web. For an address of the web, kabe downloads the cover: this is the only
time that `kabe` uses the network besides the lyrics, and it does so only for a wallpaper
with such a table, one time for each track. On Windows the media session gives the cover itself, with no
download. The covers work for JPEG, PNG and WebP.

### The library

A wallpaper folder in the library has a name: the name of its folder. `kabe run`, `kabe
set`, `kabe shot` and the `shader` key of the settings file take the name in place of a
path, as in `kabe run survey-massif`. kabe looks for the name in two folders, in this
order:

1. Your own wallpapers: `%APPDATA%\kabe\wallpapers` on Windows, and
   `$XDG_DATA_HOME/kabe/wallpapers` or `~/.local/share/kabe/wallpapers` on Linux.
2. The wallpapers that come with kabe: the folder `wallpapers` beside the program on
   Windows, and `../share/kabe/wallpapers` from the program on Linux. A program that was
   built in the repository takes the folder `wallpapers` of the repository.

A name has no folder part. When no wallpaper of the library has the name, it is a path as
before, and `./survey-massif` is always a path.

### The wallpapers of the repository

The folder [wallpapers](wallpapers) has nineteen wallpapers. Fifteen are kabe's own: four
series of two, one of them also in Gruvbox colours, one instrument with a clock, two
scenes, and three that draw the sound the computer plays:

| Folder | Wallpaper |
| --- | --- |
| `survey-upland` | Survey Sheet: Upland. A contour map of gentle land with a lake and one stream. |
| `survey-massif` | Survey Sheet: Massif. A mountain range in hachures, with a tarn and its outflow. |
| `survey-massif-gruvbox` | Survey Sheet: Massif in Gruvbox colours. |
| `window-panes` | Window Light: Six Panes. The sun patch of a window on a bare wall. |
| `window-leaves` | Window Light: Leaf Light. The same patch with the light of a tree in it. |
| `fields-drift` | Colour Fields: Drift. Soft folds of light that drape across one side. |
| `fields-tide` | Colour Fields: Tide. Long level veils of light in the lower part. |
| `event-barrel` | Event Display: Barrel. A particle detector in cross-section with one event. |
| `event-chamber` | Event Display: Bubble Chamber. Curved tracks and spirals on faint beam lines. |
| `hud-core` | Head-Up Display: Core. Rings around a clock: the seconds, the minute, the hour and the playing track. |
| `vesper` | Vesper: Iridescent Forms. A ribbon of iridescent metal that turns towards the pointer. |
| `midnight-aurora` | Midnight Aurora. Northern light over dark ridges, with the playing track and its lyrics. |
| `sound-skyline` | Sound: Skyline. The spectrum as a row of bars that stand on the lower edge. |
| `sound-spindle` | Sound: Spindle. The spectrum as round bars around the middle line, with the bass in the middle. |
| `sound-scope` | Sound: Scope. The waveform as the glowing trace of an oscilloscope. |

```
kabe run survey-upland
```

Each of these takes its colours from three values of its `wallpaper.toml`: `background`
(the ground of the picture), `foreground` and `accent` (its lines and its light).
`vesper` has two more lights, `rose` and `gold`. Change them to the colours of your
theme: the table `[values]` of the settings file sets them for all of them at once. Each
one repeats within the hour, so it shows no jump when the clock of the shader starts
again.

The value `speed` in the `[define]` table says how fast a wallpaper moves. At 1, the
slowest, its slowest motion (the light, the sun patch, the turn of the detector) takes
one hour. At 6, the value that the wallpapers come with, it takes ten minutes.
Everything in the picture gets faster with it, and above about 6 some of the pictures
are no longer calm. Each motion is rounded to a whole number of turns in the hour, so
the picture repeats within the hour at each speed. A value below 1 counts as 1. A change
needs a new `kabe run`, `kabe set` or `kabe reload`. `vesper` and `midnight-aurora` move
faster: at 6 their loop takes two minutes and one minute.

`hud-core` shows the time, the date and the playing track with text lines (see "Text over
the picture"), and its rings follow the clock of the system.

The three `sound-` wallpapers follow the sound the computer plays (see "Sound"), and
nothing else moves them, so they have no `speed`. With no sound they rest: the bars lie
flat, and the trace is a faint level line.

Three have several passes and come from the playground of
[wgslift](https://github.com/LargeModGames/wgslift). They have their own colours, and the
values of their `[define]` tables change the scene:

| Folder | Wallpaper |
| --- | --- |
| `black-hole` | Black Hole. Light on its bent way around a black hole with a ring of hot gas. |
| `swell` | Swell. The open sea with a low sun: about 100,000 waves from a measured spectrum. |
| `coral` | Coral. Two substances on a grid that grow into coral, which ages, dies and grows again. |

They need more of the graphics card than the others. At 2560x1440 on an RTX 4070 Ti SUPER,
a frame of `swell`, `coral` and `black-hole` takes 0.6, 1.4 and 2.4 ms, and they hold about
90, 70 and 160 MB for each monitor. On a laptop, give them a frame limit or a render scale.
`black-hole` and `swell` repeat within the hour. `coral` keeps its state and goes on growing.

The last one is [wallpapers/star-nest](wallpapers/star-nest): "Star Nest" by Pablo Roman
Andrioli.

### A still picture

`kabe shot` draws one frame of a wallpaper with no window and saves it as a PNG picture:

```
kabe shot <wallpaper> <picture.png> [--size WxH] [--time S]
```

The picture has 480x270 pixels and shows the wallpaper after 10 seconds when the options
are not given. The pointer is in the centre of the picture. The file is not compressed. A
wallpaper with passes that keep a state first runs up to that time: the last second, or up
to 20 seconds for a simulation.

### WGSL

A WGSL wallpaper shader defines `main_image`. It reads the uniform block `kabe`:

```wgsl
// kabe.resolution: vec2<f32>  size of the picture in pixels
// kabe.mouse: vec2<f32>       cursor position in pixels, origin at the top left
// kabe.time: f32              seconds since the start, back at 0 after each hour
// kabe.delta: f32             seconds since the previous frame
// kabe.frame: u32             frame counter
// kabe.date: vec4<f32>        year, month (1 to 12), day, seconds since midnight
// kabe.media: vec4<f32>       the playing track: position and length in seconds,
//                             1 while it plays, 1 while a player has a track
// kabe.area: vec4<f32>        the free part of the picture in pixels: left, top,
//                             right, bottom, with the origin at the top left
// kabe.audio: vec4<f32>       the sound: bass, mid, treble and their mean
// kabe.audio_att: vec4<f32>   the same four, smoothed
// kabe.level: vec2<f32>       the loudness of the left and of the right channel
// kabe_audio_texture          spectrum (row 0) and waveform (row 1), 512x2
// kabe_audio_sampler          a linear sampler for it

fn main_image(frag_coord: vec2<f32>) -> vec4<f32> {
    let uv = frag_coord / kabe.resolution;
    return vec4<f32>(uv, 0.5 + 0.5 * sin(kabe.time), 1.0);
}
```

`kabe.date` has the local time of the system, so a shader can draw a clock or follow the
time of day. `kabe shot` takes the time of the moment of the shot. `kabe.media` follows the
media players of the system, as the text parts in "Text over the picture" do. A GLSL shader
reads the same four numbers as `kabe_media`. `kabe.area` is the part of the picture that no
bar of the system covers (see "Text over the picture"): a shader can keep its frame or its
marks in it.

### Sound

A wallpaper with `audio = true` in its `wallpaper.toml` reacts to the sound the computer
plays: a loopback of the default output on Windows, the monitor of the default output
through PulseAudio or pipewire-pulse on Linux. kabe listens only while such a wallpaper is
drawn, and stops a second or two after the last frame. Other wallpapers read silence.

`kabe.audio` has the bass (20 to 250 Hz), the mid (250 Hz to 4 kHz), the treble (4 to 16
kHz) and their mean, as MilkDrop gives them: each against its own average of the last
seconds, so 1 is normal loudness at any volume, 0 is silence, and a hit after a quiet part
goes far above 1. `kabe.audio_att` rises as fast and falls slower. `kabe.level` has the
loudness of the left and of the right channel as the needle of a VU meter shows it: it
rises and falls with the weight of a needle, 0 is silence, 1 is 0 VU, and the loudness of
the last seconds sits 3 dB under that at any volume. A needle stops at 2.

The texture has the layout of Shadertoy's sound input: row 0 is the spectrum from 20 Hz to
20 kHz on a log scale, row 1 the newest waveform with 0.5 for zero. The waveform starts
where the sound rises through zero, so a drawn wave stands still, and it is scaled to
fill the range at any volume. Read the texture with
`textureSampleLevel(kabe_audio_texture, kabe_audio_sampler, vec2(x, 0.25), 0.0)` for the
spectrum, and `y = 0.75` for the waveform. A GLSL shader reads the same values as
`kabe_audio`, `kabe_audio_att` and `kabe_level`, and the texture as `iChannel0`. A still
(`kabe shot`, a picture in the window) draws a test sound that kabe makes itself: a beat
with a bass line and a melody, the same at the same time, so a still shows what the
wallpaper does with sound.

### GLSL in the Shadertoy form

A GLSL wallpaper shader has the form that Shadertoy uses. It defines `mainImage` and reads
these inputs:

```glsl
// iResolution: vec3   size of the picture in pixels (z is 1)
// iMouse: vec4        xy is the cursor position in pixels, zw is 0
// iTime: float        seconds since the start, back at 0 after each hour
// iTimeDelta: float   seconds since the previous frame
// iFrame: int         frame counter
// iDate: vec4         year, month (0 to 11), day, seconds since midnight
// iArea: vec4         the free part in pixels: left, bottom, right, top

void mainImage(out vec4 fragColor, in vec2 fragCoord) {
    vec2 uv = fragCoord / iResolution.xy;
    fragColor = vec4(uv, 0.5 + 0.5 * sin(iTime), 1.0);
}
```

As on Shadertoy, `fragCoord` and `iMouse` have their origin at the bottom left, the month
of `iDate` counts from 0, and the alpha value of `fragColor` is not used. The differences from Shadertoy:

- Only the inputs above exist, and `iArea` is kabe's own. `iChannel0` is the sound (see
  "Sound") in a wallpaper with `audio = true`. In a wallpaper folder, `iChannel0` to
  `iChannel3` can be the buffers of other shaders, and then `iChannelResolution` has their
  sizes (see "Several passes"). kabe has no picture files as inputs yet.
- kabe does not know the mouse buttons. `iMouse.xy` follows the pointer all the time,
  and a shader never sees a click.
- The shader must not have a `#version` line.

### HLSL pixel shaders

An HLSL wallpaper is a normal Direct3D pixel shader with the entry point `main`.
[wgslift](https://github.com/LargeModGames/wgslift) translates it, and kabe reads it as HLSL
2021. It declares the values that it needs, in any `cbuffer` or outside of one, and kabe
fills them by their names:

```hlsl
cbuffer Frame {
    float2 resolution;
    float time;
};
float speed = 1;                // a value of [define], or else this default

float4 main(float4 position : SV_Position, float2 uv : TEXCOORD0) : SV_Target {
    return float4(uv, 0.5 + 0.5 * sin(time * speed), 1);
}
```

`uv` goes from 0 at the top left to 1. The alpha value of the result is not used. These are
the names, in small or capital letters and with or without `_`. A name that starts with
`time`, `resolution`, `mouse` or `frame` can have a `g`, `i`, `u` or `f` before it (`iTime`,
`g_Resolution`):

| Name | Value |
| --- | --- |
| `time`, `seconds`, `totalTime`, `elapsedTime`, `globalTime`, `gameTime`, `currentTime` | seconds since the start, back at 0 after each hour |
| `frame`, `frameCount`, `frameIndex`, `frameNumber` | the frame counter |
| `resolution`, `viewport`, and `screen`, `viewport`, `render`, `target`, `output` or `window` with `Size` | the size of the picture in pixels. A `float4` has 1 / size after it |
| `mouse`, `cursor`, `pointer`, also with `Pos` or `Position` | the pointer from 0 to 1, with the origin at the top left. The value for a pressed button (`mouseDown`) is always 0 |
| `delta`, `deltaTime`, `timeDelta`, `frameTime`, `dt` | seconds since the previous frame |
| `texelSize`, `pixelSize`, `invResolution`, `inverseResolution`, `rcpResolution` | 1 / size of the picture |
| `kabe_date`, `kabe_media`, `kabe_area`, `kabe_audio`, `kabe_audio_att`, `kabe_level` | the `float4` (`float2` for the last one) that WGSL reads as `kabe.date` and so on |

- A value of `[define]` goes to the member with the same name, and it wins over the names of
  the table. A colour fits a `float3`, or a `float4` with the alpha value 1.
- A member that has no value and no default is 0. `kabe run` and `kabe shot` print its name.
- The sound (see "Sound") is the texture `Texture2D<float> kabe_audio_texture`, for a
  sampler of any name. Other textures come from the passes of a wallpaper folder.
- A pixel shader for Windows Terminal runs as it is. `shaderTexture`, the text of the
  terminal, is empty.
- An `#include` reads a file beside the shader.

### Several passes

A wallpaper folder can have more than one shader. `shader` stays the one that draws the
picture. Each table `[[pass]]` is a shader that runs before it, from the top of the file to
the bottom, and draws into a texture that the later ones read. This is a trail behind a
moving spot, with a buffer as on Shadertoy:

```toml
shader = "image.glsl"
bind = { iChannel0 = "trail" }           # iChannel0 of image.glsl

[texture.trail]

[[pass]]
file = "trail.glsl"
to = "trail"
bind = { iChannel0 = "trail.previous" }  # what the texture had in the last frame
```

```glsl
// trail.glsl: the spot of this frame over the last picture, a little darker.
void mainImage(out vec4 c, in vec2 p) {
    vec2 spot = iResolution.xy * (0.5 + 0.4 * vec2(cos(iTime), sin(2.0 * iTime)));
    float light = smoothstep(0.05, 0.0, distance(p, spot) / iResolution.y);
    vec4 last = iFrame == 0 ? vec4(0.0) : texture(iChannel0, p / iResolution.xy);
    c = max(vec4(light), 0.97 * last);
}
```

A Shadertoy shader with Buffer A to D gets a texture and a pass for each buffer, and
`common = "common.glsl"` for its Common tab. A pass is a GLSL or an HLSL file, beside
`wallpaper.toml`. An HLSL shader reads a texture under its own name, so it needs `bind` only
when the names differ or for a part such as `trail.previous`. HLSL files can `#include`
other files of the folder.

The keys of a `[[pass]]`:

| Key | Meaning |
| --- | --- |
| `file` | the shader file |
| `to` | the texture that a pixel shader draws |
| `pixel`, `compute`, `vertex` | the entry points in HLSL. Without one it is the pixel shader `main` |
| `bind` | for a name in the shader, the texture or buffer: `name`, or `name.previous`, `name.mip`, `name.above` (the next larger level), `name.below` |
| `once` | runs at the start and after a change of the size only |
| `simulate` | runs in steps of 1/60 second, at any frame rate from 10 up |
| `repeat` | runs this often in a frame or in a step, at most 256 times |
| `mips` | runs for each smaller mip level of this texture, or from the smallest up with `"name.reverse"` |
| `threads` | the threads of a compute shader. By default one for each texel or element that it writes |
| `blend` | `"add"` or `"alpha"`: mixes with what the target has |
| `draw` | what the vertex shader draws: `{ vertices = 6, instances = 100, topology = "triangle-list" }`. `instances` can name a buffer |
| `depth` | a texture with the format `depth32float` |

What the passes share:

| Table | Keys |
| --- | --- |
| `[texture.NAME]` | `format` (a WebGPU name, `rgba16float` by default), `size = [512, 512]` or `[256, 256, 3]` with layers, or `scale = 0.5` for a part of the picture, `mips` |
| `[buffer.NAME]` | `count`: the number of elements of a structured buffer |
| `[sampler.NAME]` | `nearest`, `address = ["repeat", "clamp"]` (or `"mirror"`), `anisotropy`. Without the table the name says it: `pointWrap`, `linearClamp` |
| `[camera]` | `start = [18, 28, 4.2]` (up, around, distance), `target`, or `eye` for a fixed place, `roll`, `fov`, and a slow movement: `drift = { pitch = 1, yaw = 5, seconds = 90 }` |

An HLSL shader gets these names besides those of "HLSL pixel shaders":

| Name | Value |
| --- | --- |
| `eye`, `eyePos`, `cameraPos`, `viewPos` | the place of the camera |
| `camera`, `cameraBasis`, `viewRotation` as a `float3x3` | the directions right, up and forward, as its rows |
| `zoom` | the tangent of half the angle of view |
| `iteration` | the number of the run in this frame, for `repeat` and `simulate` |

- In a pass, `resolution` and the pointer count in the texture that it draws. `frame` starts
  at 0 when the textures are new, so also after a change of the size.
- A pass cannot read the texture that it writes. It reads `name.previous`, or another mip
  level.
- Anti-aliasing with `taa` or `ssaa` is off for such a wallpaper, because it needs the scene
  in one shader. `fxaa` and `smaa` work on the picture.
- Each texture is in the memory of the graphics card for each monitor. One of `rgba16float`
  in the size of the picture has 28 MB at 2560x1440.

## The window

`kabe-gui` is a window for what the commands above do: it shows the wallpapers of the
library, changes what a run draws, and writes the settings file. It is a separate
program, and it ends fully when its window closes, so the renderer is as light as
without it.

- **Library.** The top of the window draws the wallpaper of the chosen display, live.
  Under it are the wallpapers of the library as still pictures, with a search and the
  parts "Shipped" and "Mine". Choose a display at the top right ("All monitors" or one of
  them), then click a wallpaper: the desktop shows it at once. The column at the right
  has a field for each value of the wallpaper. A change goes to the desktop while you
  make it, and into the table `[wallpaper.NAME]` of the settings file. While a pause rule
  holds the monitor, as on battery power, the desktop shows one new picture for each
  change and then stands still: the column says "Paused by a rule", and the picture in
  the window moves on.
- **Settings.** The frame limit, the render scale, the anti-aliasing, the pause rules, the
  palette (the table `[values]`), the frame limit and the anti-aliasing of each monitor,
  the start at login, and the folders of kabe. The window takes its own colours from the
  palette. A new render scale needs a new run.
- **Editor.** One wallpaper, with its picture large and a dock beside it. "Edit" in the
  Library opens the wallpaper of the chosen display. A wallpaper that came with kabe opens
  as a copy in your own wallpaper folder. With no wallpaper open, the Editor has three
  starts (a head-up display, an empty WGSL shader, a Shadertoy GLSL shader) and the list
  of your own wallpapers.
  - *Layers.* The shader, the pictures and the text lines. "Add layer" has ready ones: a
    clock, the date, the playing track, its cover and its lyrics. Click a text line or a
    picture on the picture and drag it, or move it with the arrow keys (with Shift in
    larger steps). The fields change its text, place, size, side, font and colour.
  - *Shader.* The text of the shader that draws the picture. An error marks its line, and
    the picture keeps the last version that worked. "Open in my editor" opens the file in
    your own program, and kabe reads the file again when that program saves it, as it does
    with the files of the other passes.
  - *Values.* The names, the kinds and the defaults of the table `[define]`.
  - *Details.* The name, the author and the licence of the wallpaper, and its files.

  While the Editor shows, the desktop draws each change a moment later. The changes are
  in a working folder (`editing`, beside your wallpaper folder) until Save writes the
  wallpaper, and they stay there when the window closes. Revert puts back the wallpaper
  as it was saved. Save as goes on with a copy.

  Export writes the wallpaper as one file, `NAME.kabe`: a zip file with stored entries,
  which each zip program opens. Open, or `kabe-gui FILE.kabe`, unpacks such a file into
  your wallpaper folder. A zip file that another program compressed is not read.
- **OK and Cancel.** Until OK, the window changes only the run. OK writes `kabe.toml`,
  and it keeps the comments and the order of a file that you wrote by hand. Cancel puts
  back what `kabe.toml` says. The close button of the window counts as OK.
- **Start and Stop.** The window starts a run with no console window. The output of that
  run goes to the file `kabe.log`: in `%LOCALAPPDATA%\kabe` on Windows, and in
  `$XDG_STATE_HOME/kabe` or `~/.local/state/kabe` on Linux. The run goes on when the
  window closes. When the settings file has no wallpaper yet, Start keeps the wallpaper
  that you clicked, because a run needs one.
- **Add wallpaper.** Takes a shader file, or the `wallpaper.toml` of a wallpaper folder,
  and copies it into your own wallpaper folder.

The window needs the program `kabe` in its own folder to start a run.

The switch "Start kabe at login" takes effect at OK. On Windows it writes a value `kabe`
under the `Run` key of your user, which starts `kabe-gui --start`: that starts a run with
no window and ends at once. On Linux it writes the file `~/.config/autostart/kabe.desktop`
(or the one in `$XDG_CONFIG_HOME`), which starts `kabe run`. A session that starts no
autostart files needs the line that the Settings screen shows, such as `exec-once = ...`
in the settings of Hyprland.

The switch "Open .kabe files with kabe" takes effect at OK too. With it, a double click on
a `.kabe` file opens the wallpaper in the Editor. On Windows it writes keys under
`Software\Classes` of your user. On Linux it writes a MIME type file and a launcher entry
in `$XDG_DATA_HOME` or `~/.local/share`.

## License

kabe is licensed under the GNU General Public License, version 3 or later
([LICENSE](LICENSE)), with an additional permission to link the Steamworks SDK
([LICENSE-EXCEPTION](LICENSE-EXCEPTION)). Contributions are licensed the same way.

The starts of a new wallpaper in `crates/kabe-gui/templates/` are free of copyright
(CC0 1.0), so a wallpaper that begins from one can have any license.

A wallpaper in `wallpapers/` can have its own license. "Star Nest" by Pablo Roman
Andrioli is under the MIT license
([wallpapers/star-nest/LICENSE](wallpapers/star-nest/LICENSE)). `black-hole`, `swell` and
`coral` are under the MIT license too, each with its text in the folder. The other
wallpapers are kabe's own and have the license of kabe.

The window draws its wide capitals in the font "Syncopate" by Astigmatic, which is in
`crates/kabe-gui/fonts` and in the program `kabe-gui`. It is under the Apache License,
Version 2.0 ([crates/kabe-gui/fonts/LICENSE.txt](crates/kabe-gui/fonts/LICENSE.txt)).

SMAA in `kabe` is a port of SMAA by Jorge Jimenez and others, with its two lookup
textures in `crates/kabe/smaa`. It is under the MIT license
([crates/kabe/smaa/LICENSE.txt](crates/kabe/smaa/LICENSE.txt)).
