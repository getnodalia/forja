# Parity matrix: Forja against the tools it must replace

> **Version:** 2 · **Date:** 2026-12-11 · **Scope:** civil engineering, architecture and technical CAD

This is the versioned, area-by-area statement of where Forja stands. It is written from what the
repository contains and what was run, not from what is planned. Where a number comes from another
document it says so; where something was not measured it says that too.

## Maturity scale

| Level | Meaning |
|---|---|
| 0 | Absent: nothing a user could use |
| 1 | Demonstrator: exists, shallow, not enough for real work |
| 2 | Working: tested, usable for real tasks inside stated limits |
| 3 | Verified: also checked against an independent reference (analytic cases, published values, or another implementation run as a black box) |
| 4 | Industrial: verified, covers the reference tool's feature set for the area, and proven on a real-file corpus |

Nothing is at level 4. A level is capped by its weakest evidence: an area is "Verified" only for
the parts that were actually verified, and the *Gaps* column says which those are.

## Matrix

| Area | Reference tools | Level | Evidence | Gaps |
|---|---|:-:|---|---|
| 2D drafting, editing, snaps, selection | AutoCAD | 2 | ~470 engine commands, `cargo xtask ci`; overall readiness ≈ 38 % in [ROADMAP.md](../ROADMAP.md) (estimated, last re-audited 2026-10-24) | Ellipse and spline geometry is tessellated; see [gaps.md](gaps.md) |
| Parametric and dimensional constraints | AutoCAD, Revit | 2 | `GEOMCONSTRAINT`, `DIMCONSTRAINT`, `AUTOCONSTRAIN`, `PARAMETERS`, crate `forja-constraints` | Not re-audited in this cycle; no comparison against a reference solver |
| Layers, blocks, xrefs | AutoCAD | 2 | Block Editor, REFEDIT, XCLIP, dynamic blocks read and edited | No dynamic-block authoring; xrefs cannot be edited in place |
| Dimensioning and annotation | AutoCAD | 2 | Dimension styles and commands, tables, multileaders, annotative scaling | No DIMSTYLE dialog; see gaps F7–F12 |
| Layouts and plotting | AutoCAD | 2 | Plot dialog, plot styles, PDF/PNG/SVG, plotter devices | No system printers; binary `.ctb`/`.stb` not read |
| DXF exchange | AutoCAD | 3 | Round-trip bench `forja-cli roundtrip`; ezdxf (an external reader) audits the output; 815 CC0 DWG/DXF drawings round-trip with no entity lost (2026-12-03) | Never opened in AutoCAD itself (not available here); owner-supplied files still wanted |
| DWG exchange | AutoCAD | 2 | 15 BricsCAD-made sheets open clean; saves read back by an external reader | Saving still drops what the DWG library does not model (custom classes, some xdata); not checked in AutoCAD |
| Civil: surfaces, contours, volumes | Civil 3D | 3 | `forja-civil`: TIN with exact predicates; tests against closed-form planes (volume over a square plane = area × mean height) | No corridors, grading, parcels |
| Civil: alignments, profiles, sections | Civil 3D | 2 | Lines, arcs, clothoids, vertical curves; stationing | No superelevation, no design criteria checks |
| Survey and GIS data | Civil 3D | 2 | `PTSIN`/`PTSOUT` (PNEZD and other orders), LandXML in and out, GeoJSON and Shapefile in, HP-GL in, OBJ/STL | No coordinate-system transformations |
| Pipe networks, drainage | Civil 3D | 0 | none | Whole area |
| BIM: building elements | Revit, ArchiCAD | 2 | `forja-bim` and `WALL`, `SLAB`, `COLUMN`, `BEAM`, `OPENING` (see [bim.md](bim.md)): over 40 unit tests in the crate and 17 command tests, including hostile input, undo, MOVE, unit conversion and DXF-safe storage | Elements are vertical extrusions only: no stairs, roofs, curved or sloped elements, families, levels as objects |
| BIM: model-derived documentation | Revit | 0 | none | 3D views, sections, elevations and schedules from the model |
| IFC export | Revit, Tekla | 3 | IFC4 written for every element with quantities, materials, openings, doors and windows; opened by IfcOpenShell as a black box, with matching elements, storeys, materials, volumes (≤ 1e-9) and opening cuts | Doors and windows have no geometry of their own; not tested in a commercial viewer |
| IFC import | Revit, Tekla | 1 | Walls, slabs, columns and beams with upward-extruded bodies; hand-written foreign files; hostile and truncated input | No openings, doors or windows, no non-vertical extrusions, no curved profiles; not tried on real exported IFC files |
| Quantities and takeoff | CYPE, Revit | 2 | `QTO`: by kind, material, level; net of openings; CSV; analytic tests | Not checked against a reference takeoff; no assemblies or waste factors |
| Budgets and cost | CYPE (Arquimedes), Presto | 1 | `BUDGET`: rule-based pricing, overhead, profit and tax, unpriced list, CSV | No price database and no BC3 (FIEBDC) file support, no chapters or breakdown into labour, materials and machinery |
| Structural design: steel and concrete | CYPE, Tekla | 0 | Columns and beams exist as volumes only | No analysis, reinforcement, connections, code checks or shop drawings |
| Building services (MEP) | Revit MEP, CYPE MEP | 0 | none | Whole area |
| 3D solids, Booleans, STEP | Revit, Tekla | 0 | none in Forja; Torno owns the B-rep kernel (`nodalia-brep`) | A STEP exchange crate on that kernel is the planned route |
| Interface coherence | n/a | 2 | NDL panels and menus, light and dark screenshots with each change | BIM tools have no properties panel of their own yet: they are driven by prompts and parameters |

