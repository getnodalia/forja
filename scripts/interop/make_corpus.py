"""Builds the DXF corpus the round-trip harness is run on (`forja-cli roundtrip DIR`).

ezdxf (MIT) is an external oracle and fixture generator only: it is never linked, bundled or
shipped. Needs `pip install ezdxf`; run `python3 scripts/interop/make_corpus.py OUT_DIR`.
After the round trip, `ezdxf.recover.readfile(...).audit()` on each saved file is the second check.
"""
import sys, math, ezdxf
from ezdxf import colors
from ezdxf.enums import TextEntityAlignment
from ezdxf.math import Vec3

out = sys.argv[1]

def build(ver):
    doc = ezdxf.new(ver, setup=True)
    if ver != "R12":
        doc.units = ezdxf.units.MM
    msp = doc.modelspace()
    for i, (n, c) in enumerate([("WALLS", 1), ("DIMS", 3), ("TEXT", 7), ("HATCH", 5), ("3D", 6), ("HIDDEN", 8)]):
        doc.layers.add(n, color=c, linetype="CONTINUOUS" if n != "HIDDEN" else "DASHED")
    doc.styles.add("ARIALX", font="arial.ttf")
    # basic
    msp.add_line((0, 0), (100, 0), dxfattribs={"layer": "WALLS"})
    msp.add_circle((50, 50), 20, dxfattribs={"layer": "WALLS", "color": 2})
    msp.add_arc((50, 50), 30, 20, 200, dxfattribs={"lineweight": 50})
    if ver != "R12":
        msp.add_ellipse((150, 50), (30, 0), 0.5, 0.1, 4.0)
    msp.add_point((5, 5))
    (msp.add_lwpolyline if ver != "R12" else (lambda *a, **k: None))([(0, 100, 0, 0, 0.5), (50, 100, 2, 2, 0), (80, 130, 0, 0, -0.3), (20, 150)], format="xyseb", close=True, dxfattribs={"layer": "WALLS"})
    msp.add_polyline2d([(0, 200), (30, 210), (60, 190)], dxfattribs={"layer": "WALLS"})
    msp.add_polyline3d([(0, 0, 0), (10, 10, 5), (20, 0, 10)])
    if ver != "R12":
        msp.add_spline(fit_points=[(0, 300), (30, 330), (60, 290), (90, 320)])
        msp.add_open_spline(control_points=[(0, 350), (20, 380), (60, 340), (90, 370)], degree=3)
        msp.add_ray((0, 0), (1, 1))
        msp.add_xline((10, 10), (1, 0))
    msp.add_3dface([(0, 0, 0), (10, 0, 0), (10, 10, 5), (0, 10, 5)], dxfattribs={"layer": "3D"})
    msp.add_solid([(0, 0), (10, 0), (0, 10), (10, 10)])
    msp.add_trace([(20, 0), (30, 0), (20, 10), (30, 10)])
    mesh = msp.add_polymesh(size=(3, 3))
    for i in range(3):
        for j in range(3):
            mesh.set_mesh_vertex((i, j), (i * 10, j * 10, (i + j) % 2))
    # text
    msp.add_text("Hello, Nodalia ñ é ü", height=3.5, dxfattribs={"layer": "TEXT", "style": "ARIALX", "rotation": 15}).set_placement((200, 200), align=TextEntityAlignment.MIDDLE_CENTER)
    if ver != "R12":
        mt = msp.add_mtext("{\\fArial|b1;Bold}\\PSecond line\\P{\\C1;red} width", dxfattribs={"char_height": 2.5, "layer": "TEXT"})
        mt.set_location((200, 250), None, 6)
        mt.dxf.width = 60
        mt2 = msp.add_mtext("\\A1;Stacked \\S1/2; fraction and %%c45 %%dpt", dxfattribs={"char_height": 2.5})
        mt2.set_location((200, 300))
    # hatch
    if ver != "R12":
        h = msp.add_hatch(color=4, dxfattribs={"layer": "HATCH"})
        h.paths.add_polyline_path([(300, 0), (400, 0), (400, 100), (300, 100)], is_closed=True)
        h.paths.add_polyline_path([(320, 20), (380, 20), (380, 80), (320, 80)], is_closed=True, flags=ezdxf.const.BOUNDARY_PATH_OUTERMOST)
        h2 = msp.add_hatch(color=2, dxfattribs={"layer": "HATCH"})
        h2.set_pattern_fill("ANSI31", scale=2.0, angle=45)
        h2.paths.add_polyline_path([(420, 0), (520, 0), (520, 100), (420, 100)], is_closed=True)
        if ver != "R2000":
            h3 = msp.add_hatch(dxfattribs={"layer": "HATCH"})
            h3.set_gradient((255, 0, 0), (0, 0, 255), rotation=30)
            ep = h3.paths.add_edge_path()
            ep.add_arc((580, 50), 40, 0, 360)
    # blocks
    blk = doc.blocks.new("DOOR")
    blk.add_line((0, 0), (10, 0))
    blk.add_arc((0, 0), 10, 0, 90)
    if ver != "R12":
        blk.add_attdef("TAG", (0, -3), dxfattribs={"height": 2, "prompt": "Door tag"})
    nested = doc.blocks.new("ROOM")
    nested.add_blockref("DOOR", (5, 5))
    nested.add_lwpolyline([(0, 0), (40, 0), (40, 30), (0, 30)], close=True)
    for k in range(3):
        r = msp.add_blockref("ROOM", (600 + k * 50, 200), dxfattribs={"rotation": 30 * k, "xscale": 1 + 0.2 * k, "yscale": 1})
    d = msp.add_blockref("DOOR", (700, 300))
    if ver != "R12":
        d.add_auto_attribs({"TAG": "D-101"})
    msp.add_blockref("DOOR", (750, 300), dxfattribs={"column_count": 3, "row_count": 2, "column_spacing": 20, "row_spacing": 20}) if False else None
    # dimensions
    dim = msp.add_linear_dim(base=(0, -20), p1=(0, 0), p2=(100, 0), dxfattribs={"layer": "DIMS"})
    dim.render()
    msp.add_aligned_dim(p1=(0, 0), p2=(100, 100), distance=10, dxfattribs={"layer": "DIMS"}).render()
    msp.add_radius_dim(center=(50, 50), radius=20, angle=45, dxfattribs={"layer": "DIMS"}).render()
    msp.add_diameter_dim(center=(50, 50), radius=20, angle=100, dxfattribs={"layer": "DIMS"}).render()
    msp.add_angular_dim_cra(center=(0, 0), radius=15, start_angle=0, end_angle=60, distance=20).render()
    if ver != "R12":
        msp.add_leader([(0, 0), (20, 20), (40, 20)], dxfattribs={"layer": "DIMS"})
        msp.add_arc_dim_cra(center=(0, 0), radius=40, start_angle=10, end_angle=80, distance=5).render()
        # extended data
        line = msp.add_line((0, 0), (1, 1))
        doc.appids.add("NODALIA_TEST")
        line.set_xdata("NODALIA_TEST", [(1000, "hello"), (1040, 1.5), (1070, 7)])
        # layout with viewport
        lay = doc.layouts.new("Sheet A")
        lay.page_setup(size=(420, 297), margins=(10, 10, 10, 10), units="mm")
        lay.add_viewport(center=(210, 148), size=(380, 250), view_center_point=(100, 100), view_height=250)
        lay.add_text("Sheet A", height=5).set_placement((10, 10))
    # linetype
    if ver != "R12":
        doc.linetypes.add("CENTERX", pattern=[10.0, 6.0, -2.0, 0.5, -2.0], description="Center x")
        msp.add_line((0, -50), (200, -50), dxfattribs={"linetype": "CENTERX", "ltscale": 2})
    # true color + transparency
    c = msp.add_circle((300, 300), 15)
    if ver not in ("R12", "R2000"):
        c.rgb = (12, 200, 99)
        c.transparency = 0.4
    doc.header["$LTSCALE"] = 1.5
    doc.header["$DIMSCALE"] = 2.0
    return doc

for ver in ["R2000", "R2004", "R2007", "R2010", "R2013", "R2018"]:
    doc = build(ver)
    doc.saveas(f"{out}/ezdxf-rich-{ver}.dxf")
    if ver in ("R2000", "R2018"):
        doc.write_binary if False else None
print("ok")
