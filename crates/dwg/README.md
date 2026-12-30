# forja-dwg

Forja's own DWG reader, written from the Open Design Alliance's public DWG specification. It is a
work in progress and **not wired into Forja yet**: the app still opens and saves DWG through
`nodalia-dwg` (acadrust). This crate replaces that path step by step, and only after it matches it.

## What it reads today

- Versions **R2000 (AC1015), R2004 (AC1018), R2007 (AC1021), R2010 (AC1024), R2013 (AC1027) and R2018
  (AC1032)**. Older ones return `Error::UnsupportedVersion`.
- The file container. R2000: header, section locators and their checksums. R2004 and later: the
  masked header, page and section maps, compressed pages and their checksums. R2007 has a container and a
  compression of its own, in Reed-Solomon blocks: damage in them is found by the checksums, not repaired
  with the parity. A file encrypted with a password returns `Error::Encrypted`. Then the classes, the object
  map, and every object's frame (size, type, handle, checksum), checked against the object map.
- From R2007, the separate text and handle streams of each object.
- The **header variables** (`Drawing::header`, by name without the `$`), `MEASUREMENT` included.
- **Tables**: layers, line types (with texts and shapes), text styles, dimension styles with their
  variables, blocks, viewport configurations, views, coordinate systems and applications.
- **Entities**: LINE, CIRCLE, ARC, POINT, TEXT, MTEXT, ATTDEF, ELLIPSE, SPLINE (control and fit
  points), HELIX, LWPOLYLINE, POLYLINE (plane, space, polyface and polygon meshes), SOLID, TRACE, 3DFACE, RAY,
  XLINE, INSERT (arrays and ATTRIBs too), HATCH (polylines and line, arc, ellipse and spline edges, pattern
  lines, seeds), the seven DIMENSION kinds, LEADER, TOLERANCE, MLINE, VIEWPORT, IMAGE and WIPEOUT, with their
  layer, colour, line type and its scale, line weight, visibility and extended data. Since R2004 also true
  colours, transparency and gradient fills; later, multiline attributes, text frames, backgrounds and columns.
- **Objects**: dictionaries, extension records, dictionary variables (`CANNOSCALE`…), groups, multiline
  styles, layouts with their plot settings, image definitions, drawing order, annotation scales, block
  reference clips, and the wipeout and raster variables.
- Text goes through the file's **code page** and its `\U+XXXX` and `\M+NXXXX` escapes, decoded by
  `nodalia-dxf`, the workspace's DXF crate and this crate's only dependency.
- Any other object is counted in `Drawing::skipped` by type code.

## What it does not read yet

Of what Forja uses: tables (ACAD_TABLE) and their styles, multileaders and their styles, and
associative dimension links (DIMASSOC). Solids, regions, shapes, OLE frames and proxies are not read either.
Book colour names, the unit settings of newer extension records, the coordinate systems of views and
viewports, and the preview of blocks are left out.

Versions before R2000 and writing are not started. Until those land, nothing here is a
replacement for acadrust.

## Never crash

Every number in a DWG is hostile. The reader uses checked arithmetic and `get()`, bounds every count
by the bytes left before it allocates, and never panics. A damaged object is recorded in
`Drawing::damaged`, damaged header variables in `Drawing::header_error`, and the rest of the drawing is
still read; a damaged file header or object map is an error.

## Tests

The `nodalia-dwg` bridge is the oracle, only in tests and on native targets: it writes random drawings
as each version above, and what this reader gives is compared value by value with the DXF they came from and with
what the bridge reads from the same file.

- `tests/oracle.rs`: 25 kinds of entity, alone and mixed.
- `tests/tables.rs`: header variables, tables, extended data, code pages, MLINE, VIEWPORT, IMAGE, WIPEOUT.
- `tests/objects.rs`: dictionaries, layouts and the other objects.
- Unit tests of the container: decompression bombs, random compressed data (both compressions)
  and hostile page and section maps with good checksums.
- `tests/hostile.rs` and the `damaged_*` tests: truncations, thousands of random mutations, and
  mutations with the checksums made right again so they reach the decoders.
- `tests/entities.rs`, `tests/more_entities.rs` and the unit tests: the first entities, the bit codes, CRC.

The bridge does not write some values, or changes them on the way, so they were checked against the
specification instead: the order of the multiline style flags, image resolution units (0 none, 2 cm,
5 inches), the thickness and extrusion of ATTRIBs, a layout's insertion base and coordinate system origin
(the bridge has them the other way round) and the elevation of an angular dimension's arc point (the
bridge leaves it at zero).

## Checked on files from other programs

Eleven R2000 drawings published with permissively licensed projects (ACadSharp, GDAL, Apache Tika,
Aspose.CAD's examples and ezdxf) were read by hand; none is kept here. All of them read with no
damaged object, and the decoders stop where each object's data ends or before trailing fields they
leave out on purpose. One has the same drawing saved by AutoCAD as DXF: its entities, header
variables, layers, line types, text styles, layouts, image definition, multiline style, block clip,
dictionaries and extension records have the same values as the DXF.

They also settle places where the specification is wrong or contradicts itself:

- STYLE: the shape file flag comes before the vertical one.
- LTYPE: bit 2 of a dash's flags is a text and bit 4 a shape. AutoCAD also sets bit 8, dropped here.
- XRECORD: a string's length is a short, as in the specification's own example.
- Object map: the running handle and offset start again on every page.

Still open: none of these drawings has an elliptic hatch edge, and the specification gives no unit for
its angles (given as stored). The one with a DXF has no layout with an insertion base or origin other than
zero, no ATTRIB with thickness, no angular dimension with an elevation and no multiline style with flags, so
those rest on the specification alone.

### Newer versions

The same projects publish newer drawings (a few of them twice): 9 of R2004, 7 of R2007, 14 of
R2010, 23 of R2013 and 17 of R2018 were read by hand; none is kept here either. Every one reads with no
damaged object and no header error, and the decoders again stop where each object's data ends, except before
the fields listed above as left out. ACadSharp publishes a DXF copy of its sample in each version: what this
reader gives for the entities and header variables was compared with them, and the differences left are things
the DXF writes in another way or anew.

Where those files (and the bridge) differ from the specification:

- An entity has no "nolinks" bit since R2004.
- A true colour's value is there only without a book colour (`0x4000`); with one, only its handle is.
- Table records have no "64" flag and no "dependent on an external reference" bit from R2007, only the index.
- The block record of an external reference has no list of its entities since R2004.
- In R2007's compression, pieces of 2, 3 and 16 literals are themselves out of order. The names in its section
  map have their length in bytes, and pages can be larger than the section's page size.
- LEADER has no box width and height from R2010.
- `MENU` is still among the header variables in R2007 and later.
- The class and header sections have an extra size word from R2018, and in R2010 and R2013 files whose
  maintenance version is over 3.

HELIX and polygon meshes were not in any of these files, so for the newer versions they rest on the bridge.

## Clean room

Built from the ODA public specification and from files we generate ourselves. The bridge is used
only through its public functions; neither its code nor any GPL, LGPL or AGPL code (LibreDWG and others)
was read or copied.
