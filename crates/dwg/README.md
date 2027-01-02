# forja-dwg

Forja's own DWG reader, written from the Open Design Alliance's public DWG specification. **Forja
opens a DWG with it when it reads everything the older path would give**; any other file is still
opened, and every file still saved, through `nodalia-dwg` (acadrust), called the bridge below.

## When Forja uses it

`forja_io::read_dwg` returns the drawing and a `DwgReader`: `Own`, or `Bridge` with the reason. The bridge
opens the file when the version is not one below, it is encrypted, the header variables or any object
are damaged, a vertex or attribute has no entity, or the file has an object of a kind this reader skips.
The one exception are kinds neither reader gives Forja (the list in `crates/io/src/dwg_own.rs`): both leave
them out, and the person is told so.

What was read becomes DXF groups (`crates/io/src/dwg_own/`) and goes through Forja's DXF reader, as the
bridge's DXF does, so one mapping decides what a group means. A file calls all its anonymous
blocks of a kind the same (`*D`, `*U`…); there they get a number each, by their place in the block table.

### Planar inline solids and regions, 2027-01-02

The macOS reader retest now covers **67 of 70** distinct public files.
The 64 in the previous check kept their entity counts and ordered group
hashes. The new set has 158,982 entities. ASCII and binary DXF group
round trips each retained 3,914,260 groups, including 540,418 handles
or references, with no differences at absolute or relative tolerance
1e-14 for real values. The R2004 and R2000 documents each kept two
DATATABLE objects omitted by the worker. An isolated document and table
layout check verified all 14 symbol placements across the seven additions.
The remaining files are AC1009, AC1014 and the R2010 conference room.
The worker still warns about omitted records in the last two.

For the three R2004, R2007 and R2010 mixed drawings the low-level reader
retains the original binary modeler payloads. Before selecting the native
route, the DXF mapping converts supported planar topology, straight edges,
transforms and persistent subentity attributes to SAT lines. It validates
record names, typed fields, finite numbers, references and the final record.
A missing or mismatched target, unsupported layout, line longer than 255
bytes after caret escaping, body over 8 MiB or combined text over 64 MiB
defers the whole drawing. No history operation is executed.

All 843 text lines from the nine bodies matched the installed worker
exactly by handle and in order, as did their subclass markers, group 70
and the four history references. This verifies exchange of those records.
There is no solid modelling kernel here. Other surface types, the two
old formats and native DWG writing are still open.

### Separate modeler data and table symbols, 2027-01-02

For R2013 and R2018, the reader follows the active segment and data indexes
in `AcDb:AcDsPrototype_1b` (Open Design specification, chapter 24). It binds
each supported binary body to one REGION or 3DSOLID by its original handle.
The DXF path gets ACDSDATA, the revision GUID and any solid history link.
Geometry is retained as opaque bytes. The data section is limited to 64 MiB.
Missing, repeated or overlapping bodies, unknown schemas, unsupported
external blobs and broken history links fail the whole-file check.

A plain symbol cell now has a named block, scale, rotation and auto-fit flag.
The reader matches the INSERTs in the table picture by block name and
occurrence and measures their offsets from the cell corners. Without a
picture it uses the cell centre. The renderer and DXF block writer share
the placements. The DXF cell points to the newly allocated BLOCK_RECORD.
Attributes and unresolved references still defer to the bridge.

A fresh build of the reader and group mapping on macOS opened **64 of 70**
distinct public DWGs natively, up from 60. The previous 60 retained their
entity counts and ordered group hashes. The 64 have 157,959 entities.
ASCII and binary DXF each preserved 3,774,965 groups including 530,675
handles or references (absolute or relative tolerance 1e-14 for reals).
An isolated document and table layout test checked both symbols in each
of the four additional drawings, including the anonymous block and the
small scale of the named block. The R2000 drawing retained two DATATABLE
objects absent from the installed worker's DXF.

Across the three newer drawings all 54,432 geometry bytes in nine bodies
matched the worker output by handle. Both available companion DXFs
agreed on all six revision GUIDs and history links. The worker wrote zero
GUIDs. The separately saved DXFs differed in 56 geometry bytes overall.
These checks do not establish visual parity or validate a DWG save.
Six drawings still require the bridge at this checkpoint, including two
pre-2000 samples, three with inline SAB and the conference room.

### R2010 shape history and earlier whole-file retest, 2027-01-02

