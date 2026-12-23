# Changelog


## [Unreleased]

### Added

- The window shows which wallpapers react to sound: a mark on the tile and a line in the
  side panel of the Library. The Details tab of the Editor has a switch "Reacts to sound"
  (`audio = true` in `wallpaper.toml`).
- HLSL wallpapers: a file that ends in `.hlsl` is a Direct3D pixel shader with one pass. kabe
  fills its constant buffers by the names of their members (`time`, `resolution`, the values
  of `[define]`), so most shaders for Windows Terminal or for the wgslift playground with one
  pass run as they are.
- Wallpapers with several passes: `[[pass]]` in `wallpaper.toml` lists the shaders that run
  before the one of the picture, in HLSL or in GLSL. They share textures and buffers, which
  can keep the last frame, and there are compute and vertex shaders, mip levels, blending,
  simulation steps and a camera with a slow movement. So a Shadertoy shader with Buffer A to
  D can run.
- Three wallpapers with several passes: Black Hole, Swell (the open sea) and Coral.
- An HLSL shader can `#include` files that are beside it.
- `kabe shot` prints a line for each value of an HLSL shader that nothing sets, as `kabe
  run` does.
- A wallpaper can ask for fewer frames with `fps` in its `wallpaper.toml`. A monitor draws
  it at that rate when its own frame limit is higher. The Survey Sheet wallpapers ask for
  10 frames in a second.

### Changed

- The wallpapers Midnight Aurora and Massif (both sheets) draw the same picture with less
  work for the graphics card.

## [0.1.0] - 2026-12-09

### Added

- `kabe run <shader>` draws a WGSL shader as the wallpaper of each monitor on Windows,
  behind the desktop icons, with a frame limit (`--fps`).
- `kabe restore` ends a run from another terminal.
- `kabe run` and `kabe restore` work on Wayland compositors with `wlr-layer-shell`. The
  shader draws on the background layer of each monitor, and a monitor that is slower
  than the frame limit draws at its own rate.
- `kabe.time` starts again at 0 after each hour, so the motion of a shader stays even on
  a long run.
- `kabe run` draws GLSL shaders in the Shadertoy form (one pass, no textures). The end of
  the file name selects the language: `.wgsl` for WGSL, `.glsl` or `.frag` for GLSL.
- `kabe run` stops drawing on a monitor while a window covers it (`--covered`): a
  full-screen window, and on Windows a maximized window too. It pauses or limits the
  frame rate on battery power (`--battery`).
- On Windows too, a monitor that is slower than the frame limit draws at its own rate.
- `kabe run` reads its settings (`shader`, `fps`, `covered`, `battery`) from the file
  `kabe.toml` in the config folder of the user, or from the file that `--config` names.
  An option of the command line wins over the file.
- A wallpaper can be a folder with a shader and the file `wallpaper.toml`. The file names
  the shader and can give it values (`[define]`).
- The wallpaper "Star Nest" by Pablo Roman Andrioli, in `wallpapers/star-nest`.
- `kabe run --scale N` and the key `scale` of the settings file draw the picture at N
  percent of the monitor size, which is less work for the graphics card.
- `kabe shot <wallpaper> <picture.png>` draws one frame of a wallpaper with no window and
  saves it as a PNG picture.
- A value of `[define]` in `wallpaper.toml` can be a colour, such as `"#7aa2f7"`.
- A table `[monitor.NAME]` in `kabe.toml` gives one monitor its own wallpaper and frame
  limit.
- `kabe set <wallpaper>`, `kabe pause`, `kabe resume` and `kabe status` change and show
  the run that is active. `kabe set --monitor NAME` changes one monitor. Only one run
  can be active for a user.
- Eight own wallpapers in `wallpapers/`, in four series: Survey Sheet, Window Light,
  Colour Fields and Event Display. Each one takes its colours from three values of its
  `wallpaper.toml` and repeats within the hour. The value `speed` makes it move faster.
- A wallpaper of the library has a name, as in `kabe run survey-massif`. `kabe run`,
  `kabe set`, `kabe shot` and the `shader` key of `kabe.toml` look the name up in the
  wallpaper folder of the user, and then in the wallpapers that come with kabe.
