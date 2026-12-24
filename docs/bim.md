# Building elements, quantities and IFC

> **Last reviewed:** 2026-12-09 · **Status:** working, with the limits listed below · **Target:** the building-modelling, takeoff and IFC-exchange part of Revit, CYPE and Tekla

Forja's building tools run on its own engine, `forja-bim` (pure Rust, builds for the web, no other
program is called, and no code or data is copied from another BIM product). Like the Civil tools,
they are ordinary commands: the BIM menu, the command line, scripts, the CLI, the control channel
and MCP all do the same thing.

What is drawn is plain geometry, so it survives DXF and DWG: a wall, slab or beam is a closed
polyline at its base elevation, a round column is a circle, and the definition (path, thickness,
height, material, level, openings) is stored as extended data under the application name
`FORJA_BIM`. Another program sees the outline; Forja sees the element.

![The BIM menu in Forja](images/ui-bim-dark.png)

*The BIM menu over a plan drawn with the commands below (a slab, walls with a door and two windows, four round columns and a beam); light theme: [ui-bim-light.png](images/ui-bim-light.png).*

## What an element is

Every element is a plan profile extruded upwards from a base elevation (`base`) by a height. That
is what makes quantities exact and IFC export possible without a 3D solid kernel; it is also the
limit of the model (see *Not yet*).

| Command | Element | Parameters |
|---|---|---|
| `WALL` | Straight segments along a centre line, mitred at corners; a path that comes back to its start is one ring of walls | `path` or a selected polyline, `thickness`, `height`, `base` |
| `SLAB` | Any simple outline | `boundary` or a selected polyline, `thickness`, `base` |
| `COLUMN` | Rectangular (any rotation) or round | `at`, `width` + `depth` or `diameter`, `height` |
| `BEAM` | A straight member, `width` by `depth`, `base` = its underside | `from`, `to` or a selected line |
| `OPENING` | A door, window or void through a wall's full thickness | `wall`, `type`, `offset` or `at` a point, `width`, `height`, `sill`, `layer`; a door draws its leaf and swing (`hinge: start\|end`, `swing: left\|right`) and a window its glass, unless `symbol: false` |

All take `material`, `level`, `name` and `layer` (A-WALL, A-FLOR, S-COLS, S-BEAM; openings draw
their footprint on A-DOOR, A-GLAZ, A-OPEN). From the menu or without parameters they ask for
points on the command line, with a live preview; with parameters they never open a dialog.
Distances are in drawing units (`$INSUNITS`); the defaults (walls 0.2 m thick and 2.8 m high,
slabs 0.25 m, beams 0.3 × 0.5 m, doors 0.9 × 2.1 m, windows 1.2 × 1.2 m with a 0.9 m sill) are
metric and converted. Reports are always in metres.

The drawn geometry and the definition are kept honest with each other. Moving an element (MOVE,
grips, copies, arrays) moves its definition along. Stretching, rotating or scaling it makes the
definition stale: the element is left out of reports and listed in `stale`, and the commands say
to draw it again, instead of reporting quantities of something that is no longer what is drawn.

## Quantities and budgets

`QTO` (Quantity Takeoff) groups the elements by kind, and optionally by material and level, with
count, length, side area (walls, net of openings), plan area and volume. The selection narrows it;
`path` writes a CSV (cells that a spreadsheet would read as formulas are defused).

`BUDGET` prices the same elements with a list of rules: each rule has an optional kind, material
and level filter, a measure (`unit`, `m`, `m2`, `m3`) and a unit price, and prices every element it
matches. Overhead, profit and tax percentages are added in the usual order (for example 13 %,
6 % and 21 % in Spain). Elements no rule matches are returned in `unpriced`, so a budget never
silently leaves work out. It is a calculation on your prices: there is no price database.

## IFC

`IFCOUT` writes IFC4 (ISO 16739-1): project, site, building and storeys, an extruded solid per
element, `Qto_*BaseQuantities`, materials, openings cut with `IfcOpeningElement`, and doors and
windows filling them. `IFCIN` reads walls, slabs, columns and beams whose body is an upward
extrusion (rectangle, circle, arbitrary, indexed polycurve with lines, profiles with voids),
through placement chains and SI or conversion-based units, with storeys and materials. Openings
(`IfcRelVoidsElement`) and the doors and windows that fill them (`IfcRelFillsElement`) come back
cut into their wall, deducted from its areas and volume. Whatever else is in the file is counted
in `warnings` with its class name; nothing is dropped silently.

