"""REDLINE — high-resolution equipment illustration renderer (Blender 5.2 LTS, headless).

Reuses the original procedural models in render-units.py (no external assets) and renders
large transparent-background hero renders for the military equipment designer.
"""
import argparse
import importlib.util
import math
import os
import sys
import time
from pathlib import Path

import bpy
from mathutils import Vector

HERE = Path(__file__).resolve().parent
UNITS_PY = HERE / "render-units.py"

spec = importlib.util.spec_from_file_location("redline_units", UNITS_PY)
units = importlib.util.module_from_spec(spec)
spec.loader.exec_module(units)

# key, direction index, directions count, elevation degrees
TYPES = [
    ("mbt", 4, 16, 24.0),
    ("ifv", 4, 16, 24.0),
    ("spg", 4, 16, 24.0),
    ("mlrs", 4, 16, 24.0),
    ("sam", 4, 16, 24.0),
    ("truck", 4, 16, 24.0),
    ("fighter", 2, 8, 26.0),
    ("heli", 2, 8, 24.0),
    ("frigate", 2, 8, 22.0),
    ("carrier", 2, 8, 22.0),
    ("submarine", 2, 8, 20.0),
    ("rifle", 4, 16, 32.0),
]


def build_rifle():
    """Small-arms depot still life: stacked supply crates and two service rifles."""
    m = units.MATS
    units.add_contact_shadow(length=118.0, width=74.0, strength=0.34)

    def crate(name, loc, size, mat, lid_mat):
        x, y, z = loc
        w, d, h = size
        units.box(f"{name}_body", (x, y, z), (w, d, h), mat, bevel=1.2, seg=2)
        units.box(f"{name}_lid", (x, y, z + h * 0.5 + 1.8), (w + 2.0, d + 2.0, 4.2), lid_mat, bevel=0.7)
        for sx in (-1, 1):
            for sy in (-1, 1):
                units.box(f"{name}_corner", (x + sx * (w * 0.5 - 1.2), y + sy * (d * 0.5 - 1.2), z), (4.6, 4.6, h + 0.6), m["olive_dark"], bevel=0.5)
            units.box(f"{name}_strap", (x + sx * w * 0.26, y, z + h * 0.5 + 4.15), (2.8, d + 2.2, 1.0), m["graphite_dark"], bevel=0.18)
        units.box(f"{name}_latch", (x, y - d * 0.5 - 1.3, z + 1.5), (9.0, 2.2, 6.0), m["steel_dark"], bevel=0.35)

    crate("crate_lower", (0, -12, 17), (64, 72, 34), m["camo_green"], m["olive_dark"])
    crate("crate_upper", (14, 12, 50), (42, 46, 24), m["camo_tan"], m["olive_dark"])
    units.box("ammo_can", (-2, -40, 42.5), (20, 11, 11), m["olive"], bevel=0.7)
    units.box("ammo_can_lid", (-2, -40, 48.4), (21, 12, 1.6), m["olive_dark"], bevel=0.3)
    units.box("ammo_can_handle", (-2, -40, 50.2), (10, 2.0, 1.4), m["graphite_dark"], bevel=0.25)

    def rifle(name, loc, yaw, roll=0.0):
        with units._Group(name, loc=loc, rot=(0.0, roll, yaw)):
            gd, gm, brl, stl = m["graphite_dark"], m["gunmetal"], m["barrel"], m["steel_dark"]
            # receiver, handguard, rail and optics
            units.box("receiver", (0, 0, 2.0), (4.4, 25.0, 5.4), gm, bevel=0.55)
            units.box("handguard", (0, 18.0, 2.4), (3.8, 17.0, 4.4), gd, bevel=0.5)
            units.box("top_rail", (0, 4.0, 5.2), (2.2, 29.0, 0.8), gd, bevel=0.18)
            units.cyl("barrel", (0, 37.5, 2.4), 0.95, 26.0, brl, axis="Y", verts=12, bevel=0.12)
            units.cyl("muzzle", (0, 51.0, 2.4), 1.35, 5.0, stl, axis="Y", verts=12, bevel=0.2)
            units.box("stock", (0, -21.5, 1.1), (3.8, 18.0, 6.6), m["olive_dark"], bevel=0.7)
            units.box("stock_pad", (0, -30.8, 1.1), (4.2, 1.8, 7.0), m["rubber"], bevel=0.35)
            units.box("grip", (0, -7.5, -4.0), (3.2, 5.0, 8.5), gd, rot=(math.radians(-18), 0, 0), bevel=0.45)
            units.box("magazine", (0, 4.0, -5.0), (3.2, 6.6, 10.0), gd, rot=(math.radians(12), 0, 0), bevel=0.4)
            units.box("trigger_guard", (0, -2.5, -2.5), (1.4, 7.0, 1.0), gd, bevel=0.15)
            units.cyl("optic_tube", (0, 2.0, 7.2), 1.6, 13.0, gm, axis="Y", verts=14, bevel=0.25)
            units.cyl("optic_front", (0, 10.2, 7.2), 2.0, 2.4, stl, axis="Y", verts=14, bevel=0.25)
            units.box("optic_mount", (0, 2.0, 5.9), (1.8, 8.0, 2.2), gd, bevel=0.2)
            units.cyl("foregrip", (0, 18.0, -1.4), 1.1, 7.0, gd, axis="Z", verts=12, bevel=0.2)

    rifle("rifle_left", (-20.0, -14.0, 42.0), math.radians(8.0))
    rifle("rifle_top", (14.0, 10.0, 66.0), math.radians(-6.0))


