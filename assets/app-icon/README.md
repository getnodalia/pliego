# Pliego app icon

**Figure:** Benjamin Franklin (1706–1790), printer, publisher and author: a working printer who made pages for a living.

**Style:** the figure in flat colours, head and shoulders, with skin, hair and clothes each in
their own tones and the features in a layer of ink, full colour, over one big drawing of its trade: a folded sheet of set columns. Pure vector:
no raster, no gradients. Nodalia icon family: one historical figure per app, one treatment per suite.

**Tile:** 512 × 512 viewBox, rounded square `rx=112`, clipped; no border or roundel.

**Provenance:** the portrait is the 1785 oil portrait by Joseph-Siffred Duplessis, "Joseph Siffrein Duplessis - Benjamin Franklin - Google Art Project.jpg", from
[Wikimedia Commons](https://commons.wikimedia.org/wiki/File:Joseph_Siffrein_Duplessis_-_Benjamin_Franklin_-_Google_Art_Project.jpg) (public domain). It was redrawn in flat pieces.
Licence: see [LICENSE.txt](LICENSE.txt).

**Linux:** the hicolor icons (`hicolor/scalable` and every PNG size) put the tile on the Nodalix
app grid, like the Colloid icons around it: a 224 px tile inside a 256 px canvas (16 px margin),
a 51.5 px corner radius and a soft shadow. Every file is made by
`tools/app-icon` in [nodalia-design](https://github.com/getnodalia/nodalia-design). macOS icons use Apple's
own grid, with a transparent margin, and the Windows `.ico` and the 1024 px render keep the
full-bleed tile. The window and taskbar icon on Windows is the 256 px
hicolor PNG, so it has the Linux margin and shadow.

## Files

| File | Use |
|---|---|
| `pliego.svg` | master: the vector drawing on the full-bleed tile (canonical) |
| `pliego-small.svg` | lighter 512 px version; also the web favicon where there is one |
| `pliego-1024.png` | 1024 px render of the full tile |
| `pliego-macos-512.png` | Runtime Dock icon on macOS (embedded by `apps/pliego`) |
| `pliego.icns` | macOS bundle icon (`CFBundleIconFile`) |
| `pliego.ico` | Windows exe icon, 16–256 px (embedded by `apps/pliego/build.rs`) |
| `hicolor/<size>/apps/dev.danielmiguelt.Pliego.png` | Linux icon theme, 16–512 px; the 256 px one is also the runtime window icon on Windows and Linux |
| `hicolor/scalable/apps/dev.danielmiguelt.Pliego.svg` | Linux scalable icon |
| `LICENSE.txt` | MIT OR Apache-2.0 |

The app ID is `dev.danielmiguelt.Pliego`. It's used for the hicolor icon names, the Wayland app ID and
`packaging/linux/dev.danielmiguelt.Pliego.desktop`.

## Regenerate

From a checkout of [nodalia-design](https://github.com/getnodalia/nodalia-design):

```bash
python3 tools/app-icon/apply.py pliego PATH/TO/pliego --old PATH/TO/pliego/assets/app-icon/pliego-1024.png
```

It writes every file here again, each in its own format, size and grid.