The R2010 conference room sample stores shape history revision 29/37.
The reader keeps the graph link, the positive group 92 value and flags
0 and 1. This revision applies only to the history record. The individual
modelling operations have their own revisions. All 297 groups of the 33
histories matched the installed Forja worker's DXF in order by handle.

The reader used to report eight solids as damaged when it skipped their
history. A deferred history with a matching owner now stays in the skipped
count without a second error on the solid. A missing target or a different
owner still triggers an error.

A fresh isolated build of the reader and DXF mapping on macOS selected the
same 60 of 70 distinct public drawings as before. The 156,595 decoded
entities and hashes of the ordered groups were unchanged. ASCII and binary
DXF each preserved 3,604,377 groups, including 518,467 handles or references,
with absolute or relative tolerance 1e-14 for real values. The nine binary
bodies in the R2004, R2007 and R2010 sample set matched all 53,401 bytes
and nine display points from a separate extraction.

The installed worker produced parseable DXF for the other ten drawings.
It warned of 70 omitted subentity material records in the conference room
and two DATATABLE objects in each of the R14, R2000 and R2004 samples.
The test did not edit or overwrite the DWGs or check rendering.

### R2007 tables and inline binary modeler data, 2027-01-02

R2007 ACAD_TABLE uses the older grid layout with a full-width mask and
a typed value after the cell overrides. The reader keeps inline UTF-16
text separate from the cached display string. It also reads standalone
TABLECONTENT objects with multiple items per cell in R2007 and later.
The restriction to one item applies to the embedded editable layout.

