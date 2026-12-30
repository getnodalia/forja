# Command inventory: AutoCAD 2D commands against Forja

> **Version:** 15 · **Date:** 2026-12-30 · **Scope:** 2D drafting commands (no 3D modelling, rendering or cloud features)

An honest, command-level comparison. It complements the menu-breadth list in
[parity-checklist.md](parity-checklist.md) (generated, 310 of 491 menu items, most of the rest are
3D and window furniture) and the area levels in [parity-matrix.md](parity-matrix.md).

## Method and limits

- The AutoCAD side is a list of 375 command names from Autodesk's public command reference,
  grouped by the ribbon areas below (382 until version 8, which removed two names counted twice and
  two that are not documented commands; versions 10, 12 and 14 each removed one more). It is not exhaustive: it leaves out 3D, rendering, cloud,
  most Express Tools and rarely used legacy commands.
- A command counts as present when Forja has a registered command with that id or alias (`forja-cli
  commands`, 502 commands and 709 names on 2026-12-11, two more since), or an equivalent under another id (for
  example `LAYERSTATE` is `layerstate.*`, `TEXTFRONT` is `texttofront`).
- **Presence is not depth.** A present command can still do less than AutoCAD's: gaps.md lists the
  depth shortfalls (tessellated ellipses and splines, dynamic-block authoring without parameter sets, a DIMSTYLE
  manager without every AutoCAD setting). Nothing here claims behavioural parity, and nothing was compared against AutoCAD itself.

## By area

| Area | Present | Listed | Missing |
|---|:-:|:-:|---|
| Draw | 30 | 34 | `SKETCH`, `TRACE`, `-BOUNDARY`, `-MTEXT` |
| Modify | 67 | 67 | None by name (depth gaps in item 8 below) |
| Annotation | 43 | 52 | `QLEADER`, `DIMREGEN`, `MARKUP`, `ANNOMONITOR` (`ANNOSCALE`, `SCALELIST`, `CANNOSCALE` live in the status bar and `SCALELISTEDIT`, not as commands) |
| Layers | 22 | 22 | None by name (depth gaps in item 4 below) |
| Blocks | 38 | 39 | `BLOCKICON` (depth gaps in item 7 below) |
| Properties and inquiry | 30 | 31 | `CELTSCALE` as a command (it is a setting here) |
| Utilities and settings | 36 | 42 | `RECOVERALL`, `BASEPOINT`, `VLISP`, `CLEANSCREENON/OFF`, `TOOLTIPS` |
| Views and layouts | 30 | 32 | `VIEWRES`, `PLOTTER` |
| Parametric | 25 | 27 | `DCCONVERT`, `DCFORM` |
| Insert and references | 15 | 29 | `PDFATTACH`, `PDFCLIP`, `PDFIMPORT`, `UNDERLAYLAYERS`, `DGNATTACH`, `DGNIMPORT`, `DWFATTACH`, `DWFCLIP`, `HYPERLINK`, `TABLELINK`, `INSERTOBJ`, `OLELINKS` |
| **Total** | **336** | **375** | 39 missing (90 % present by name) |

## What matters for real 2D work, in order

Ranked by how often a drafter hits the gap, not by how hard it is. Each item is built as a Forja
engine command with its own tests and a place in the NDL ribbon.

