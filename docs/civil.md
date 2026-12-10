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

## Corridors

`CORRIDOR` builds a road model along an alignment and its finished-grade profile (`PROFILESET`):
an assembly of parts going outward from the centre line on each side, a section every `step` metres
plus one at every element boundary, PVI, vertical curve and superelevation station, and the
volumes between them.

| Part | Meaning |
|---|---|
| `lane`, `shoulder`, `slope` | `width` and `slope` (rise over run going outward, a lane falling away from the crown is negative); `follow: true` takes the superelevation lane slope |
| `step` | A vertical offset (`dx`, `dz`): a kerb or a ditch wall |
| `daylight` | Last part: `cut` and `fill` slopes (3 means 3:1) up or down to the ground surface, up to `maxWidth` |

Each section is sampled against the ground surface (`surface`, default `C-TOPO-TIN`); cut and fill
areas are exact for the piecewise-linear ground and design lines, and volumes use the average end
area between consecutive sections. A section where the ground is missing or the daylight cannot
reach it (`tooWide`, `outsideSurface`) is listed in `incompleteStations`: its volume is not
trusted. `draw` chooses the output: feature lines (`<layer>-<code>`, 3D polylines) and/or the
corridor surface as 3D faces, which is also a surface for `SURFVOLUME`.

`SUPERELEVATION` sets the lane slopes along the alignment, from a `table` of
`[station, left, right]`, or automatically for every circular arc from the normal crown, the full
superelevation and the runoff length (the transition is built on the spirals when there are
spirals, and with `tangentFraction` of the runoff on the tangent when there are none). The table is
stored with the alignment and survives DXF and DWG round trips. `CORRIDORSECTIONS` draws a section
view per station (ground, finished grade, centre line, station and cut/fill areas) in a grid, and
`DESIGNCHECK` reports where the alignment and profile break the criteria you give (minimum radius,
spiral and tangent, maximum grade, minimum K of crests and sags, minimum curve length). Only the
limits you pass are checked; Forja ships no design-speed tables and certifies nothing.

Limits: volumes by average end area with no curvature correction; the section rotates about the
centre line; the daylight marches in 0.25 m steps and can miss a narrower ground feature;
only the top of the road is modelled, not pavement layers.

## Pipe networks

`PIPENET` draws a gravity network: a circle per structure (manhole, inlet, outfall) on `C-STRM-STRC`
and a line per pipe on `C-STRM-PIPE`, each carrying its definition under the application name
`FORJA_PIPES`. A pipe goes from `from` to `to`, which is the direction of flow. The position of a
structure is its circle's centre, so moving the circles moves the plan; length and slope are always
computed from the centres and the inverts. `LANDXMLIN` draws the `<PipeNetworks>` of a file and
`LANDXMLOUT` writes them back.

- `PIPEANALYZE` runs the **rational method** down the network (flow = C i A with the intensity at
  the time of concentration, which grows by the travel time in each pipe, or an `a / (t + b)^c`
  intensity curve), **Manning's equation** in every pipe (full capacity, normal depth, velocity,
  Froude number, surcharge), the **hydraulic grade line** from the outfall back up (tailwater or the
  normal depth of the outlet, friction at the downstream depth, structure losses K v²/2g) and the
  checks: capacity, surcharge, adverse slope, flooding, cover, velocity, slope, a pipe smaller than
  the one feeding it, an outlet above the inlet's invert, a structure with several outlets. Metric
  (mm/h, hectares, metres) or `units: "us"` (in/h, acres, feet). `mark: true` colours failures red.
- `PIPESIZE` picks the smallest standard diameter that carries each pipe at no more than `ratio` of
  its full capacity and is not smaller than the pipes feeding it; inverts are kept.
- `PIPEPROFILE` draws the profile of the run from a structure to the outfall: structures from sump
  to rim, invert and crown lines, ground, labels and, with `rain`, the grade line.

Checked against the closed forms (full-flow Manning, the circular partial-flow ratios
Q/Qf = 0.977 and V/Vf = 1.140 at y/D = 0.8, the maximum 1.0757 Qf at 0.938 D, the rational method by
hand, a normal-depth grade line parallel to the invert) and against real Civil 3D exports: 1 497
pipes in seven drainage networks (from a public repository with no licence, so not included). The direction of a pipe comes from the `flowDir` of the structures' inverts, not from
`refStart`/`refEnd` (most pipes in those files are drawn against the flow); with that, Forja's
length (3D barrel) and slope (fall over plan run) equal Civil 3D's declared values for 1 484 of
1 497 pipes. The other 13 are slot drains whose own path is not straight between structures.
Run it yourself with `FORJA_REAL_PIPES=<file or folder> cargo test -p forja-civil --test real_pipes`.

Limits: the model is steady (design peak flow, no hydrographs); a pipe is at uniform flow unless
backed up and the grade line is a standard-step estimate, not a gradually-varied-flow profile; a
structure with several outlets sends everything down the lowest one and says so; no inlet capacity
(grate, curb) or detention; the sample files carry no flows, so the hydraulics are verified against
textbook values, not against Civil 3D or Hydraflow results. Nothing here certifies a design.

## LandXML

`LANDXMLIN` and `LANDXMLOUT` read and write LandXML 1.2: survey points, TIN surfaces,
alignments (lines, curves, spirals), profiles (PVIs, parabolas, circular curves) and pipe
networks (structures and pipes; catchments travel as the first pipe's `<PipeFlow>`, summed). Anything not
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

Solids (extrude, revolve, Booleans), STEP, grading, parcels and alignment profile views are
not implemented; see [gaps.md](gaps.md).
