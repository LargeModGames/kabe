# The kabe icon

壁 (kabe, "wall") on a tile of dark glass.

| File | What it is |
| --- | --- |
| `kabe.svg` | The master drawing, for 64 px and larger. |
| `kabe-48.svg`, `kabe-40.svg` | The same drawing with a lighter outline of the character, so that its small openings stay open. |
| `kabe-32.svg`, `kabe-24.svg`, `kabe-20.svg`, `kabe-16.svg` | Cuts drawn on whole pixels. Use each at its own size only. |
| `kabe-lockup.svg`, `kabe-lockup-light.svg` | The tile with the name beside it, for a dark page and for a light page. |
| `kabe-<size>.png` | Each size as a picture, from 16 to 512 px. |
| `kabe.ico` | The Windows icon: 16, 20, 24, 32, 40, 48, 64 and 256 px. |
| `kabe.rc`, `kabe.res` | The icon as a Windows resource. The build scripts of the two programs give `kabe.res` to the linker. |

## After a change of the icon

Write `kabe.ico` again from the pictures of its sizes. Then compile the resource in this folder
with the resource compiler of the Windows SDK:

```
rc /fo kabe.res kabe.rc
```

## Sources

- The character is the outline of U+58C1 in Noto Sans JP: Black in the master, Bold at 48 and
  40 px. Noto Sans JP is copyright 2014, 2015 Adobe Systems Incorporated and is under the SIL
  Open Font License 1.1.
- The letters of the lockup are outlines of Syncopate Bold by Astigmatic, under the Apache
  License 2.0. The font is in `crates/kabe-gui/fonts`.
- The cuts of 32 px and below are drawn for kabe.

The icon is under the licence of kabe (see `LICENSE` in the root of the repository).
