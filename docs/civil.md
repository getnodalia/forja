# Civil design and meshes

Forja's civil tools run on its own engines, `forja-civil` and `forja-mesh`: no other program is
called, and nothing is copied from another CAD or GIS product. Both are pure Rust, build for the
web, and are driven through ordinary commands, so the Civil menu, the command line, scripts, the
CLI, the control channel and MCP all do the same thing.

What is drawn is plain geometry, so it survives DXF and DWG: a surface is a set of 3D faces on a
layer (`C-TOPO-TIN` by default), contours are polylines at their elevation, and an alignment is a
polyline that carries its definition (lines, arcs, spirals, profiles) as extended data under the
application name `FORJA_CIVIL`. Another program sees the geometry; Forja sees the design.

![A surface's contours with an alignment and its station labels in Forja](images/ui-civil-dark.png)

*The Civil menu, contours (major ones in orange) and an alignment with spirals and station labels; light theme: [ui-civil-light.png](images/ui-civil-light.png).*

## Surfaces

| Command | What it does |
|---|---|
| `SURFCREATE` | Triangulates points (given, or the selected points, 3D polylines and 3D faces) into a constrained Delaunay TIN, with breaklines and an optional longest edge |
| `SURFCONTOUR` | Contour polylines at an interval, with a major contour every N, on their own layers |
| `SURFELEV` | Elevation, slope and aspect at a point |
| `SURFVOLUME` | Exact cut and fill against a datum, or between this surface and a design surface |

The triangulation uses exact integer predicates on a snapped grid, so rounding can never corrupt
its topology; elevations are never snapped. Volumes are exact over the triangles.

## Alignments, profiles and sections

| Command | What it does |
|---|---|
| `ALIGNPI` | Designs an alignment from points of intersection with a radius and optional entry and exit spirals |
| `ALIGNPOLY` | Makes an alignment from a polyline (arcs from bulges) |
| `ALIGNSTATIONS` | Station labels at an interval and at both ends (`1+250.50`) |
| `ALIGNLOCATE` | Point at a station and offset, or the station and offset of a point |
| `PROFILESET`, `PROFILEELEV` | Vertical alignment from PVIs with parabolic or circular curves; elevation and grade at a station |
| `PROFILEGROUND`, `CROSSSECTION` | The ground along an alignment and across it, read from a surface |

Offsets are positive to the right of the direction of travel.

## LandXML

`LANDXMLIN` and `LANDXMLOUT` read and write LandXML 1.2: survey points, TIN surfaces,
alignments (lines, curves, spirals) and profiles (PVIs, parabolas, circular curves). Anything not
understood is listed in `warnings`; nothing is silently dropped. The XML reader refuses entity
declarations and caps depth and size.

## Survey points

`PTSIN` and `PTSOUT` read and write the plain-text point lists a total station, a GNSS receiver
or a spreadsheet produces: one point per line, separated by commas, semicolons, tabs or spaces
(`;` files may use decimal commas). The column order is a string of letters: `P` point number, `N`
northing (Y), `E` easting (X), `Z` elevation, `D` description; `X` and `Y` mean `E` and `N`.
Without `format`, 3 columns are `XYZ`, 4 are `PNEZ` (or `XYZD` when the last is text) and 5 or
more are `PNEZD`; northing comes first, as in surveying, so say `PENZD` or `PXYZD` when yours does
not. A header line, blank lines, `#` and `//` comments and a byte order mark are skipped; a line
that is not a point is skipped and listed in `warnings` (the first 20, then a count); a file with no
point at all is an error. Numbers that are not finite or over 1e12 are refused, and a file holds at
most 5 million points. Text that is not UTF-8 is read as Latin-1.

Each point is a POINT object (layer `C-TOPO-PNTS`, or `C-TOPO-PNTS-<description>` with
`layerByCode`) that carries its number and description as extended data (`FORJA_SURVEY`), so they
survive DXF and DWG and `PTSOUT` writes them back. `labels` draws the number, the elevation and
the description beside each point on `C-TOPO-TEXT`, at `textHeight` (by default 1/120 of the
points' extent). A selected set of points feeds `SURFCREATE` as before.

From a menu or typed without parameters these commands (and LandXML, OBJ and STL import and
export) ask for the file with the host's file dialog; with parameters they never do.

## Meshes

| Command | What it does |
|---|---|
| `OBJIN`, `STLIN` | Draw a Wavefront OBJ or an STL file (binary or ASCII) as 3D faces |
| `OBJOUT`, `STLOUT` | Write the 3D faces and polyface meshes of a layer, the selection or the drawing |
| `MESHINFO` | Area, enclosed volume, bounds and whether the mesh is watertight (open edges, folds, degenerate triangles) |

OBJ polygons are fanned from their first corner, which is exact for convex faces. Binary STL stores
single precision, so a written mesh is rounded to `f32`.

## Not done yet

Solids (extrude, revolve, Booleans), STEP, grading and corridors, pipe networks and parcels are
not implemented; see [gaps.md](gaps.md).