With the [paired samples](https://github.com/DomCR/ACadSharp/tree/695516a7f097b4688add1011e8e017d461a85ac2/samples),
the R2007 reader matched 837 of 838 groups from the insertion point
onward across two tables. Eight separate TABLECONTENT records in R2007,
R2010, R2013 and R2018 matched 18,936 of 18,940 groups from the first
subclass. The five differences were references to anonymous blocks.
The reader keeps the DWG identifiers. These are record comparisons.

For REGION and 3DSOLID in the tested R2004, R2007 and R2010 layouts,
`Drawing::binary_modelers` exposes the original inline SAB bytes, the
display point and the history reference when present. The reader checks
the header, the trailer at the frame boundary and the history owner.
An embedded end marker cannot cut the body short. A body is limited
to 8 MiB. The planar subset can now be converted to text as described above.
Wire lists and geometry evaluation are outside this reader.

### Linked table contents and modern tables, 2027-01-02

The reader handles separate TABLECONTENT records in R2000 through R2018 and
the linked data inside unrotated ACAD_TABLE entities in R2010/R2013/R2018.
The low-level record keeps typed values, cached display strings, formats,
custom data, margins, borders, row styles, block links and merged ranges.
The standalone layout can hold multiple items per cell. The editable path
supports a single item in a continuous grid with no breaks.

Forja uses the same table mapping for DWG and DXF. Text keeps its original
case. For numbers, dates and points the cell shows the cached display string
when present. Editing and saving the document carries that text, without
reconstructing the original typed data or all appearance overrides. A double
in the value envelope does not override the cell's text height.

Fields, live data links, locked cells, attributed block cells and unsupported
layouts still require the bridge. The decoder bounds the grid at 32,767 cells
and the linked record at one million groups. It checks row lengths, merged
ranges, sizes and the ends of the data, text and handle streams.

An independent field probe used the [public sample pairs](https://github.com/DomCR/ACadSharp/tree/695516a7f097b4688add1011e8e017d461a85ac2/samples).

- Four separate records in AC1015 and AC1018 agreed on 8,802 of 8,804
  groups from the first subclass. The remaining two were anonymous block
  references with different handles in the DXFs.
- Six embedded tables in AC1024, AC1027 and AC1032 agreed on all 57 row and
  column sizes, merged spans, and the text or empty state and text heights
  of all 117 non-block cells. These include 21 cached formatted values.
  All six block scales agreed. Three anonymous block IDs differed. The
  reader retains the DWG links and defers those mixed tables to the bridge.
- These checks concern individual records. The whole-file retest appears above.

### Inline tables and extrusion history, 2027-01-02

R2000 and R2004 ACAD_TABLE entities with an unrotated unit-scale insertion,
horizontal direction and inline text now feed the editable table mapping.
It takes the insertion point, row and column sizes, merged spans, text and
cell text heights. The reader keeps the verified border and colour overrides
as groups. The editable model does not retain every appearance override.
A field link, an attributed block cell, an unresolved block or style, or an unsupported
layout sends the drawing to the bridge. The grid is limited to 32,767 cells.
Overlapping merges, extra handles and trailing data are rejected.

The 33/329 extrusion history node keeps its direction, sweep parameters,
two transforms, material and opaque profile. Only the tested 77/672 layout
with no second profile is accepted. A node must belong to its solid's graph.
This does not add a solid modeller or a DWG writer.

Independent field checks used the [same public pairs](https://github.com/DomCR/ACadSharp/tree/695516a7f097b4688add1011e8e017d461a85ac2/samples).

- In both AC1015 and AC1018, all 296 groups from insertion onward agreed
  for the 7 × 3 text table. In each 4 × 5 mixed table, 230 of 231 agreed.
  The second block cell has a different handle in the paired DXF. The
  reader keeps the DWG handle. Both mixed drawings needed the bridge at this checkpoint.
- In AC1024, AC1027 and AC1032, all 258 nonbinary extrusion groups agreed.
  All 84 profile bytes in each DWG matched the first 672 bits in its DXF.
  Each DXF has an extra CC byte beyond the declared length. The reader
  never appends it. The AC1015 and AC1018 DWGs had the same layout but
  their paired DXFs did not include that node.

### R2000 solids and cached table geometry, 2027-01-02

The reader can carry text modeler data from R2000 REGION, 3DSOLID and BODY entities
through DXF as opaque records. It joins SAT blocks before splitting lines so a CRLF
split between blocks does not change the data. A display point with empty wire
and silhouette lists is supported. Binary bodies, a second body, lines needing
continuation groups and other wire layouts still require the bridge. These entities
cannot be edited as solid geometry.

The tested shape history layout stores a graph and a box node with a transform,
material link and three dimensions. A box must belong to a solid's own graph.
Cached TABLEGEOMETRY records retain cell sizes, per-cell links and the positions
and sizes of individual contents. See the linked table checks above for TABLECONTENT.

A field check used the [public sample pairs](https://github.com/DomCR/ACadSharp/tree/695516a7f097b4688add1011e8e017d461a85ac2/samples)
and an independent local probe of the layouts. These counts describe the fields,
not a new measurement of whole-file selection.

- In AC1015 the two solids and one region contain 14,784 bytes in 275 SAT lines.
  After DXF caret escaping 272 lines matched the paired DXF. Line two of each
  body differs between files. Keep the original DWG line in all three cases.
- Ten geometry records in AC1015, AC1018, AC1024, AC1027 and AC1032 matched
  3,090 numeric and handle groups in row order. The table object IDs can differ.
- In AC1024, AC1027 and AC1032 the two history headers and one box per drawing
  matched 141 groups from the first subclass onward. The tolerance for reals was
  1e-14 absolute or relative. See the separate extrusion check above.
- The mixed samples needed the bridge at this checkpoint. Saving a DWG still uses the bridge.

### R2000–R2007 records and table styles, 2027-01-02

Of the same 70 distinct public DWGs below, 58 selected the native reader at
`d72dd2b9` and 60 do with the changes here. For those 58, entity counts and hashes
of ordered DXF codes and values were unchanged. For all 60, serializing the projected
groups to ASCII DXF and binary DXF and parsing each back kept 3,604,377 groups per
format, including 518,467 handle groups. The comparison used an absolute or relative
tolerance of 1e-14 for real values. These are reader and group checks. They do not
measure editing, display or writing a DWG.

- In `sample_file.dwg` (R2000), inline visibility names, the graph, persistent IDs and
  the revision one association network are supported. The expression and its element
  can have different revisions. Twelve records matched all 352 groups from the installed
  Forja worker. The native reader also retains a purge marker. Two `BREAKDATA` objects
  differ from the worker output, which omits all four target paths. The reader keeps
  the four references and checks that each target dimension lists its break as a
  reactor. Only local dimension references with no explicit points are covered.
- In `testDWG-AC1027.dwg`, all eight table styles decode. A link must resolve to a
  separate `TABLETEMPLATE` object. The seven templates themselves are still omitted
  with a warning. Of 712 style groups from AcDbTableStyle onwards, 16 text style names
  and two merge flags differ from the worker. The native path uses the row's stored
  style and the table's merge bit.
- In the mixed R2000, R2004 and R2007 samples, the paired DXFs agree on 5,496 mesh
  groups, 33 PDF placement and definition groups, and 420 groups from scale actions
  and linear and visibility parameters, starting at their respective subclass markers.
  Older scale actions interleave connection IDs and labels. For the R2004 metadata
  tables, 149 non-link groups match. All 41 object cells point to XRECORDs owned by
  their respective tables. The IDs differ between the files, but all 308 XRECORD
  groups match in cell order.
- Ten drawings needed the bridge at this checkpoint. Two predate R2000 and eight contain solids,
  modelling history or visible tables. A metadata table does not draw a visible table.

### Polar blocks, underlays and linked records, 2027-01-02

- Polar parameters and grips retain separate distance and angle limits. A polar stretch
  carries two lists. The first rotates whole entities and the second stretches indexed
  vertices. The public polar DWG and its companion DXF contain different graphs, so the
  field comparison used the DXF produced from the DWG by the installed Forja worker.
- A PDF page or DGN model in the XY plane can carry positive XYZ scales and a rotation.
  Preserve the definition, placement, display flags, contrast and fade. A missing definition
  or a reference to the wrong file type sends the drawing to the bridge. No path is opened.
- A version 2 `DATATABLE` can contain text, signed integers, reals and owned records, with a combined
  limit of 32,767 cells. This is a metadata object, separate from a visible `ACAD_TABLE`.
- Flat persistent subentity ID lists and simple version 2 association networks, actions
  and dependencies keep the stored references. Loading does not evaluate these links.
  Nonempty topology mappings and action parameter sections still need the bridge.

The synthetic frames cover these layouts and malformed counts, references, transforms
and extra data. The 53-of-70 measurement below predates these additions.

### Dynamic blocks before polar support, 2027-01-02

The reader now preserves evaluation graphs, parameters, grips, actions, block representation
links and purge markers in the tested R2007 through R2018 layouts. It emits the DXF records
that Forja already reads. Loading the graph does not execute its actions. Changing a parameter
and writing DWG are separate operations.

Graph node indices and expression IDs are different. IDs can have gaps. Each node must refer
to an expression with the right ID and owner, and edges must stay within the graph. The reader
also checks the membership of visibility states and their references to other expressions.
Counts are bounded at 32,767 nodes, edges or lookup cells per list. Unexpected fields, revisions
or extra handles send the drawing to the bridge. Grip expressions have two special finite real
values that the paired DXF represents differently. Only those exact values are translated.

- Nine of the ten [ACadSharp dynamic block samples](https://github.com/DomCR/ACadSharp/tree/695516a7f097b4688add1011e8e017d461a85ac2/samples/dynamic-blocks)
  now pass native selection. These cover alignment, base point, flip, linear, lookup, point,
  rotation, visibility and XY. All 3,018 groups from 102 objects matched the paired DXF records
  by handle, including group order and the text of lookup cells. Real values use a relative
  or absolute tolerance of 1e-14.
- The four mixed drawings in AC1021, AC1024, AC1027 and AC1032 each matched another 555 groups
  from 18 objects. These include visibility states that refer to other expressions. Solids and
  tables in the same drawings still require the bridge.
- The R2007 architectural annotation drawing in Apache Tika and the R2013 floor plan in GDAL
  also pass native selection. They exercise revisions 27/25 and 31/125 of the expression data.
  These two drawings have no paired DXF in this check. Their supported layouts are restricted
  to the kinds observed in each revision.
- Across the same 70 distinct DWGs described below, 53 now pass native selection, up from 42
  at `ab09eba9`. The original 42 retained their entity counts and identical sequences of group
  codes and values. This sample measures the reader and group conversion, not how common a
  feature is in production drawings.

The polar sample required the bridge in this run. Its two graphs did not correspond to the single
graph in the companion DXF. Explicit lists of allowed distances and angles still need the bridge.

### DWG and DXF comparison before dynamic blocks, 2027-01-02

For R2010, R2013 and R2018 the reader now keeps these records as DXF groups:

- Subdivision meshes (`MESH` v2), including face winding, explicit edges, crease values and the
  subdivision settings. The reader keeps level zero without tessellating. It accepts at most
  1,048,576 coordinate, face, edge and crease values combined per mesh.
- `GEODATA` v3, including the coordinate system, units, north, observation tags and transformation
  mesh. It preserves the reference system without projecting the drawing.
- Text annotation contexts (`ACDB_TEXTOBJECTCONTEXTDATA_CLASS` v4) with their scale handles.
- PDF definitions and simple PDF underlays in the XY plane at unit scale without rotation or a
  clipping boundary. Reading a reference never opens or renders the linked file.

The [ACadSharp sample files](https://github.com/DomCR/ACadSharp/tree/master/samples) include
DWG and DXF copies of the same drawings. The native reader now accepts `geolocation/geoloc.dwg`
without the bridge. All 97 GEODATA groups matched, including the 12 point pairs and the long
coordinate system definition. North is two raw doubles in this file, despite the three listed
in ODA section 20.4.78.

In `sample_AC1024`, `sample_AC1027` and `sample_AC1032`, the two meshes, the PDF reference and
definition and both annotation contexts matched the corresponding ASCII DXF groups (1,901 per
file, excluding cached pictures, absolute or relative tolerance 1e-14 for real values). Other
records in these drawings still require the bridge.

A separate check compared the native reader at `3c8cc293` with `ab09eba9`. Of 70 distinct
public drawings (AC1009 through AC1032 from ACadSharp, Aspose.CAD Java and .NET, GDAL, ezdxf
and Apache Tika), 42 passed native selection, up from 39. The three additions are `geoloc.dwg`,
`meshes.dwg` and `export_sample.dwg`. The original 39 kept their entity counts and the same
sequence of DXF codes and values. The test excluded a seven-byte signature and an AC1006 file.
This measures reader selection and group conversion only. It does not test saving DWG.

Across the four paired files and the two other additions, all 12,164 selected groups survived
writing and reading both ASCII and binary DXF. Handles are hexadecimal strings. Treating them
as binary chunks used to append a zero to odd-length identifiers in ASCII output.

### Baseline on 2027-01-01, before these additions

Of 84 readable drawings published with other projects (70 once copies are counted once), 49 (58 %) opened
with this reader (39 of the 70) and 35 with the bridge. Many are samples of one feature each or one drawing in
several versions, so that says little about everyday drawings. What sent files to the bridge, by how many of
the 35 have it (a file usually has several):

| Not read | Files |
|---|---|
| Dynamic blocks (`ACAD_EVALUATION_GRAPH`, their parameters, grips and actions) | 22 |
| Associativity records of entity parts (`ACDBPERSSUBENTMANAGER` and `ACDBASSOCPERSSUBENTMANAGER`) | 12 |
| 3D solids and their history (`3DSOLID`, `ACSH_…`) | 9 |
| Meshes (alone in 2) | 9 |
| Tables, regions, PDF underlays | 7 |
| Annotative text context data (alone in 1) | 5 |

Also alone in one file each: geographic data, a table style laid out in a way not known, and the versions
AC1009 and AC1014.

Best of three in a release build on a shared machine, reading to a finished drawing (the largest files the own
reader opens, then all 49):

| File | Own | Bridge |
|---|---|---|
| 1.97 MB | 348 ms | 439 ms |
| 688 KB | 45 ms | 61 ms |
| 675 KB | 41 ms | 61 ms |
| 520 KB | 55 ms | 59 ms |
| The 49 files | 1.39 s | 1.82 s |

A file that falls back is read by both, so it opens slower than before.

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
  XLINE, SHAPE, OLE2FRAME, MULTILEADER, INSERT (arrays and ATTRIBs too), HATCH (polylines and line, arc, ellipse and spline edges, pattern
  lines, seeds), the seven DIMENSION kinds, LEADER, TOLERANCE, MLINE, VIEWPORT, IMAGE and WIPEOUT, with their
  layer, colour, line type and its scale, line weight, visibility and extended data. Since R2004 also true
  colours, transparency and gradient fills; later, multiline attributes, text frames, backgrounds and columns.
- **Proxies**: proxy entities and objects, and the objects of applications built on AutoCAD (architecture,
  building services, civil and mechanical engineering), which come through as the proxies the bridge makes
  of them: their data bit by bit, their pictures and the objects they refer to, written back on saving. Of
  `ACMESCOPE`, `ACMESTATEMGR` and `ACMECOMMANDHISTORY` only the class is kept, as the bridge does.
- **Objects**: dictionaries, extension records, dictionary variables (`CANNOSCALE`…), groups, multiline
  styles, layouts with their plot settings, image definitions, drawing order, annotation scales, block
  reference clips, the wipeout and raster variables, table and cell styles, multileader styles, visual
  styles, materials, suns, section and detail view styles, book colours, the ties of associative dimensions
  (DIMASSOC), fields, and mental ray and RapidRT render settings. One of these that is not laid out as known
  counts as not read; so does a field with a value that is a point, an object, a buffer or of the general kind.
- The document's properties.
- Text goes through the file's **code page** and its `\U+XXXX` and `\M+NXXXX` escapes, decoded by
  `nodalia-dxf`, the workspace's DXF crate and this crate's only dependency.
- Any other object is counted in `Drawing::skipped` by type code.

## What it does not read yet

Tables outside the subsets above, other binary modeler layouts, unverified history layouts and complex
persistent subentity mappings still use the bridge. Table templates remain omitted with a warning. So do mesh property overrides, other annotation contexts, older geographic
records and underlays outside the cases above. The unit settings of newer extension records, the coordinate systems of views and
viewports, and the preview of blocks are left out.

Versions before R2000 and writing are not started. Until those land the bridge stays.

## Never crash

Every number in a DWG is hostile. The reader uses checked arithmetic and `get()`, bounds every count
by the bytes left before it allocates, and never panics. A damaged object is recorded in
`Drawing::damaged`, damaged header variables in `Drawing::header_error`, and the rest of the drawing is
still read; a damaged file header or object map is an error.

## Tests

The `nodalia-dwg` bridge is the oracle, only in tests and on native targets: it writes random drawings
as each version above, and what this reader gives is compared value by value with the DXF they came from and with
what the bridge reads from the same file.

- `tests/exchange.rs`: synthetic frames with separate text and handle streams, mesh truncations,
  annotation scale, PDF placement and a geographic mesh with a Unicode coordinate system.
- `tests/exchange/linked.rs` checks DGN placement, table limits, persistent IDs and associations.
- `tests/exchange/dynamic.rs`: polar stretch, sparse graphs, typed and untyped grip values, visibility,
  parameter connections, lookup tables, action geometry, truncated records and invalid counts.
- `tests/oracle.rs`: 25 kinds of entity, alone and mixed.
- `tests/tables.rs`: header variables, tables, extended data, code pages, MLINE, VIEWPORT, IMAGE, WIPEOUT.
- `tests/objects.rs`: dictionaries, layouts and the other objects.
- `crates/io/src/dwg_own/tests.rs`: drawings written by the bridge and read both ways, multileaders, shapes, OLE
  frames, associative dimensions, proxies and render settings among them. The bridge writes no fields, so the
  field decoder is tested with bits written by hand.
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

## Where the drawings differ

`crates/io/src/dwg_own/tests.rs` opens drawings of every version both ways and compares every field of the two
documents. These differences are left, and the own reader has what the file says:

- The bridge drops some 45 header variables (`ISOLINES`, `DIMTXSTY`, `UCSORTHOREF`, `VERSIONGUID`…) and gives values of its
  own to `ACADMAINTVER`, `OSMODE`, `TDUCREATE` and `TDUUPDATE`.
- It drops the material of a layer, the description of a multileader style and the book name of an entity's colour.
- It makes the dictionary an object is in one of its reactors, whether the file does or not.
- `DIMFXL` is not in files before R2007: the bridge gives 0, this reader Forja's default (1).
- In metric files with an imperial style `Standard`, the bridge gives that style metric values (an
  extension line offset of 0.625 for the file's 0.0625).
- It gives the angles of elliptic hatch edges in radians where DXF has degrees.
- It keeps only some of the reactors of a dimension style, and spells the standard text style of a table style
  `Standard` whatever the file calls it.
- It writes the compound file in an OLE frame anew (the same streams); this reader keeps the file's bytes.
- It drops a dimension style's suffix `<>`, which means the same as none.
- Notes: this reader also tells of the application objects neither gives.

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

- From R2007, a stored proxy's texts start with the name of its class, which is not one of the object's.
  Data in a format before R2007 has no texts apart.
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

Layouts the specification lacks or has differently, worked out later from files and the bridge:

- DIMASSOC and the render settings are not in it.
- MULTILEADER has its block attribute values in every version, not only the older ones.
- A field value that is a text has a long size and then the bytes, among the data even from R2007; the text
  that shows it is an ordinary one. The two read the same only up to 255 bytes.
- Before R2010 a visual style that keeps what a newer program said of it (`ACAD_XREC_ROUNDTRIP` in its
  dictionary) can have a positive face opacity or specular amount that is switched off by its face modifiers;
  DXF has it negative, as the bridge gives it.

HELIX and polygon meshes were not in any of these files, so for the newer versions they rest on the bridge.

## Clean room

Built from the ODA public specification, public drawing pairs and files we generate ourselves.
Comparisons use the bridge as a black box. The worker's request and response framing is used
only to exchange bytes with the installed application. No conversion code or GPL, LGPL or AGPL
code (LibreDWG and others) is used as a source for the native reader.