- The tables `[values]` and `[wallpaper.NAME]` of `kabe.toml` give values to wallpapers,
  in place of the values of their `wallpaper.toml`: one palette for each wallpaper that
  reads it, and own values for one wallpaper.
- `kabe reload` makes the run read its settings file again, or with `--config` another
  file, and take what differs. `kabe state` says what the run draws in a fixed form for a
  script.
- `kabe-gui`, a window that shows the wallpapers of the library with the chosen one
  live. A click shows a wallpaper on the desktop at once, the values of a wallpaper and
  the settings of the run change while you watch, OK writes `kabe.toml` and Cancel puts
  back what was there. The window starts and stops the run, sets the start at login, and
  adds own wallpapers to the library. It says when a pause rule holds a monitor, as on
  battery power.
- `kabe.date` in WGSL and `iDate` in GLSL give a shader the local date and time: the year,
  the month, the day and the seconds since midnight.
- A table `[[text]]` in `wallpaper.toml` draws a line of text over the shader, with the
  local date and time in it: a clock or a date on each wallpaper.
- A line of `[[text]]` shows the track that a media player plays, with parts such as
  `{media.title}`, and `kabe.media` gives a shader its position and length. On Linux kabe
  reads the players of the system (MPRIS), so spotatui and each other player work.
- The wallpaper "Head-Up Display: Core", in `wallpapers/hud-core`: rings around a clock,
  with the date and the playing track.
- A table `[[picture]]` in `wallpaper.toml` draws the cover of the playing track over the
  shader. kabe reads it from a file, or downloads it when the player names an address of
  the web. "Head-Up Display: Core" shows it.
- On Windows kabe reads the playing track and its cover from the media sessions of the
  system, the players that the media controls of Windows show.
- Text, pictures and the new `kabe.area` (`iArea` in GLSL) keep clear of the taskbar on
  Windows and of the bars on Hyprland. "Head-Up Display: Core" draws its corners and its
  rings in that free part.
- `{media.line}` and `{media.next}` show the lyrics of the playing track in time with it,
  from the timed lyrics of LRCLIB. "Head-Up Display: Core" shows them at its bottom right.
- `kabe-gui` has an Editor for one wallpaper. Its picture is large, and a text line or a
  picture of it is dragged on it. A dock has the layers with their fields, the text of the
  shader with the line of an error, the values and the details. "Add layer" has a clock,
  the date, the playing track, its cover and its lyrics. The desktop follows each change,
  and Save writes the wallpaper. A wallpaper that came with kabe opens as a copy, and a
  new one starts from a template.
- A wallpaper can be one file, `NAME.kabe`: the Editor exports it and opens it, and
  `kabe-gui FILE.kabe` opens it too. It is a zip file with stored entries.
- A moved text line or picture needs no new shader: `kabe reload` changes only the layers
  then.
- The switch "Open .kabe files with kabe" in the Settings of `kabe-gui` makes a double
  click on a package open it.
- The two programs and the window of `kabe-gui` have the kabe icon: 壁 on a tile of dark
  glass. Its files are in `assets/icon`.
- A wallpaper with `audio = true` reacts to the sound the computer plays: `kabe.audio`
  and `kabe.audio_att` (bass, mid, treble, mean), and a 512x2 spectrum and waveform
  texture that GLSL reads as `iChannel0`. kabe listens only while such a wallpaper draws.
- `kabe.level` gives a shader the loudness of the left and of the right channel, as the
  needles of two VU meters. A still of a wallpaper with `audio = true` draws a test sound
  that kabe makes itself, so it shows what the wallpaper does with sound.
- The waveform that a shader reads starts where the sound rises through zero, so a drawn
  wave stands still, and it fills the range at any volume.
- Three wallpapers that draw the sound the computer plays, the series "Sound":
  `sound-skyline` and `sound-spindle` (the spectrum as bars) and `sound-scope` (the
  waveform as the trace of an oscilloscope).
- The programs for Windows carry the C runtime, so they start on a PC that has no Visual
  C++ runtime installed.

### Changed

- A monitor line of `kabe state` has one more part before the path of the wallpaper: the
  part of the monitor that no bar of the system covers, as `left,top,right,bottom` in
  pixels. The Editor places text in it, as the desktop does.


All notable changes to this project are documented in this file. The format is based
on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project uses
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).
