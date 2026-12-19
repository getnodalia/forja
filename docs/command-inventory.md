# Command inventory: AutoCAD 2D commands against Forja

> **Version:** 7 · **Date:** 2026-12-19 · **Scope:** 2D drafting commands (no 3D modelling, rendering or cloud features)

An honest, command-level comparison. It complements the menu-breadth list in
[parity-checklist.md](parity-checklist.md) (generated, 299 of 491 menu items, most of the rest are
3D and window furniture) and the area levels in [parity-matrix.md](parity-matrix.md).

## Method and limits

- The AutoCAD side is a list of 382 command names from Autodesk's public command reference,
  grouped by the ribbon areas below. It is not exhaustive: it leaves out 3D, rendering, cloud,
  Express Tools and rarely used legacy commands.
- A command counts as present when Forja has a registered command with that id or alias (`forja-cli
  commands`, 502 commands and 709 names on 2026-12-11, two more since), or an equivalent under another id (for
  example `LAYERSTATE` is `layerstate.*`, `TEXTFRONT` is `texttofront`).
- **Presence is not depth.** A present command can still do less than AutoCAD's: gaps.md lists the
  depth shortfalls (tessellated ellipses and splines, no dynamic-block authoring, no DIMSTYLE
  manager). Nothing here claims behavioural parity, and nothing was compared against AutoCAD itself.

## By area

| Area | Present | Listed | Missing |
|---|:-:|:-:|---|
| Draw | 30 | 34 | `SKETCH`, `TRACE`, `-BOUNDARY`, `-MTEXT` |
| Modify | 62 | 69 | `HATCHTOFRONT`, `FILTER`, `PASTESPEC`, `COPYLINK`, `COPYTOLAYER`, `XPLODE`, `RECOVERALL` |
| Annotation | 42 | 52 | `QLEADER`, `DIMREGEN`, `-DIMSTYLE`, `MARKUP`, `ANNOMONITOR` (`ANNOSCALE`, `SCALELIST`, `CANNOSCALE` live in the status bar and `SCALELISTEDIT`, not as commands) |
| Layers | 20 | 23 | `LAYERRECONCILE`, `LAYERPMODE`, `LAYERCLOSE` |
| Blocks | 27 | 41 | Dynamic-block authoring (`BPARAMETER`, `BACTION`, `BGRIP`, `BVSTATE`, `BGRIPSET`, `BAUTHORPALETTE`, `BCYCLEORDER`), `ATTREDEF`, `ATTIPEDIT`, `BCOUNT`, `BATTORDER`, `BLOCKICON`, `DDATTE`, `XPLODE` |
| Properties and inquiry | 28 | 31 | `TRANSPARENCY` and `CELTSCALE` as commands (they are settings here), `DBLIST` |
| Utilities and settings | 35 | 42 | `RECOVERALL`, `QTEXT`, `BASEPOINT`, `VLISP`, `CLEANSCREENON/OFF`, `TOOLTIPS` |
| Views and layouts | 20 | 34 | `VPMAX`, `VPMIN`, `VIEWRES`, `MVSETUP`, `LAYOUTTEMPLATE`, `-LAYOUT`, `QVLAYOUT`, `QVLAYOUTCLOSE`, `BATCHPLOT`, `PLOTSTAMP`, `PLOTTER`, `-PLOT`, `-PAGESETUP`, `-VIEW` |
| Parametric | 25 | 27 | `DCCONVERT`, `DCFORM` |
| Insert and references | 11 | 29 | `IMAGECLIP`, `IMAGEADJUST`, `IMAGEFRAME`, `IMAGEQUALITY`, `PDFATTACH`, `PDFCLIP`, `PDFIMPORT`, `UNDERLAYLAYERS`, `DGNATTACH`, `DGNIMPORT`, `DWFATTACH`, `DWFCLIP`, `HYPERLINK`, `TABLELINK`, `INSERTOBJ`, `OLELINKS` |
| **Total** | **300** | **382** | 82 missing (79 % present by name) |

## What matters for real 2D work, in order

Ranked by how often a drafter hits the gap, not by how hard it is. Each item is built as a Forja
engine command with its own tests and a place in the NDL ribbon.

| # | Gap | Why it ranks here |
|---|---|---|
| 1 | **User coordinate systems**: `UCS` is in (2D: origin, 3 point, object, Z rotation, previous, save, restore, delete, world; typed points, polar angles, readout and icon follow it; saved in UCSORG/UCSXDIR/UCSYDIR/UCSNAME). The snap grid, its drawn grid, isometric lattice, ortho and polar tracking follow the UCS axes (SNAPBASE and SNAPANG are read in it). `PLAN` (current UCS, saved UCS, world) turns the view so the UCS axes are level, and `UCSICON` switches the icon on and off, places it at the UCS origin and sizes it. Still missing: view and face UCS options, icon colour and line width, and any UCS that tilts out of the XY plane | Work on a rotated plan axis (site plans, building drawings) snaps, orthos and tracks along that axis and the view can be turned to it; the remaining gap is the tilted 3D UCS |
| 2 | **Text tools**: `SCALETEXT`, `JUSTIFYTEXT` and `TXTEXP` are in (TEXT and MTEXT; base point options, new height, match object or scale factor; re-justification that keeps the text where it is drawn; text exploded into lines and polylines, MTEXT colour runs kept). `SPELL` is in too (see the revision history). Still missing: `QTEXT`, and annotative paper height and attribute texts in SCALETEXT | Daily annotation clean-up on imported drawings; small and well bounded |
| 3 | **Fields**: `FIELD` and `UPDATEFIELD` are in (date, drawing file name, layout, system variable, object property; one field fills a TEXT or MTEXT, with a prefix and suffix; the definition travels in extended data and the text holds the shown value). Still missing: fields inside a longer text or a table cell, attribute texts, sheet-set and formula fields, and the field dialog | Title blocks and schedules rely on them; tables still hold values only |
| 4 | **Layer tools**: `LAYTRANS` (translation given as data, standard layers as JSON; no DWS/DWT reader and no dialog), `LAYWALK` and `LAYVPI` are in. Still missing: `LAYERRECONCILE`, `LAYERPMODE`, `LAYERCLOSE` | CAD-standard clean-up of foreign drawings |
| 5 | **Underlays and image editing**: `IMAGECLIP`, `IMAGEADJUST`, `IMAGEFRAME`, `IMAGEQUALITY`, then PDF, DGN and DWF underlays | Survey and architect backgrounds; PDF needs a rasteriser, so images come first |
| 6 | **Layout tools**: `VPMAX`, `VPMIN`, `QVLAYOUT`, `LAYOUTTEMPLATE`, `BATCHPLOT`, `PLOTSTAMP`, `MVSETUP` | Sheet production |
| 7 | **Block attribute tools**: `ATTREDEF`, `ATTIPEDIT`, `BCOUNT`, `BATTORDER`, `BLOCKICON`; then dynamic-block authoring (large; its own cycle) | |
| 8 | **Modify leftovers**: `HATCHTOFRONT`, `FILTER`, `COPYTOLAYER`, `XPLODE`, `PASTESPEC` | |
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