### Parts that are not extrusions: meshes

Real IFC files hold bodies that are not extrusions: faceted B-reps, triangulated face sets,
swept and clipped solids, mapped (instanced) geometry. `IFCIN` triangulates them and draws each
one as a polyface mesh on layer `IFC-<CLASS>` (for example `IFC-IFCSTAIR`) that carries its class,
name, storey and material as extended data (`FORJA_IFC`). The mesh is the geometry: MOVE and
ROTATE act on it, DXF and DWG keep it, and `QTO` lists it under `meshes` with area and, only when
the mesh is closed, volume (an open mesh reports `null` and is counted in `meshesOpen`; a volume
is never invented). `IFCOUT` writes the meshes back as `IfcTriangulatedFaceSet` with the same
class, name, storey and material. A mesh with more than 30 000 vertices or faces is split into
several polyfaces tied by a group id (a DXF limit) and put back together on reading. Meshes are
not parametric and `BUDGET` does not price them yet.

## Price banks (BC3)

`BC3IN` reads a FIEBDC-3 file (`.bc3`: a price bank or a budget, the format Spanish budgeting
programs exchange) with its own parser: records `~V ~K ~C ~D ~T ~M` (other records are counted in
`ignored`), the declared character set (CP850, CP437 or Windows-1252, or UTF-8 when valid),
price labels, percentage children (`%`), indirect costs, and the rounding of each step that `~K`
declares. Every unit of work is priced from its decomposition, so a price is what the file's own
parts add up to; where a declared price disagrees with that, it is listed in `disagreements`.
`assign` turns chosen codes into price rules (kind, material, level) that `BUDGET` takes as they
are, for the units a building element is measured in (`m`, `m2`, `m3`, `u`); hours, kilograms and
lump sums are listed but never offered as a rule. `BC3OUT` writes a budget as FIEBDC-3 (one
chapter, a unit of work per priced line with its measured quantity, overhead, profit and VAT in
`~K`) that reads back, with the reader, to the same total. Characters ANSI has no byte for are
counted in `replacedChars`, and codes that had to change to be valid are listed in `renamed`.
Only two small synthetic files were available to read (no public price bank could be fetched), so
real banks are untested: `cargo test -p forja-bim bc3_corpus -- --ignored` with
`FORJA_BC3_CORPUS=<folder>` runs the reader over any folder of them.

### How it was checked

The writer was checked against an independent implementation, IfcOpenShell (used from outside, as
a black box; it is not part of Forja): it opens the files, finds the same elements, storeys and
materials, and computes the same volumes (to 1e-9 for polygon bodies; a round column differs by
the expected tessellation of the circle) and the same openings. The check is a recipe, not a test
in the repository, because it needs that program: `cargo test -p forja-bim oracle_sample --
--ignored` writes a sample (set `FORJA_IFC_ORACLE_OUT`) and any IFC library can be pointed at it.
The reader is tested on hand-written foreign files (millimetre units, rotated placements) and on
hostile and truncated input.

## Not yet

- Arc walls, sloped or pitched elements: an element is a vertical extrusion.
- Stairs, roofs, curtain walls, families and parametric components, levels as objects, 3D views and sections generated from the model, schedules as drawing objects.
- `IFCIN` reads non-extruded bodies as meshes (measured, not parametric); a product with no representation, and IFC roofs and other containers, are reported as not imported. A wall that is not a straight rectangle comes back as a polygon with no measured length.
- `BUDGET` prices walls, slabs, columns and beams, not meshes. `BC3IN` ignores records other than `~V ~K ~C ~D ~T ~M` (measurements `~M` are read but not turned into quantities), and `BC3OUT` writes one chapter.
- IFC doors and windows are written without their own geometry. A ring of walls is written with its courtyard as a profile with voids, which `IFCIN` reads as a polygon, not as a wall with its thickness.
- A wall moved by stretching does not carry its opening footprints along (they are plain polylines).
- One element holds 16 000 characters of definition (the DXF limit for extended data): a wall with hundreds of vertices and openings must be split.
