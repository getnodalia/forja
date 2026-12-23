<div align="center">
  <a href="https://getnodalia.com">
    <img src="https://raw.githubusercontent.com/danielmigueltejedor/nodalia-web/main/assets/brand/nodalia-wordmark-badge.svg" width="150" alt="Nodalia">
  </a>
  <br><br>
  <img src="assets/app-icon/hicolor/512x512/apps/dev.danielmiguelt.Forja.png" width="192" alt="Forja">
  <h1>Forja</h1>
  <p><strong>A native CAD application for 2D drafting and DWG/DXF drawings, part of the Nodalia suite.</strong></p>

  <p>
    <img src="https://img.shields.io/badge/version-0.7.1-96501F" alt="Version 0.7.1">
    <img src="https://img.shields.io/badge/status-early%20stage-orange" alt="Early stage">
    <img src="https://img.shields.io/badge/Rust-native-dea584?logo=rust&logoColor=black" alt="Native Rust">
    <img src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-2ea44f" alt="MIT OR Apache-2.0">
  </p>

  <p>
    <a href="#screenshots">Screenshots</a> ·
    <a href="#what-it-does">What it does</a> ·
    <a href="#build-and-run">Build</a> ·
    <a href="#agents-and-the-command-line">Agents</a> ·
    <a href="#project-status">Status</a> ·
    <a href="#the-nodalia-suite">Suite</a> ·
    <a href="#license">License</a>
  </p>
</div>

<p align="center">
  <img src="https://raw.githubusercontent.com/getnodalia/nodalia-web/main/assets/screens/forja/forja-dark.jpg" width="100%" alt="Forja in the dark theme with a part drawing open: tool sets on the left, layers and properties on the right, the command line at the bottom">
  <br><sub><b>Dark theme</b>, with the shared engineering title bar. Everything is drawn with Forja's own commands.</sub>
</p>

---

## Overview

**Forja** is the CAD application of [Nodalia](https://getnodalia.com). You draft the way decades of
habit expect: type `L`, click two points, type `@5<45`, press Enter. It opens and saves DXF and DWG,
lays drawings out on paper, and plots them to PDF. It is written in Rust, with no Electron and no web
view, and it wears Nodalia Design: rounded islands, bold icons and the suite's own window controls on
Linux.

> [!IMPORTANT]
> **Forja is at an early stage.** The first release, 0.1.0, targets Linux. Expect rough edges, and
> keep a copy of drawings that matter.

## Screenshots

<table>
  <tr>
    <td width="50%"><img src="docs/images/ui-layout.png" alt="A paper-space layout in Forja: a white sheet with a viewport showing the apartment plan at scale, the status bar showing the Layout1 tab and the PAPER toggle"></td>
    <td width="50%"><img src="https://raw.githubusercontent.com/getnodalia/nodalia-web/main/assets/screens/forja/forja-light.jpg" alt="Forja in its light theme with the same drawing open"></td>
  </tr>
  <tr>
    <td><sub><b>Layouts</b>: paper space with viewports, page setups and plotting to PDF.</sub></td>
    <td><sub><b>Light theme</b>: the same drawing in the light palette, chosen in Preferences.</sub></td>
  </tr>
</table>

## What it does

- **The command line you know.** Prompts with clickable keywords, AutoComplete, aliases, relative
  and polar input (`@dx,dy`, `@d<a`), direct distance entry, object snaps, polar tracking, ortho,
  window and crossing selection, grips, and Enter or right-click to repeat.
- **Drafting and editing.** Lines, polylines, circles, arcs, rectangles, polygons, ellipses,
  splines, text and multiline text; move, copy, rotate, scale, mirror, stretch, offset, trim,
  extend, fillet, chamfer, arrays and more.
- **Annotation.** Dimensions with full dimension styles that follow the geometry, multileaders,
  tables, hatches and gradients, blocks with attributes, TrueType fonts and a single-stroke
  drafting font of its own.
  Fields that show the date, the file name or a property of another object, and a spelling
  check for text and multiline text.
- **Layers and properties.** A layers palette and manager, layer tools (translate, walk, isolate in
  a viewport, merge, state), and a properties palette that edits any selection.
- **Open files.** DXF read and write, DWG open and save, PDF plotting, SVG and PNG export.
- **Layouts and plotting.** Paper-space layouts, scaled and locked viewports, page setups.
- **Parametric drawing.** Geometric and dimensional constraints that re-solve after every edit.
- **Many languages.** Twenty-nine interface languages (and Greek, and English), switched live: no
  word of the interface needs to be English ([details](docs/localization.md)).

The full, honest list of what works and what does not yet is in [ROADMAP.md](ROADMAP.md) and
[docs/gaps.md](docs/gaps.md).

## Build and run

You need Rust 1.95 or later.

```bash
git clone https://github.com/danielmigueltejedor/forja.git
cd forja
cargo run --release -p forja -- --sample      # opens the sample drawing
```

Then type at the command line:

```text
line 0,0 @10,0 @0,5 c          a closed triangle
circle 5,2 1                    a circle
zoom e                          zoom to the drawing
```

Forja keeps its settings and its log in `~/.config/forja/` on Linux.

## Agents and the command line

Every menu item, tool and prompt is a command, so scripts and agents can do anything a person can:

```bash
forja-cli mcp                                    # MCP server on stdio
forja-cli info drawing.dxf                       # what is in a drawing
forja-cli convert drawing.dwg drawing.svg        # convert or export
forja-cli run --sample --script 'CIRCLE 22,3 1\n' --save out.dxf --export out.png
```

The desktop app has an assistant too, the button in the title bar: with your own AI provider and key
it draws, dimensions, lays out and checks a drawing in front of you, and each step can be undone. Your
own agents can work in the same window through `forja --mcp`, once you allow it in Preferences ▸
Assistant.

The desktop app also takes a JSON control channel (`--control PORT`). See [docs/cli.md](docs/cli.md),
[docs/mcp.md](docs/mcp.md) and [docs/control-protocol.md](docs/control-protocol.md).

## Project status

| Area | State |
|---|---|
| Drafting, editing, annotation | Working; see [ROADMAP.md](ROADMAP.md) |
| DXF and DWG | Open and save; some entities are not kept yet ([file-format-parity.md](docs/file-format-parity.md)) |
| Civil design, corridors, pipe networks, LandXML, survey points, OBJ and STL meshes | Working on Forja's own engines ([docs/civil.md](docs/civil.md)) |
| Building elements, quantity takeoff, budgets, IFC4 (openings, meshes), BC3 price banks | Working on Forja's own engine, with stated limits ([docs/bim.md](docs/bim.md), [parity matrix](docs/parity-matrix.md)) |
| Nodalia Design interface | Done: islands, NDL icons and dialogs, Linux window controls |
| Native window controls | macOS and Windows keep the system's own |
| Installable packages | 0.1.0 for Linux, about to be published |

## App icon

Nodalia app icons are black-and-white portraits of historical figures over the app colour.
Forja's is Gustave Eiffel, the engineer who built in iron. Provenance and licence are
in [`assets/app-icon/`](assets/app-icon/).

## The Nodalia suite

Forja is one of the applications of [Nodalia](https://getnodalia.com), an independent software
project developed in public by [Daniel Miguel Tejedor](https://danielmigueltejedor.com).

## License

`MIT OR Apache-2.0`. See [`LICENSE-MIT`](LICENSE-MIT), [`LICENSE-APACHE`](LICENSE-APACHE) and
[`NOTICE`](NOTICE). Every asset and its source is listed in [`ATTRIBUTION.md`](ATTRIBUTION.md).