units.BUILDERS["rifle"] = build_rifle


def parse_args():
    argv = sys.argv
    if "--" in argv:
        argv = argv[argv.index("--") + 1:]
    else:
        argv = []
    ap = argparse.ArgumentParser(description="Render REDLINE equipment hero illustrations")
    ap.add_argument("--out", default=str(HERE / ".." / ".." / ".." / "art" / "military" / "renders"))
    ap.add_argument("--only", default="")
    ap.add_argument("--samples", type=int, default=32)
    ap.add_argument("--width", type=int, default=1280)
    ap.add_argument("--height", type=int, default=720)
    return ap.parse_args(argv)


def frame_hero(cam, el, bounds, aspect, margin_px_ratio=0.07, dist=420.0):
    sx_min, sx_max, sy_min, sy_max = bounds
    span_x = sx_max - sx_min
    span_y = sy_max - sy_min
    fit = 1.0 - 2.0 * margin_px_ratio
    ortho = max(span_x / fit, (span_y * aspect) / fit)
    cx = (sx_min + sx_max) * 0.5
    cv = (sy_min + sy_max) * 0.5
    up = Vector((0.0, math.sin(el), math.cos(el)))
    right = Vector((1.0, 0.0, 0.0))
    look = Vector((0.0, math.cos(el), -math.sin(el)))
    target = right * cx + up * cv
    cam.location = target - look * dist
    cam.data.ortho_scale = ortho
    cam.data.clip_start = 1.0
    cam.data.clip_end = 2000.0


def render_one(key, dir_idx, dirs, elevation, args):
    t0 = time.time()
    sc = units.reset_scene()
    units.build_materials()
    cam, _ = units.setup_camera_and_lights(sc, samples=args.samples)
    el = math.radians(elevation)
    cam.rotation_euler = (math.radians(90.0) - el, 0.0, 0.0)
    sc.render.resolution_x = args.width
    sc.render.resolution_y = args.height
    sc.render.resolution_percentage = 100
    units.BUILDERS[key]()
    bpy.context.view_layer.update()
    bounds = units.compute_union_bounds(sc, cam, el, dirs)
    units.ROOT.rotation_euler = (0.0, 0.0, -2.0 * math.pi * dir_idx / dirs)
    bpy.context.view_layer.update()
    frame_hero(cam, el, bounds, args.width / args.height)
    sc.render.filepath = os.path.join(args.out, f"{key}.png")
    bpy.ops.render.render(write_still=True)
    print(f"[equipment] {key}: rendered {args.width}x{args.height} in {time.time() - t0:.1f}s", flush=True)


def main():
    args = parse_args()
    os.makedirs(args.out, exist_ok=True)
    wanted = {s.strip() for s in args.only.split(",") if s.strip()}
    for key, dir_idx, dirs, elevation in TYPES:
        if wanted and key not in wanted:
            continue
        render_one(key, dir_idx, dirs, elevation, args)


if __name__ == "__main__":
    main()