## What a "Verified" row means here

- **DXF exchange** and **DWG exchange** were checked by reading Forja's output with ezdxf, whose
  audit finds structural errors, over real drawings published under CC0.
- **IFC export** was checked by opening the files with IfcOpenShell and comparing what it computes
  with what Forja computed, element by element.
- **Surfaces and volumes** are compared with closed-form results for planes and with the known
  total of simple solids.

None of these is the commercial tool the area is measured against. They show internal and
cross-implementation consistency, not that Revit or AutoCAD accepts the file.

## Next cycles, in order of what unlocks most

1. IFC import of openings, doors and windows, and trying it on real exported IFC files.
2. A properties panel for elements (edit thickness, height, material, level in place).
3. Levels as objects, with sections and elevations generated from the model.
4. BC3 (FIEBDC) price-database import and chapter structure for budgets.
5. Civil: corridors and pipe networks.
6. Steel and concrete design checks (a separate engine, with its own verification against hand calculations and published examples).

## Revision history

| Version | Date | Change |
|---|---|---|
| 7 | 2026-12-19 | `SPELL` (this PR). Area *Dimensioning and annotation*: level stays 2. Before: no proofing at all; typos in a drawing's notes could only be found by eye. Now: `spell` checks every TEXT and MTEXT (or the selection, or the given handles) word by word, ignoring MTEXT formatting codes and `%%` codes, reports each misspelled word with its count, the texts that hold it and up to five suggestions, and fixes by whole-word, case-insensitive replacement that keeps a capital first letter or an all-capitals word and never touches formatting codes; typed `SPELL` asks word by word (Change to the first suggestion, Ignore, Add to the dictionary, or type the correction, which is applied everywhere). The checking is `nodalia-proof` (the Nodalia library Letra uses; builds for wasm32). Matrix A (coverage): 1 more of the 382 listed commands, 300 present by name. B (real work): not evaluated on real drawings. C (evidence): 11 engine tests (misspellings and suggestions, MTEXT codes, whole-word fixes with capitals, undo in one step, ignore and add words, a language with no dictionary, hostile parameters, typed Change/Ignore and typed correction); a mutation that stopped skipping MTEXT codes made the fix test fail. Limits: English is checked against the SCOWL dictionary only when `NODALIA_I18N_DIR` (a nodalia-i18n checkout) is set at build time, otherwise against the installed Hunspell English or the built-in Moby word list, which flags valid modern or technical words more often; other languages need an installed Hunspell dictionary and report nothing without one; the language is a parameter (default English), not read from the drawing; added words live in the running session, not on disk; no dialog, no checking of attribute texts, table cells, dimension texts or text inside blocks; no grammar |
| 6 | 2026-12-19 | Layer tools and fields (this PR). Areas *Dimensioning and annotation* and *2D drafting and editing*: levels stay 2. Before: foreign drawings could be cleaned with LAYMRG and LAYDEL only, and text could not show a computed value. Now: `LAYTRANS` moves the objects of each old layer to a standard layer that takes the standard's properties (layers mapped to one name merge, mapping a layer to itself restyles it); `LAYWALK` shows only the layers matching names or wildcards and restores the earlier on/off state; `LAYVPI` freezes every other layer in the active layout viewport; `FIELD` makes a TEXT or MTEXT that shows the date, the drawing file name, the layout, a system variable or a property of another object, and `UPDATEFIELD` recomputes them (an object that is gone shows `####`). Matrix A (coverage): 5 more of the 382 listed commands, 299 present by name. B (real work): not evaluated on real drawings. C (evidence): 9 engine tests for the layer tools (translation, restyle, merge, rename undone in one step, 11 refused maps that change nothing, walk and restore, frozen layers, typed walk, viewport isolation) and 8 for fields (date picture letters and offsets, measurements of a line, circle and polyline, update after changes and after erasing, existing text turned into a field, MTEXT escaping, hostile parameters, typed FIELD) plus a DXF round trip that keeps both fields and their values. Limits: LAYTRANS takes the translation as data (no DWS or DWT reader, no dialog); LAYWALK has no dialog and keeps one saved state; fields cover a whole TEXT or MTEXT, not part of a longer text, table cells or attribute texts; dates are UTC unless `utcOffset` is given (no local time zone source); no sheet-set or formula fields; no proofing yet (SPELL still missing, it needs a dictionary) |
| 5 | 2026-12-18 | `PLAN` and `UCSICON` (this PR). Area *2D drafting and editing*: level stays 2. Before: no way to return the view to a UCS plan, and the UCS icon could only be switched on or off from its menu, always in the corner. Now: `PLAN` (options Current UCS, Ucs by saved name, World; menu View > Plan View, JSON and command line) turns the view so the chosen UCS axes are level, keeping the centre and the height and leaving the UCS unchanged; `UCSICON` (JSON options on, off, origin, noorigin and size 5 to 95) shows the icon at the UCS origin when the whole icon fits and in the corner otherwise, and the icon menu has Show at Origin. Matrix A (coverage): 2 more of the 382 listed commands, 294 present by name; the `UCS` row is complete for 2D. B (real work): not evaluated on real drawings. C (evidence): 5 engine integration tests for PLAN (current UCS level, world, saved UCS by name without making it current, errors, command line, layout without an active viewport), 2 UI tests for UCSICON options and refusals, 2 unit tests for the icon placement, and light and dark screenshots of the icon at the origin and after PLAN. Limits: typing `ucsicon` at the command line reports the state instead of prompting (use JSON or the icon menu); the default stays the corner, not AutoCAD's origin-on; no per-viewport All option, no icon colour or line width; PLAN keeps the view centre and height (no zoom to extents); no 3D UCS |
| 4 | 2026-12-17 | Drafting aids in the UCS (forja#107). Area *2D drafting and editing*: level stays 2. Before: with a rotated UCS the grid, ortho and polar tracking still ran along the world axes, and SNAPBASE/SNAPANG ignored it. Now: grid snap and the drawn grid, the isometric lattice, ortho (cursor, direct distance, TK, stretch of a line end) and polar/orthogonal tracking paths are measured along the UCS X axis, with SNAPBASE, SNAPANG and ANGBASE read in the UCS; the World UCS behaves as before. Matrix A (coverage): `UCS` row complete for 2D except UCSICON and PLAN. B (real work): not evaluated on real drawings. C (evidence): 6 engine integration tests driven through `snap_cursor` as the canvas does (grid point, SNAPBASE/SNAPANG, ortho along both UCS axes, polar 90° from a 45° UCS, isometric lattice, world unchanged) and a unit test of the grid's frame box; the drawn grid itself is checked on screenshots only. Limits: no 3D UCS; object-snap tracking paths between acquired points are unchanged |
| 3 | 2026-12-17 | `SCALETEXT`, `JUSTIFYTEXT` and `TXTEXP` (forja#107). Area *Dimensioning and annotation*: level stays 2. Before: no way to change many texts' height or justification at once. Now: SCALETEXT and TXTEXP on TEXT and MTEXT, JUSTIFYTEXT on TEXT, JSON and command line. Matrix A (coverage): 3 more of the 382 listed commands. B (real work): not evaluated on real drawings. C (evidence): 14 engine tests (TXTEXP: every point of the new geometry is on the drawn text, colour runs and layers kept; the text does not move for any of the 225 justification changes, bounds and baseline start compared to 1e-6; base points; locked layers; hostile parameters; undo as one step; the command-line prompts). Limits: widths come from the text style's font as the renderer measures them, not compared with AutoCAD; no annotative paper height; attribute texts untouched; aligned and fit text always scale about their own points; TXTEXP makes outlines, not filled regions, for outline-font text |
| 2 | 2026-12-11 | Adds [command-inventory.md](command-inventory.md): 288 of 382 listed AutoCAD 2D commands present by name, with the missing ones ranked by impact. No level changed |
| 1 | 2026-12-09 | First matrix. Adds BIM elements, quantities, budgets and IFC (Forja 0.9.0) |