| # | Gap | Why it ranks here |
|---|---|---|
| 1 | **User coordinate systems**: `UCS` is in (2D: origin, 3 point, object, Z rotation, previous, save, restore, delete, world; typed points, polar angles, readout and icon follow it; saved in UCSORG/UCSXDIR/UCSYDIR/UCSNAME). The snap grid, its drawn grid, isometric lattice, ortho and polar tracking follow the UCS axes (SNAPBASE and SNAPANG are read in it). `PLAN` (current UCS, saved UCS, world) turns the view so the UCS axes are level, and `UCSICON` switches the icon on and off, places it at the UCS origin and sizes it. Still missing: view and face UCS options, icon colour and line width, and any UCS that tilts out of the XY plane | Work on a rotated plan axis (site plans, building drawings) snaps, orthos and tracks along that axis and the view can be turned to it; the remaining gap is the tilted 3D UCS |
| 2 | **Text tools**: `SCALETEXT`, `JUSTIFYTEXT` and `TXTEXP` are in (TEXT and MTEXT; base point options, new height, match object or scale factor; re-justification that keeps the text where it is drawn; text exploded into lines and polylines, MTEXT colour runs kept). `SPELL` and `QTEXT` are in too (see the revision history). Still missing: annotative paper height and attribute texts in SCALETEXT | Daily annotation clean-up on imported drawings; small and well bounded |
| 3 | **Fields**: `FIELD` and `UPDATEFIELD` are in (date, drawing file name, layout, system variable, object property; one field fills a TEXT or MTEXT, with a prefix and suffix; the definition travels in extended data and the text holds the shown value). Still missing: fields inside a longer text or a table cell, attribute texts, sheet-set and formula fields, and the field dialog | Title blocks and schedules rely on them; tables still hold values only |
| 4 | **Layer tools**: `LAYTRANS` (translation given as data, standard layers as JSON; no DWS/DWT reader and no dialog), `LAYWALK`, `LAYVPI`, `LAYERPMODE`, `LAYERCLOSE` and reconciling new layers (`-LAYER` rEconcile) are in; new layers carry a mark in the Layers palette, the current-layer list and the layer manager, which has a filter for them. Still missing: the notice AutoCAD shows when new layers appear (LAYEREVAL, LAYERNOTIFY) and the `-LAYER` options stAte and MATerial | CAD-standard clean-up of foreign drawings |
| 5 | **Underlays**: images are in (`IMAGECLIP` with rectangles, polygons, polylines and inverted boundaries, `IMAGEADJUST`, `IMAGEFRAME`, `IMAGEQUALITY`, `TRANSPARENCY`, and `CLIP` for images, references and viewports; the pixels are plotted to PDF and SVG). Still missing: PDF, DGN and DWF underlays, the `-IMAGE` options (detach, reload, unload, path) and the attach dialog | Survey and architect backgrounds; PDF needs a rasteriser |
| 6 | **Layout tools**: `VPMAX` and `VPMIN` are in (typed, JSON, a status bar button and the viewport's right-click menu), `PUBLISH` plots several sheets at once, and `PLOTSTAMP` writes a line of text in a corner of each sheet (no log file, `.pss` files or pixel units). `-VIEW`, `-LAYOUT` (with layouts brought from another drawing or template), `-PAGESETUP`, `-PLOT`, `QVLAYOUT` and `QVLAYOUTCLOSE` are in too, and `MVSETUP` (viewport arrays, scales, aligning and turning views, title blocks of our own, the Model tab outline). Still missing: MVSETUP's Std. Engineering layout (it needs front and side views of a 3D model) and its options for layer, limits, units and xref; `-PAGESETUP` and `-PLOT` do not ask for paper units, upside-down plotting or shaded plot; the `QVLAYOUT` strip has no plot or publish buttons; double-clicking a viewport's edge does not maximize it | Sheet production |
| 7 | **Block attribute tools**: `ATTREDEF`, `ATTIPEDIT` and `BATTORDER` are in (`ATTIPEDIT` asks for the text at the command line, not in the drawing; `BATTORDER` has no dialog of its own, the Block Attribute Manager moves attributes up and down). Dynamic-block authoring is in: `BPARAMETER` (point, linear, polar, XY, rotation, flip, visibility, lookup), `BACTION` (move, stretch, scale, rotate, flip, array, lookup), `BGRIPSET`, `BCYCLEORDER`, `BVSTATE`, `BVHIDE`, `BVSHOW`, `BLOOKUPTABLE` and `BAUTHORPALETTE`. Still missing: alignment and base point parameters, parameter sets and the polar stretch action can't be made, nor block properties tables and constraints; `BLOCKICON` | Title blocks and schedules made of attributed blocks |
| 8 | **Selection filters and clipboard**: `FILTER` is in (a list of property conditions grouped with AND, OR, XOR and NOT, named filters, the conditions of a picked object, applied to the objects picked or to the whole drawing), and so are `PASTESPEC` (drawing objects, block, table, multiline text) and `COPYLINK`. Still missing: named filters are kept per user by Forja and AutoCAD's `filter.nfl` is not read or written; `PASTESPEC` has no picture, OLE object or linked formats; `COPYLINK` copies a picture of the view with no live link, because Forja has no OLE server | Selecting by several properties at once and bringing in tables and text from a spreadsheet or a report |
| 9 | **Draw leftovers**: `SKETCH`, `TRACE`, `-BOUNDARY`, `-MTEXT`; Parametric: `DCCONVERT`, `DCFORM` | Rare |

## Revision history

| Version | Date | Change |
|---|---|---|
| 1 | 2026-12-11 | First inventory: 288 of 382 listed 2D commands present by name |
| 2 | 2026-12-11 | `UCS` (2D) added: 289 of 382 |
| 3 | 2026-12-17 | `SCALETEXT`, `JUSTIFYTEXT` and `TXTEXP` added: 292 of 382 |
| 4 | 2026-12-17 | Drafting aids follow the UCS (no new command): still 292 of 382; ranked item 1 narrowed |
| 5 | 2026-12-18 | `PLAN` and `UCSICON` added: 294 of 382 |
| 6 | 2026-12-19 | `LAYTRANS`, `LAYWALK`, `LAYVPI`, `FIELD` and `UPDATEFIELD` added: 299 of 382 |
| 7 | 2026-12-19 | `SPELL` added (nodalia-proof): 300 of 382 |
| 8 | 2026-12-21 | `LAYERPMODE`, `LAYERCLOSE`, `QTEXT`, `COPYTOLAYER`, `XPLODE`, `BCOUNT` and `DBLIST` added. The list itself is corrected: `XPLODE` and `RECOVERALL` were counted in two areas, and `LAYERRECONCILE` and `HATCHTOFRONT` are removed because no Autodesk documentation for them was found (reconciling is an option of `-LAYER`, now implemented). 307 of 378; with the old list it would read 308 of 382 |
| 9 | 2026-12-21 | `IMAGECLIP`, `IMAGEADJUST`, `IMAGEFRAME`, `IMAGEQUALITY` and `TRANSPARENCY` added (`CLIP` too, which the list does not count): 312 of 378 |
| 10 | 2026-12-22 | `VPMAX`, `VPMIN`, `ATTREDEF`, `ATTIPEDIT` and `BATTORDER` added, and `DDATTE` as another name of `ATTEDIT`. `BATCHPLOT` leaves the list: no Autodesk documentation for a command of that name was found; the documented one is `PUBLISH`, which Forja has. 318 of 377; with the old list it would read 318 of 378 |
| 11 | 2026-12-22 | `PLOTSTAMP` and `-PLOTSTAMP` added: 319 of 377 (the list counts one name) |
| 12 | 2026-12-22 | `-VIEW`, `-LAYOUT`, `-PAGESETUP`, `-PLOT`, `QVLAYOUT` and `QVLAYOUTCLOSE` added. `LAYOUTTEMPLATE` leaves the list: no Autodesk documentation for a command of that name was found; the documented form is the Template option of `LAYOUT`, which is in. 325 of 376; with the old list it would read 325 of 377 |
| 13 | 2026-12-22 | `FILTER`, `PASTESPEC` and `COPYLINK` added: 328 of 376. `COPYLINK` counts by name only: the copy is a picture, not a link that updates |
| 14 | 2026-12-23 | `BPARAMETER`, `BACTION`, `BGRIPSET`, `BCYCLEORDER`, `BVSTATE`, `BAUTHORPALETTE` and `MVSETUP` added (`BVHIDE`, `BVSHOW`, `BLOOKUPTABLE` and `BAUTHORPALETTECLOSE` too, which the list does not count). `BGRIP` leaves the list: no Autodesk documentation for a command of that name was found; the documented one is `BGRIPSET`, which is in. 335 of 375; with the old list it would read 335 of 376 |
| 15 | 2026-12-30 | `-DIMSTYLE` added: 336 of 375. `DIMSTYLE` now opens a Dimension Style Manager (see gaps F7) |
