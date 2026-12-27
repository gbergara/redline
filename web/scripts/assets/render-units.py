#!/usr/bin/env python3
"""REDLINE — procedural military unit miniature renderer (Blender 5.2 LTS, headless).

Renders every heading of every unit type as a 160x160 RGBA PNG using Eevee.
All geometry and materials are original and generated procedurally in this file;
no external models, textures, fonts or images are loaded. Licence: project-owned / CC0.

Usage (from the repository root):
  /opt/homebrew/bin/blender -b --factory-startup \
      --python web/scripts/assets/render-units.py -- \
      --out /path/to/scratch/renders [--only mbt,sam] [--dirs 0,4,8,12] [--samples 32]

Conventions:
  * local +Y is the nose / bow, +X is starboard / right, +Z is up.
  * heading 0 = nose pointing straight up (north) on screen; headings advance clockwise:
    root.rotation_euler.z = -2*pi*k/dirs.
  * 1 Blender unit is authored as roughly 1 sprite pixel; each type is auto-fitted to a
    fixed maximum extent (130 px for vehicles / aircraft, 144 px for ships) and centered
    on the union bounding box over all headings, with the camera and lights fixed.
"""

import argparse
import math
import os
import sys
import time

import bmesh
import bpy
from mathutils import Vector

# ---------------------------------------------------------------------------
# Global scene state
# ---------------------------------------------------------------------------
ROOT = None
PARENT = None
TEX_REF = None
MATS = {}
H = math.pi * 0.5
ROTOR_DISC = False   # rotor blur is conveyed by four semi-transparent blades (cleaner at 160 px)

TYPE_SPECS = [
    # key, dirs, label, fit margin (px each side), vertical screen nudge (px)
    ("mbt",       16, "Main Battle Tank",              15.0, 0.0),
    ("ifv",       16, "Infantry Fighting Vehicle",     15.0, 0.0),
    ("spg",       16, "Self-Propelled Howitzer",       15.0, 0.0),
    ("mlrs",      16, "Rocket Artillery Truck",        15.0, 0.0),
    ("sam",       16, "Mobile Air-Defence System",     15.0, 0.0),
    ("truck",     16, "Military Logistics Truck",      15.0, 0.0),
    ("fighter",    8, "Multirole Fighter",             14.0, 0.0),
    ("heli",       8, "Attack Helicopter",             15.0, 0.0),
    ("frigate",    8, "Guided-Missile Frigate",         8.0, 0.0),
    ("carrier",    8, "Aircraft Carrier",               8.0, 0.0),
    ("submarine",  8, "Attack Submarine",               8.0, 0.0),
]


# ---------------------------------------------------------------------------
# Colour / material helpers
# ---------------------------------------------------------------------------
def _lin(c):
    c = c / 255.0
    return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4


def rgb(hexstr, a=1.0):
    h = hexstr.lstrip("#")
    return (_lin(int(h[0:2], 16)), _lin(int(h[2:4], 16)), _lin(int(h[4:6], 16)), a)


def reset_scene():
    global ROOT, TEX_REF, MATS, PARENT
    bpy.ops.wm.read_factory_settings(use_empty=True)
    MATS = {}
    sc = bpy.context.scene
    ROOT = bpy.data.objects.new("ROOT", None)
    sc.collection.objects.link(ROOT)
    PARENT = ROOT
    TEX_REF = ROOT
    return sc


class _Group:
    """Temporarily parent subsequently-created parts to a transformed empty."""
    def __init__(self, name, loc=(0, 0, 0), rot=(0, 0, 0)):
        self.empty = bpy.data.objects.new(name, None)
        bpy.context.scene.collection.objects.link(self.empty)
        self.empty.parent = PARENT
        self.empty.location = loc
        self.empty.rotation_euler = rot
        self.prev = None

    def __enter__(self):
        global PARENT
        self.prev = PARENT
        PARENT = self.empty
        return self.empty

    def __exit__(self, *exc):
        global PARENT
        PARENT = self.prev
        return False


def _new_mat(name):
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    nt = mat.node_tree
    for n in list(nt.nodes):
        if n.type not in {"BSDF_PRINCIPLED", "OUTPUT_MATERIAL"}:
            nt.nodes.remove(n)
    return mat, nt, nt.nodes.get("Principled BSDF")


def flat_mat(name, color, metallic=0.0, rough=0.55, coat=0.0, emit=None, emit_strength=0.0,
             alpha=1.0, spec=0.5):
    if name in MATS:
        return MATS[name]
    mat, nt, bs = _new_mat(name)
    bs.inputs["Base Color"].default_value = rgb(color) if isinstance(color, str) else color
    bs.inputs["Metallic"].default_value = metallic
    bs.inputs["Roughness"].default_value = rough
    bs.inputs["Coat Weight"].default_value = coat
    bs.inputs["Specular IOR Level"].default_value = spec
    if emit is not None:
        bs.inputs["Emission Color"].default_value = rgb(emit) if isinstance(emit, str) else emit
        bs.inputs["Emission Strength"].default_value = emit_strength
    if alpha < 1.0:
        bs.inputs["Alpha"].default_value = alpha
        mat.surface_render_method = "BLENDED"
        mat.use_transparent_shadow = False
    MATS[name] = mat
    return mat


def camo_mat(name, colors, stops, scale=0.03, detail=1.2, distortion=0.45, rough=0.6,
             metallic=0.08, coat=0.0, noise_rough=0.55, second_scale=None):
    """Object-space procedural camouflage bound to TEX_REF (the turntable root), so the
    pattern stays locked to the model while it rotates and is shared across parts."""
    if name in MATS:
        return MATS[name]
    mat, nt, bs = _new_mat(name)
    tc = nt.nodes.new("ShaderNodeTexCoord")
    tc.object = TEX_REF
    noise = nt.nodes.new("ShaderNodeTexNoise")
    noise.noise_dimensions = "3D"
    noise.inputs["Scale"].default_value = scale
    noise.inputs["Detail"].default_value = detail
    noise.inputs["Roughness"].default_value = noise_rough
    noise.inputs["Distortion"].default_value = distortion
    nt.links.new(tc.outputs["Object"], noise.inputs["Vector"])
    ramp = nt.nodes.new("ShaderNodeValToRGB")
    cr = ramp.color_ramp
    cr.interpolation = "CONSTANT"
    while len(cr.elements) < len(colors):
        cr.elements.new(0.5)
    while len(cr.elements) > len(colors):
        cr.elements.remove(cr.elements[-1])
    for el, col, stop in zip(cr.elements, colors, stops):
        el.position = stop
        el.color = rgb(col)
    nt.links.new(noise.outputs["Fac"], ramp.inputs["Fac"])
    nt.links.new(ramp.outputs["Color"], bs.inputs["Base Color"])
    bs.inputs["Roughness"].default_value = rough
    bs.inputs["Metallic"].default_value = metallic
    bs.inputs["Coat Weight"].default_value = coat
    # subtle roughness break-up so highlights are not uniform plastic
    if second_scale:
        n2 = nt.nodes.new("ShaderNodeTexNoise")
        n2.inputs["Scale"].default_value = second_scale
        n2.inputs["Detail"].default_value = 3.0
        nt.links.new(tc.outputs["Object"], n2.inputs["Vector"])
        mr = nt.nodes.new("ShaderNodeMapRange")
        mr.inputs["From Min"].default_value = 0.25
        mr.inputs["From Max"].default_value = 0.75
        mr.inputs["To Min"].default_value = max(0.05, rough - 0.12)
        mr.inputs["To Max"].default_value = min(1.0, rough + 0.12)
        nt.links.new(n2.outputs["Fac"], mr.inputs["Value"])
        nt.links.new(mr.outputs["Result"], bs.inputs["Roughness"])
    MATS[name] = mat
    return mat


def build_materials():
    """Cohesive modern-military palette shared by all units."""
    flat_mat("olive", "#59623f", rough=0.62, metallic=0.06)
    flat_mat("olive_dark", "#3a432c", rough=0.66, metallic=0.06)
    flat_mat("olive_light", "#7a825b", rough=0.58, metallic=0.06)
    flat_mat("tan", "#a3916a", rough=0.64, metallic=0.04)
    flat_mat("tan_dark", "#7c6c4d", rough=0.66, metallic=0.04)
    flat_mat("graphite", "#30373b", rough=0.52, metallic=0.34)
    flat_mat("graphite_dark", "#1f2427", rough=0.48, metallic=0.42)
    flat_mat("dark_grey", "#3d4448", rough=0.58, metallic=0.2)
    flat_mat("steel", "#8d989c", rough=0.34, metallic=0.82)
    flat_mat("steel_dark", "#596367", rough=0.4, metallic=0.75)
    flat_mat("gunmetal", "#272c30", rough=0.36, metallic=0.72)
    flat_mat("barrel", "#3a4145", rough=0.4, metallic=0.65)
    flat_mat("rubber", "#131516", rough=0.86, metallic=0.0)
    flat_mat("roadwheel", "#414a36", rough=0.6, metallic=0.18)
    flat_mat("track", "#252a2d", rough=0.66, metallic=0.4)
    flat_mat("track_wear", "#646c6e", rough=0.42, metallic=0.68)
    flat_mat("radar_face", "#83918b", rough=0.36, metallic=0.38)
    flat_mat("radar_face_dark", "#4d5b5a", rough=0.4, metallic=0.36)
    flat_mat("glass", "#0a2d36", rough=0.07, metallic=0.42, coat=1.0)
    flat_mat("glass_light", "#1d4b56", rough=0.05, metallic=0.5, coat=1.0)
    flat_mat("lamp", "#ffc35a", rough=0.25, emit="#ffb347", emit_strength=5.5)
    flat_mat("lamp_white", "#fff1cf", rough=0.2, emit="#ffe6b0", emit_strength=3.5)
    flat_mat("lamp_red", "#c93424", rough=0.3, emit="#e0391f", emit_strength=1.8)
    flat_mat("lamp_blue", "#7fb6c9", rough=0.2, emit="#8fd3ea", emit_strength=1.6)
    flat_mat("navy_hull", "#5b6b72", rough=0.56, metallic=0.16)
    flat_mat("navy_dark", "#3c4a51", rough=0.58, metallic=0.18)
    flat_mat("navy_light", "#94a4ab", rough=0.54, metallic=0.12)
    flat_mat("deck", "#414b50", rough=0.72, metallic=0.1)
    flat_mat("deck_light", "#5c696e", rough=0.7, metallic=0.1)
    flat_mat("deck_line", "#c9cab8", rough=0.75, metallic=0.0)
    flat_mat("canvas", "#8a7e5c", rough=0.86, metallic=0.0)
    flat_mat("canvas_dark", "#665d45", rough=0.88, metallic=0.0)
    flat_mat("bronze", "#8c6f3e", rough=0.36, metallic=0.8)
    flat_mat("missile", "#c9cdc7", rough=0.45, metallic=0.2)
    flat_mat("missile_red", "#9c3c2c", rough=0.5, metallic=0.1)
    flat_mat("sub_hull", "#3d4d55", rough=0.46, metallic=0.32)
    flat_mat("sub_light", "#687e88", rough=0.42, metallic=0.34)
    flat_mat("sub_dark", "#222a2f", rough=0.55, metallic=0.3)
    flat_mat("afterburner", "#ff9a45", rough=0.4, emit="#ff7a2a", emit_strength=4.5)
    flat_mat("jet_light", "#aab5b7", rough=0.5, metallic=0.18)
    flat_mat("jet_dark", "#667277", rough=0.48, metallic=0.25)
    flat_mat("jet_sun", "#c7ae55", rough=0.5, metallic=0.12)
    flat_mat("deck_vehicle", "#c9a43c", rough=0.6, metallic=0.05)
    flat_mat("deck_strip", "#22272a", rough=0.82, metallic=0.0)
    flat_mat("blade", "#1a2023", rough=0.42, metallic=0.3)
    flat_mat("rotor_blade", "#273034", rough=0.44, metallic=0.28, alpha=0.74)
    flat_mat("rotor_blade_dark", "#1e2528", rough=0.44, metallic=0.28, alpha=0.86)
    flat_mat("blade_tip", "#909791", rough=0.55, metallic=0.1)
    # rotor_disc is built separately as a radial-gradient alpha material (rotor blur)
    flat_mat("white", "#d7d9d2", rough=0.5, metallic=0.0)
    flat_mat("orange", "#d8792e", rough=0.6, metallic=0.0)

    camo_mat("camo_green", ["#333d28", "#55603d", "#69724c", "#9b8a63"],
             [0.36, 0.45, 0.55, 0.615], scale=0.030, detail=1.4, distortion=0.55,
             rough=0.58, second_scale=0.22)
    camo_mat("camo_tan", ["#76684b", "#9e8c65", "#b3a17a", "#586040"],
             [0.38, 0.46, 0.56, 0.62], scale=0.029, detail=1.3, distortion=0.5,
             rough=0.6, second_scale=0.22)
    camo_mat("camo_air", ["#364045", "#4e5b62", "#67747b", "#596149"],
             [0.38, 0.46, 0.55, 0.63], scale=0.032, detail=1.0, distortion=0.3,
             rough=0.42, metallic=0.28, second_scale=0.15)
    camo_mat("camo_helo", ["#333d2a", "#515c3c", "#68724a", "#94855f"],
             [0.38, 0.46, 0.56, 0.62], scale=0.036, detail=1.2, distortion=0.45,
             rough=0.5, metallic=0.16, second_scale=0.2)
    camo_mat("hull_navy", ["#4a5a61", "#5b6c73", "#6c7d84", "#82949b"],
             [0.36, 0.47, 0.57, 0.64], scale=0.018, detail=1.0, distortion=0.2,
             rough=0.56, metallic=0.18, second_scale=0.12)
    camo_mat("hull_sub", ["#33434b", "#41545d", "#516670", "#657b85"],
             [0.37, 0.46, 0.55, 0.63], scale=0.022, detail=0.8, distortion=0.2,
             rough=0.44, metallic=0.34, second_scale=0.14)
    camo_mat("camo_canvas", ["#5f573f", "#7e7353", "#958863", "#a99b73"],
             [0.37, 0.46, 0.56, 0.63], scale=0.07, detail=1.0, distortion=0.25,
             rough=0.86, metallic=0.0, second_scale=0.3)

    # Rotor blur disc: mostly clear in the middle, denser choppy ring toward the blade tips
    mat, nt, bs = _new_mat("rotor_disc")
    bs.inputs["Base Color"].default_value = (0.012, 0.015, 0.018, 1.0)
    bs.inputs["Roughness"].default_value = 1.0
    bs.inputs["Specular IOR Level"].default_value = 0.0
    bs.inputs["Metallic"].default_value = 0.0
    mat.surface_render_method = "BLENDED"
    mat.use_transparent_shadow = False
    tc = nt.nodes.new("ShaderNodeTexCoord")
    sub = nt.nodes.new("ShaderNodeVectorMath"); sub.operation = "SUBTRACT"
    sub.inputs[1].default_value = (0.5, 0.5, 0.0)
    ln = nt.nodes.new("ShaderNodeVectorMath"); ln.operation = "LENGTH"
    nt.links.new(tc.outputs["Generated"], sub.inputs[0])
    nt.links.new(sub.outputs["Vector"], ln.inputs[0])
    ramp = nt.nodes.new("ShaderNodeValToRGB")
    ramp.color_ramp.interpolation = "EASE"
    stops = [(0.08, 0.012), (0.32, 0.026), (0.45, 0.058), (0.50, 0.105)]
    els = ramp.color_ramp.elements
    while len(els) < len(stops):
        els.new(0.5)
    for el, (p, a) in zip(els, stops):
        el.position = p
        el.color = (a, a, a, 1.0)
    nt.links.new(ln.outputs["Value"], ramp.inputs["Fac"])
    nt.links.new(ramp.outputs["Color"], bs.inputs["Alpha"])
    MATS["rotor_disc"] = mat


# ---------------------------------------------------------------------------
# Mesh construction helpers
# ---------------------------------------------------------------------------
def _finish(obj, mat, bevel, seg, smooth, quat=None):
    if mat is not None:
        obj.data.materials.append(mat)
    if quat is not None:
        obj.rotation_mode = "QUATERNION"
        obj.rotation_quaternion = quat
    if smooth:
        for p in obj.data.polygons:
            p.use_smooth = True
    if bevel and bevel > 0:
        mod = obj.modifiers.new("Bevel", "BEVEL")
        mod.width = bevel
        mod.segments = seg
        mod.limit_method = "ANGLE"
        mod.angle_limit = math.radians(32.0)
        mod.use_clamp_overlap = True
        mod.harden_normals = True
        if smooth:
            wn = obj.modifiers.new("WN", "WEIGHTED_NORMAL")
            wn.keep_sharp = True
            wn.weight = 50
    elif smooth:
        # keep gentle curved surfaces smooth but preserve hard cap rims
        mod = obj.modifiers.new("Bevel", "BEVEL")
        mod.width = 0.12
        mod.segments = 1
        mod.limit_method = "ANGLE"
        mod.angle_limit = math.radians(50.0)
        mod.harden_normals = True
        wn = obj.modifiers.new("WN", "WEIGHTED_NORMAL")
        wn.keep_sharp = True
        wn.weight = 50
    return obj


def _mk(name, verts, faces, mat, loc=(0, 0, 0), rot=(0, 0, 0), bevel=0.0, seg=2, smooth=True,
        quat=None):
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(verts, [], faces)
    mesh.update()
    bm = bmesh.new()
    bm.from_mesh(mesh)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.to_mesh(mesh)
    bm.free()
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.scene.collection.objects.link(obj)
    obj.parent = PARENT if PARENT is not None else ROOT
    obj.location = loc
    obj.rotation_euler = rot
    _finish(obj, mat, bevel, seg, smooth, quat)
    return obj


_BOX_V = [(-1, -1, -1), (1, -1, -1), (1, 1, -1), (-1, 1, -1),
          (-1, -1, 1), (1, -1, 1), (1, 1, 1), (-1, 1, 1)]
_BOX_F = [(0, 3, 2, 1), (4, 5, 6, 7), (0, 1, 5, 4), (1, 2, 6, 5), (2, 3, 7, 6), (3, 0, 4, 7)]


def box(name, loc, size, mat, rot=(0, 0, 0), bevel=0.5, seg=2, smooth=True):
    sx, sy, sz = size[0] * 0.5, size[1] * 0.5, size[2] * 0.5
    verts = [(x * sx, y * sy, z * sz) for x, y, z in _BOX_V]
    return _mk(name, verts, _BOX_F, mat, loc=loc, rot=rot, bevel=bevel, seg=seg, smooth=smooth)


def cyl(name, loc, r, depth, mat, axis="Z", rot=None, verts=20, bevel=0.25, seg=1, r2=None,
        smooth=True):
    rr2 = r if r2 is None else r2
    vs, fs = [], []
    for i in range(verts):
        a = 2 * math.pi * i / verts
        c, s = math.cos(a), math.sin(a)
        vs.append((r * c, r * s, -depth * 0.5))
        vs.append((rr2 * c, rr2 * s, depth * 0.5))
    for i in range(verts):
        j = (i + 1) % verts
        fs.append((2 * i, 2 * j, 2 * j + 1, 2 * i + 1))
    fs.append(tuple(2 * i + 1 for i in range(verts)))
    fs.append(tuple(2 * i for i in reversed(range(verts))))
    if rot is None:
        rot = (0, 0, 0) if axis == "Z" else ((H, 0, 0) if axis == "Y" else (0, H, 0))
    return _mk(name, vs, fs, mat, loc=loc, rot=rot, bevel=bevel, seg=seg, smooth=smooth)


def cyl_between(name, p1, p2, r, mat, verts=14, bevel=0.15, seg=1, r2=None):
    p1, p2 = Vector(p1), Vector(p2)
    d = p2 - p1
    mid = (p1 + p2) * 0.5
    return _cyl_quat(name, mid, r, d.length, mat, d, verts, bevel, seg, r2)


def _cyl_quat(name, loc, r, depth, mat, direction, verts=14, bevel=0.15, seg=1, r2=None):
    rr2 = r if r2 is None else r2
    vs, fs = [], []
    for i in range(verts):
        a = 2 * math.pi * i / verts
        c, s = math.cos(a), math.sin(a)
        vs.append((r * c, r * s, -depth * 0.5))
        vs.append((rr2 * c, rr2 * s, depth * 0.5))
    for i in range(verts):
        j = (i + 1) % verts
        fs.append((2 * i, 2 * j, 2 * j + 1, 2 * i + 1))
    fs.append(tuple(2 * i + 1 for i in range(verts)))
    fs.append(tuple(2 * i for i in reversed(range(verts))))
    quat = Vector(direction).normalized().to_track_quat("Z", "Y")
    return _mk(name, vs, fs, mat, loc=loc, bevel=bevel, seg=seg, smooth=True, quat=quat)


def sphere(name, loc, r, mat, scale=(1, 1, 1), rot=(0, 0, 0), segs=20, rings=12):
    vs, fs = [], []
    # poles + rings
    vs.append((0, 0, -r))
    for j in range(1, rings):
        phi = -H + math.pi * j / rings
        rz, rr = r * math.sin(phi), r * math.cos(phi)
        for i in range(segs):
            a = 2 * math.pi * i / segs
            vs.append((rr * math.cos(a), rr * math.sin(a), rz))
    vs.append((0, 0, r))
    top = len(vs) - 1
    for i in range(segs):
        fs.append((0, 1 + (i + 1) % segs, 1 + i))
    for j in range(rings - 2):
        a0 = 1 + j * segs
        a1 = a0 + segs
        for i in range(segs):
            k = (i + 1) % segs
            fs.append((a0 + i, a0 + k, a1 + k, a1 + i))
    a0 = 1 + (rings - 2) * segs
    for i in range(segs):
        fs.append((a0 + i, a0 + (i + 1) % segs, top))
    obj = _mk(name, vs, fs, mat, loc=loc, rot=rot, bevel=0.0, smooth=True)
    obj.scale = scale
    return obj


def prism_yz(name, pts, width, mat, loc=(0, 0, 0), rot=(0, 0, 0), bevel=0.5, seg=2):
    """Extrude a side-profile polygon (y, z) along local X by width."""
    n = len(pts)
    hw = width * 0.5
    verts = [(-hw, y, z) for y, z in pts] + [(hw, y, z) for y, z in pts]
    faces = [tuple(reversed(range(n))), tuple(range(n, 2 * n))]
    for i in range(n):
        j = (i + 1) % n
        faces.append((i, j, n + j, n + i))
    return _mk(name, verts, faces, mat, loc=loc, rot=rot, bevel=bevel, seg=seg, smooth=True)


def prism_xz(name, pts, depth, mat, loc=(0, 0, 0), rot=(0, 0, 0), bevel=0.5, seg=2):
    """Extrude a front-profile polygon (x, z) along local Y by depth."""
    n = len(pts)
    hd = depth * 0.5
    verts = [(x, -hd, z) for x, z in pts] + [(x, hd, z) for x, z in pts]
    faces = [tuple(reversed(range(n))), tuple(range(n, 2 * n))]
    for i in range(n):
        j = (i + 1) % n
        faces.append((i, j, n + j, n + i))
    return _mk(name, verts, faces, mat, loc=loc, rot=rot, bevel=bevel, seg=seg, smooth=True)


def prism_xy(name, pts, thickness, mat, loc=(0, 0, 0), rot=(0, 0, 0), bevel=0.4, seg=2):
    return plate_xy(name, pts, loc, thickness, mat, rot=rot, bevel=bevel, seg=seg)


def plate_xy(name, pts, loc, thickness, mat, rot=(0, 0, 0), bevel=0.4, seg=2, thick_fn=None, z_fn=None):
    """Flat polygon in XY extruded in Z; thickness and centre height may be callables."""
    n = len(pts)
    if callable(thickness):
        thick_fn = thickness
    else:
        base = thickness * 0.5
        thick_fn = lambda x, y: base
    if z_fn is None:
        z_fn = lambda x, y: 0.0
    verts = []
    for x, y in pts:
        t = thick_fn(x, y)
        z = z_fn(x, y)
        verts.append((x, y, z + t))
        verts.append((x, y, z - t))
    faces = []
    for i in range(n):
        j = (i + 1) % n
        faces.append((2 * i, 2 * j, 2 * j + 1, 2 * i + 1))
    faces.append(tuple(2 * i + 1 for i in range(n)))
    faces.append(tuple(2 * i for i in reversed(range(n))))
    return _mk(name, verts, faces, mat, loc=loc, rot=rot, bevel=bevel, seg=seg, smooth=True)


def loft_rings(name, rings, mat, bevel=0.5, seg=2, loc=(0, 0, 0), rot=(0, 0, 0)):
    """Loft closed rings of equal vertex count (list of list of (x,y,z))."""
    n = len(rings[0])
    verts = [p for ring in rings for p in ring]
    faces = []
    m = len(rings)
    for s in range(m - 1):
        a, b = s * n, (s + 1) * n
        for i in range(n):
            j = (i + 1) % n
            faces.append((a + i, a + j, b + j, b + i))
    faces.append(tuple(reversed(range(n))))
    faces.append(tuple((m - 1) * n + i for i in range(n)))
    return _mk(name, verts, faces, mat, loc=loc, rot=rot, bevel=bevel, seg=seg, smooth=True)


def tube_ring(name, loc, r_out, r_in, depth, mat, axis="Y", verts=26, bevel=0.3, seg=1):
    """Hollow ring (e.g. propeller shroud / jet nozzle)."""
    vs, fs = [], []
    for i in range(verts):
        a = 2 * math.pi * i / verts
        c, s = math.cos(a), math.sin(a)
        vs.append((r_out * c, r_out * s, -depth * 0.5))
        vs.append((r_in * c, r_in * s, -depth * 0.5))
        vs.append((r_out * c, r_out * s, depth * 0.5))
        vs.append((r_in * c, r_in * s, depth * 0.5))
    for i in range(verts):
        j = (i + 1) % verts
        a, b, c, d = 4 * i, 4 * j, 4 * j + 2, 4 * i + 2
        fs.append((a, b, c, d))                       # outer wall
        fs.append((4 * i + 1, 4 * i + 3, 4 * j + 3, 4 * j + 1))  # inner wall
        fs.append((4 * i + 2, 4 * i + 3, 4 * j + 3, 4 * j + 2))  # top annulus
        fs.append((4 * i, 4 * j, 4 * j + 1, 4 * i + 1))          # bottom annulus
    rot = (0, 0, 0) if axis == "Z" else ((H, 0, 0) if axis == "Y" else (0, H, 0))
    return _mk(name, vs, fs, mat, loc=loc, rot=rot, bevel=bevel, seg=seg, smooth=True)


def canopy_hoop(y, half_w, half_h, zc, mat, r=0.17, n=7):
    """Thin arch frame over an elliptical canopy cross-section at station y."""
    pts = []
    for i in range(n):
        a = math.pi * i / (n - 1)
        pts.append((half_w * math.cos(a), y, zc + half_h * math.sin(a)))
    for i in range(n - 1):
        _cyl_quat("canopy_frame", (Vector(pts[i]) + Vector(pts[i + 1])) * 0.5, r,
                  (Vector(pts[i + 1]) - Vector(pts[i])).length, mat, Vector(pts[i + 1]) - Vector(pts[i]),
                  verts=6, bevel=0.0, seg=1)


def canopy_rail(pts, mat, r=0.17):
    for i in range(len(pts) - 1):
        _cyl_quat("canopy_rail", (Vector(pts[i]) + Vector(pts[i + 1])) * 0.5, r,
                  (Vector(pts[i + 1]) - Vector(pts[i])).length, mat, Vector(pts[i + 1]) - Vector(pts[i]),
                  verts=6, bevel=0.0, seg=1)


def loft_rect(name, sections, mat, loc=(0, 0, 0), rot=(0, 0, 0), bevel=0.6, seg=2, chamfer=0.86):
    """Loft along Y. sections: [(y, half_width, z_bottom, z_top), ...]; top is narrower."""
    rings = []
    for y, w, zb, zt in sections:
        rings.append([(-w, y, zb), (w, y, zb), (w * chamfer, y, zt), (-w * chamfer, y, zt)])
    verts = [p for r in rings for p in r]
    faces = []
    m = len(rings)
    for s in range(m - 1):
        a = s * 4
        b = (s + 1) * 4
        for k in range(4):
            k2 = (k + 1) % 4
            faces.append((a + k, a + k2, b + k2, b + k))
    faces.append((0, 1, 2, 3))
    faces.append((4 * (m - 1), 4 * (m - 1) + 3, 4 * (m - 1) + 2, 4 * (m - 1) + 1))
    return _mk(name, verts, faces, mat, loc=loc, rot=rot, bevel=bevel, seg=seg, smooth=True)


def loft_round(name, sections, mat, n=16, loc=(0, 0, 0), rot=(0, 0, 0), smooth=True, subsurf=0):
    """Elliptical loft along Y. sections: [(y, half_w, half_h, z_center), ...]."""
    verts, faces = [], []
    for y, w, h, zc in sections:
        for i in range(n):
            a = 2 * math.pi * i / n
            verts.append((w * math.cos(a), y, zc + h * math.sin(a)))
    m = len(sections)
    for s in range(m - 1):
        a = s * n
        b = (s + 1) * n
        for i in range(n):
            j = (i + 1) % n
            faces.append((a + i, a + j, b + j, b + i))
    faces.append(tuple(range(n)))
    faces.append(tuple((m - 1) * n + i for i in reversed(range(n))))
    obj = _mk(name, verts, faces, mat, loc=loc, rot=rot, bevel=0.0, smooth=smooth)
    if subsurf:
        mod = obj.modifiers.new("Subsurf", "SUBSURF")
        mod.levels = subsurf
        mod.render_levels = subsurf
    return obj


def loft_hull(name, sections, mat_hull, mat_deck, bevel=0.35, seg=1):
    """Ship hull loft along Y. sections: [(y, wl_half, chine_half, deck_half, zb, zt), ...]."""
    rings = []
    for y, wl, wc, wd, zb, zt in sections:
        zm = zb + (zt - zb) * 0.55
        rings.append([(-wl, y, zb), (wl, y, zb), (wc, y, zm), (wd, y, zt), (-wd, y, zt), (-wc, y, zm)])
    verts = [p for r in rings for p in r]
    faces, fmat = [], []
    m = len(rings)
    for s in range(m - 1):
        a, b = s * 6, (s + 1) * 6
        # bottom
        faces.append((a + 0, a + 1, b + 1, b + 0)); fmat.append(0)
        # starboard lower + upper
        faces.append((a + 1, a + 2, b +2, b + 1)); fmat.append(0)
        faces.append((a + 2, a + 3, b + 3, b + 2)); fmat.append(0)
        # deck (top)
        faces.append((a + 3, b + 3, b + 4, a + 4)); fmat.append(1)
        # port upper + lower
        faces.append((a + 4, b + 4, b + 5, a + 5)); fmat.append(0)
        faces.append((a + 5, b + 5, b + 0, a + 0)); fmat.append(0)
    faces.append((0, 5, 4, 3, 2, 1)); fmat.append(0)
    e = (m - 1) * 6
    faces.append((e + 0, e + 1, e + 2, e + 3, e + 4, e + 5)); fmat.append(0)
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(verts, [], faces)
    mesh.update()
    bm = bmesh.new(); bm.from_mesh(mesh)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.to_mesh(mesh); bm.free()
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.scene.collection.objects.link(obj)
    obj.parent = ROOT
    mesh.materials.append(mat_hull)
    mesh.materials.append(mat_deck)
    # Recalc may reorder? polygon count preserved and order is stable in bmesh round-trip.
    for p, mi in zip(mesh.polygons, fmat):
        p.material_index = mi
        p.use_smooth = True
    mod = obj.modifiers.new("Bevel", "BEVEL")
    mod.width = bevel
    mod.segments = seg
    mod.limit_method = "ANGLE"
    mod.angle_limit = math.radians(28.0)
    mod.use_clamp_overlap = True
    mod.harden_normals = True
    wn = obj.modifiers.new("WN", "WEIGHTED_NORMAL")
    wn.keep_sharp = True
    wn.weight = 50
    return obj


# ---------------------------------------------------------------------------
# Reusable mechanical details
# ---------------------------------------------------------------------------
def add_antenna(base, height, lean_y=-2.0, lean_x=0.0, mat=None, radius=0.28, tip_mat=None):
    mat = mat or MATS["graphite_dark"]
    x, y, z = base
    p1 = (x, y, z)
    p2 = (x + lean_x, y + lean_y, z + height)
    _cyl_quat("antenna", (Vector(p1) + Vector(p2)) * 0.5, radius, (Vector(p2) - Vector(p1)).length,
              mat, Vector(p2) - Vector(p1), verts=6, bevel=0.0, seg=1)
    sphere("antenna_tip", p2, radius * 1.5, tip_mat or MATS["steel_dark"], segs=8, rings=6)


def add_hatch(center, r, mat, ring_mat=None, hinge_side=1):
    x, y, z = center
    ring_mat = ring_mat or MATS["graphite"]
    cyl("hatch_ring", (x, y, z + 0.15), r + 0.45, 0.55, ring_mat, verts=20, bevel=0.18)
    cyl("hatch", (x, y, z + 0.5), r, 0.55, mat, verts=20, bevel=0.22)
    box("hatch_hinge", (x + hinge_side * r * 0.8, y, z + 0.75), (r * 0.55, 0.9, 0.5),
        ring_mat, bevel=0.15)
    cyl("hatch_lock", (x - hinge_side * r * 0.35, y - r * 0.45, z + 0.82), 0.35, 0.3,
        MATS["steel_dark"], verts=8, bevel=0.08)


def add_headlights(half_w, y, z, x_inset=2.8, lens_r=1.05, housing=None):
    housing = housing or MATS["graphite_dark"]
    for sx in (-1, 1):
        bx = sx * (half_w - x_inset)
        box("hl_housing", (bx, y - 0.5, z), (2.8, 2.2, 2.2), housing, bevel=0.35)
        box("hl_guard", (bx, y + 0.6, z + 0.85), (3.0, 0.9, 0.45), MATS["olive_dark"], bevel=0.12)
        # lens facing +Y
        cyl("hl_lens", (bx, y + 0.75, z), lens_r, 0.6, MATS["lamp"], axis="Y", verts=14, bevel=0.2)
        cyl("hl_rim", (bx, y + 0.55, z), lens_r + 0.45, 0.35, MATS["steel_dark"], axis="Y",
            verts=14, bevel=0.12)
        # small marker lamp
        box("hl_marker", (sx * (half_w - 0.4), y + 0.2, z - 0.6), (0.8, 0.8, 0.7),
            MATS["lamp"], bevel=0.15)


def add_taillights(half_w, y, z):
    for sx in (-1, 1):
        box("tail_housing", (sx * (half_w - 2.2), y, z), (2.4, 0.9, 1.5), MATS["graphite_dark"], bevel=0.25)
        box("tail_lens", (sx * (half_w - 2.2), y - 0.5, z), (1.6, 0.5, 0.9), MATS["lamp_red"], bevel=0.15)


def add_era_row(center_x, y0, count, pitch, z, brick_size, rot=(0, 0, 0), mat=None, side=1):
    """Row of explosive-reactive-armour bricks along Y on a hull flank."""
    mat = mat or MATS["tan_dark"]
    sx, sy, sz = brick_size
    for i in range(count):
        y = y0 + i * pitch
        box("era", (center_x, y, z), (sx, sy, sz), mat, rot=rot, bevel=0.28, seg=1)


def add_era_patch_front(center, cols, rows, pitch_x, pitch_z, brick_size, slope_deg, mat=None):
    """ERA patch on a sloped glacis; slope_deg = atan2(dz, dy) of the plate."""
    mat = mat or MATS["tan_dark"]
    sx, sy, sz = brick_size
    ang = math.radians(slope_deg)
    for r in range(rows):
        for c in range(cols):
            x = center[0] + (c - (cols - 1) / 2) * pitch_x
            # step along slope (local Y) and normal
            ds = r * pitch_z
            ny, nz = -math.sin(ang), math.cos(ang)
            ty, tz = math.cos(ang), math.sin(ang)
            y = center[1] + ty * ds + ny * 0.65
            z = center[2] + tz * ds + nz * 0.65
            box("era_glacis", (x, y, z), (sx, sy, sz), mat, rot=(ang, 0, 0), bevel=0.26, seg=1)


def add_tracks(cy_rear, cy_front, outer_x, track_w, belt_r, wheel_r, road_ys, sprocket_y,
               idler_y, belt_mat, wheel_mat, hub_mat, tread_mat, fender_mat=None,
               sprocket_r=None, idler_r=None, n_tread=22):
    """Two continuous tracks with road wheels, sprocket/idler and raised tread blocks.
    Track bottom sits on z=0; belt center z = belt_r."""
    zc = belt_r
    sprocket_r = sprocket_r or belt_r * 0.8
    idler_r = idler_r or belt_r * 0.8
    R = belt_r
    # stadium outline (y,z) around belt centerline
    arc = []
    for i in range(9):
        a = -H + math.pi * i / 8
        arc.append((cy_front + R * math.cos(a), zc + R * math.sin(a)))
    for i in range(9):
        a = H + math.pi * i / 8
        arc.append((cy_rear + R * math.cos(a), zc + R * math.sin(a)))
    # remove duplicate start/end points where arcs meet straight segments
    pts = arc
    for side in (-1, 1):
        xc = side * (outer_x - track_w * 0.5)
        prism_yz("track_belt", pts, track_w, belt_mat, loc=(xc, 0, 0), bevel=0.35, seg=1)
        # road wheels protrude slightly beyond the belt side
        for i, wy in enumerate(road_ys):
            is_end = (i == 0 or i == len(road_ys) - 1)
            wr = sprocket_r if (i == 0 and abs(wy - sprocket_y) < 0.5) else (
                idler_r if (i == len(road_ys) - 1 and abs(wy - idler_y) < 0.5) else wheel_r)
            cyl("road_wheel", (xc + side * 0.25, wy, zc), wr, track_w + 0.5, wheel_mat,
                axis="X", verts=20, bevel=0.45, seg=2)
            cyl("wheel_hub", (xc + side * 0.38, wy, zc), wr * 0.52, track_w + 0.8, hub_mat,
                axis="X", verts=16, bevel=0.3, seg=1)
            cyl("wheel_cap", (xc + side * 0.5, wy, zc), wr * 0.22, track_w + 1.0, MATS["steel_dark"],
                axis="X", verts=12, bevel=0.2, seg=1)
            # bolt lugs on hub
            for k in range(4):
                a = math.pi * 0.5 * k + 0.4
                cyl("wheel_lug", (xc + side * (track_w * 0.5 + 0.38), wy + math.cos(a) * wr * 0.36,
                                  zc + math.sin(a) * wr * 0.36), 0.32, 0.3, MATS["steel"],
                    axis="X", verts=6, bevel=0.05)
        # raised tread lugs around the whole belt
        # perimeter parameter: top straight -> front arc -> bottom straight -> rear arc
        segs = [("top", cy_rear, cy_front), ("front", None, None), ("bottom", cy_front, cy_rear),
                ("rear", None, None)]
        top_n = 5
        bot_n = 5
        for i in range(top_n):
            y = cy_rear + (cy_front - cy_rear) * (i + 0.2) / top_n
            box("tread", (xc, y, zc + R + 0.28), (track_w + 0.15, (cy_front - cy_rear) / top_n * 0.62, 0.55),
                tread_mat, bevel=0.14, seg=1)
        for i in range(bot_n):
            y = cy_rear + (cy_front - cy_rear) * (i + 0.8) / bot_n
            box("tread", (xc, y, zc - R - 0.28), (track_w + 0.15, (cy_front - cy_rear) / bot_n * 0.62, 0.55),
                tread_mat, bevel=0.14, seg=1)
        for cy, a0 in ((cy_front, -H), (cy_rear, H)):
            n = 4
            for i in range(n):
                a = a0 + math.pi * (i + 0.5) / n
                rad = (math.cos(a), math.sin(a))
                yy, zz = cy + (R + 0.28) * rad[0], zc + (R + 0.28) * rad[1]
                box("tread", (xc, yy, zz), (track_w + 0.15, 1.55, 0.55), tread_mat,
                    rot=(a - H, 0, 0), bevel=0.14, seg=1)
        if fender_mat is not None:
            fw = track_w + 2.0
            y_mid = (cy_front + cy_rear) * 0.5
            flen = (cy_front - cy_rear) + 2 * R * 0.78
            box("fender", (side * (outer_x - track_w * 0.5), y_mid, zc + R + 0.5), (fw, flen, 1.15),
                fender_mat, bevel=0.35, seg=2)
            # mud flaps front and rear
            box("mudflap_f", (side * (outer_x - track_w * 0.5), cy_front + R * 0.92, zc + R * 0.62),
                (fw * 0.94, 0.8, 3.6), fender_mat, rot=(math.radians(18), 0, 0), bevel=0.25)
            box("mudflap_r", (side * (outer_x - track_w * 0.5), cy_rear - R * 0.92, zc + R * 0.62),
                (fw * 0.94, 0.8, 3.6), fender_mat, rot=(math.radians(-18), 0, 0), bevel=0.25)


def add_wheel(x, y, r, width, tire_mat=None, rim_mat=None, hub_mat=None, lugs=6, dual=False):
    """Wheel with axis along X, resting on z=0. x is the wheel-center offset (may be 0)."""
    tire_mat = tire_mat or MATS["rubber"]
    rim_mat = rim_mat or MATS["olive_dark"]
    hub_mat = hub_mat or MATS["steel_dark"]
    sign = 1 if x >= 0 else -1
    cx = x
    w = width * (1.55 if dual else 1.0)
    cyl("tire", (cx, y, r), r, w, tire_mat, axis="X", verts=22, bevel=1.15, seg=2)
    # tread band slightly inset, gives a rounded shoulder highlight
    cyl("tire_shoulder", (cx, y, r), r * 0.965, w + 0.22, MATS["rubber"], axis="X", verts=22,
        bevel=1.35, seg=2)
    outer = cx + sign * (w * 0.5 + 0.16)
    cyl("rim", (outer - sign * 0.2, y, r), r * 0.62, 0.55, rim_mat, axis="X", verts=20,
        bevel=0.2, seg=1)
    cyl("hub", (outer + sign * 0.12, y, r), r * 0.29, 0.65, hub_mat, axis="X", verts=14,
        bevel=0.18, seg=1)
    cyl("hubcap", (outer + sign * 0.42, y, r), r * 0.13, 0.3, MATS["steel"], axis="X", verts=10,
        bevel=0.1, seg=1)
    for k in range(lugs):
        a = 2 * math.pi * k / lugs + 0.35
        cyl("lug", (outer + sign * 0.22, y + math.cos(a) * r * 0.43, r + math.sin(a) * r * 0.43),
            0.34, 0.3, MATS["steel_dark"], axis="X", verts=6, bevel=0.05)
    # inner rim face for the far side when exposed
    if not dual:
        cyl("rim_in", (cx - sign * (w * 0.5 + 0.05), y, r), r * 0.56, 0.35, rim_mat, axis="X",
            verts=16, bevel=0.15)


def add_contact_shadow(length, width, strength=0.42, z=0.025):
    """Soft elliptical contact shadow rendered as a blended alpha card under ground units."""
    mat, nt, bs = _new_mat("contact_shadow")
    bs.inputs["Base Color"].default_value = (0.0, 0.0, 0.0, 1.0)
    bs.inputs["Roughness"].default_value = 1.0
    bs.inputs["Specular IOR Level"].default_value = 0.0
    mat.surface_render_method = "BLENDED"
    mat.use_transparent_shadow = False
    tc = nt.nodes.new("ShaderNodeTexCoord")
    sub = nt.nodes.new("ShaderNodeVectorMath"); sub.operation = "SUBTRACT"
    sub.inputs[1].default_value = (0.5, 0.5, 0.0)
    ln = nt.nodes.new("ShaderNodeVectorMath"); ln.operation = "LENGTH"
    nt.links.new(tc.outputs["Generated"], sub.inputs[0])
    nt.links.new(sub.outputs["Vector"], ln.inputs[0])
    ramp = nt.nodes.new("ShaderNodeValToRGB")
    cr = ramp.color_ramp
    cr.interpolation = "EASE"
    cr.elements[0].position = 0.10
    cr.elements[0].color = (1, 1, 1, 1)
    cr.elements[1].position = 0.50
    cr.elements[1].color = (0, 0, 0, 1)
    nt.links.new(ln.outputs["Value"], ramp.inputs["Fac"])
    mul = nt.nodes.new("ShaderNodeMath"); mul.operation = "MULTIPLY"
    mul.inputs[1].default_value = strength
    nt.links.new(ramp.outputs["Color"], mul.inputs[0])
    nt.links.new(mul.outputs["Value"], bs.inputs["Alpha"])
    # plane card (unit plane, center at origin) — scaled by object.scale
    obj = box("contact_shadow", (0.0, -1.5, z), (width * 2.35, length * 1.30, 0.02), mat,
              bevel=0.0, seg=1, smooth=False)
    obj.visible_shadow = False
    obj.scale = (1.0, 1.0, 1.0)
    return obj


def add_track_skirt_segment(x, y, z, length, height, mat, thickness=0.85, angle=0.0, bevel=0.3):
    box("skirt", (x, y, z), (thickness, length, height), mat, rot=(0, angle, 0), bevel=bevel, seg=1)


def no_shadow(obj):
    obj.visible_shadow = False
    return obj


def add_backpack_boxes(sx, x, y0, count, pitch, z, size, mat, strap_mat=None, tilt=0.0):
    """Repeated stowage boxes along a flank."""
    strap_mat = strap_mat or MATS["graphite_dark"]
    sx_len, sy_len, sz_len = size
    for i in range(count):
        yy = y0 + i * pitch
        box("stow_box", (sx * x, yy, z), size, mat, rot=(tilt, 0, 0), bevel=0.45, seg=2)
        box("stow_strap", (sx * (x + sx_len * 0.5 - 0.15), yy, z), (0.35, sy_len * 0.22, sz_len + 0.4),
            strap_mat, bevel=0.12)


# ---------------------------------------------------------------------------
# Ground vehicle: Main Battle Tank
# ---------------------------------------------------------------------------
def build_mbt():
    camo = MATS["camo_green"]
    camo_tan = MATS["camo_tan"]
    dark = MATS["olive_dark"]
    gr = MATS["graphite"]
    gd = MATS["graphite_dark"]
    era = MATS["tan_dark"]
    trackmat = MATS["track"]
    tread = MATS["track_wear"]
    steel = MATS["steel_dark"]

    # Tracks: extent y -62..44, x outer 18.4
    add_tracks(cy_rear=-56.5, cy_front=38.0, outer_x=18.2, track_w=7.6, belt_r=4.8, wheel_r=3.75,
               road_ys=[-50.5, -38.0, -23.5, -9.0, 5.5, 20.0, 31.0], sprocket_y=-50.5, idler_y=31.0,
               belt_mat=trackmat, wheel_mat=MATS["roadwheel"], hub_mat=MATS["steel_dark"], tread_mat=tread,
               fender_mat=camo, sprocket_r=4.05, idler_r=3.95)

    # Lower hull tub between tracks
    loft_rect("hull_tub", [(-59, 11.0, 5.6, 10.8), (-52, 12.4, 4.6, 12.0), (36, 12.4, 4.6, 12.0),
                           (45, 10.5, 5.8, 11.4)], camo, bevel=0.7, chamfer=0.94)

    # Main hull with sloped glacis and rear deck
    hull_pts = [(-62, 8.6), (-63, 13.2), (-58, 16.4), (-44, 17.9), (22, 17.9), (30, 17.6),
                (47, 12.8), (49.5, 10.8), (48.5, 7.4), (-59, 7.4)]
    prism_yz("hull", hull_pts, 25.0, camo, bevel=0.95, seg=2)
    # Upper hull side shoulders (sloped) and fender root
    for sx in (-1, 1):
        box("side_shoulder", (sx * 12.9, -5, 12.1), (2.6, 98, 8.2), camo, bevel=0.7, seg=2)
        box("fender_root", (sx * 15.4, -9, 9.65), (5.2, 96, 0.9), camo, bevel=0.35)
        # Side skirts (three panels) over upper track
        for py, plen in ((-38, 29), (-6, 30), (25, 24)):
            add_track_skirt_segment(sx * 18.65, py, 10.4, plen, 4.6, camo, thickness=0.95,
                                    angle=math.radians(sx * 6.0))
            box("skirt_trim", (sx * 18.9, py, 8.35), (0.55, plen * 0.92, 0.55), dark, bevel=0.15)
        # Side ERA brick array on hull flank
        for i in range(9):
            yy = -42 + i * 8.0
            if yy > 26:
                break
            box("hull_era", (sx * 14.35, yy, 14.5), (1.5, 7.1, 4.0), era,
                rot=(0, sx * math.radians(12), 0), bevel=0.35, seg=1)
            box("hull_era_strap", (sx * 14.9, yy, 16.55), (0.55, 7.2, 0.5), dark, bevel=0.1)

    # Glacis add-on ERA array (angled plate from y=30,z=17.6 to y=47,z=12.8 -> slope -16.4 deg)
    glacis_ang = math.degrees(math.atan2(12.8 - 17.6, 47 - 30))  # ~ -15.8
    add_era_patch_front(center=(0, 41.2, 14.7), cols=4, rows=2, pitch_x=5.8, pitch_z=3.0,
                        brick_size=(1.3, 5.0, 2.6), slope_deg=glacis_ang, mat=era)
    # lower nose plate / dozer lip
    box("nose_plate", (0, 49.6, 9.9), (22.5, 1.1, 3.4), camo, rot=(math.radians(-14), 0, 0), bevel=0.45)
    for i in range(6):
        box("nose_rib", (-9.3 + i * 3.7, 50.25, 9.9), (1.1, 0.5, 2.3), dark, bevel=0.15)
    # Tow hooks
    for sx in (-1, 1):
        box("tow_hook", (sx * 9.6, 50.2, 7.9), (1.4, 2.0, 1.7), steel, bevel=0.35)
        cyl("tow_shackle", (sx * 9.6, 51.0, 7.9), 0.95, 0.85, MATS["steel"], axis="X", verts=12, bevel=0.25)

    # Engine deck (rear) with grilles and raised hatch
    box("engine_deck", (0, -52.5, 17.55), (20.0, 14.0, 1.0), camo, bevel=0.4)
    for i in range(5):
        box("engine_louvre", (0, -57.2 + i * 2.3, 18.12), (16.6, 1.0, 0.42), gd, bevel=0.14)
    box("engine_hatch", (3.8, -52.5, 18.0), (5.0, 7.0, 0.55), camo, bevel=0.25)
    box("engine_hatch_r", (-5.2, -52.5, 18.0), (4.2, 7.0, 0.55), camo, bevel=0.25)
    for sx in (-1, 1):
        box("rear_stow", (sx * 7.2, -60.5, 13.6), (7.4, 3.0, 4.6), camo_tan, bevel=0.55)
        box("rear_stow_lid", (sx * 7.2, -60.5, 15.95), (7.0, 2.6, 0.4), dark, bevel=0.12)
        box("rear_strap", (sx * 7.2, -61.25, 15.1), (1.1, 0.55, 3.8), gd, bevel=0.12)
    box("exhaust_box", (-11.0, -59.8, 15.9), (3.2, 4.6, 3.0), gr, bevel=0.4)
    for i in range(3):
        cyl("exhaust_pipe", (-11.0, -62.0 - i * 0.25, 14.8 + i * 1.15), 0.62, 2.0, gd, axis="Y",
            verts=10, bevel=0.15)

    # Driver's hatch, periscopes and front hull hatches
    add_hatch((0.0, 25.5, 17.75), 3.3, camo, gr, hinge_side=-1)
    for i in range(3):
        box("driver_peri", (-1.9 + i * 1.9, 30.4, 17.75), (1.45, 1.1, 1.15), gd,
            rot=(math.radians(-18), 0, 0), bevel=0.25)
        box("driver_glass", (-1.9 + i * 1.9, 31.08, 17.95), (1.15, 0.28, 0.6), MATS["glass"],
            rot=(math.radians(-18), 0, 0), bevel=0.1)
    # Trim vane / splash guard folded on nose
    box("trim_vane", (0, 35.1, 18.5), (20.5, 1.1, 2.9), camo_tan, rot=(math.radians(-16), 0, 0), bevel=0.35)
    for sx in (-1, 1):
        box("trim_vane_bracket", (sx * 8.6, 35.6, 18.15), (1.1, 2.0, 1.6), gr, bevel=0.2)

    # Headlights, tail lights, mudguards, antenna base
    add_headlights(half_w=15.4, y=44.3, z=11.3, x_inset=2.2, lens_r=1.15)
    add_taillights(half_w=11.8, y=-62.4, z=14.4)
    for sx in (-1, 1):
        box("front_fender_tip", (sx * 15.4, 42.6, 10.15), (6.0, 5.0, 0.9), camo, bevel=0.35)
        box("marker_stalk", (sx * 17.4, 39.8, 12.2), (0.45, 0.45, 3.2), gr, bevel=0.12)
        box("marker_light", (sx * 17.4, 39.8, 13.95), (0.9, 0.8, 0.75), MATS["lamp_red"], bevel=0.2)

    # ---- Turret ----
    # Main angular turret body lofted along Y
    turret_secs = [(-33.0, 9.8, 17.6, 21.3), (-30.0, 11.3, 17.6, 22.6), (-18.0, 12.1, 17.7, 23.4),
                   (-2.0, 11.9, 17.8, 23.2), (11.0, 10.4, 18.0, 22.3), (20.5, 8.0, 18.2, 21.1),
                   (24.5, 6.4, 18.6, 20.2)]
    loft_rect("turret", turret_secs, camo, bevel=0.85, seg=2, chamfer=0.82)
    # Turret ring collar
    cyl("turret_ring", (0, -4.0, 17.95), 11.7, 1.25, dark, verts=28, bevel=0.3)
    # Turret cheek / front add-on armour wedges
    for sx in (-1, 1):
        # arrowhead cheek ERA array
        for i in range(3):
            for j in range(2):
                box("cheek_era", (sx * (4.4 + i * 3.25 - j * 0.35), 15.2 - i * 3.4 + j * 0.2, 19.55 + j * 3.05),
                    (3.0, 4.6, 2.75), era, rot=(math.radians(8), sx * math.radians(24), 0), bevel=0.32, seg=1)
        # side ERA row on turret flank
        for i in range(5):
            box("turret_era", (sx * 11.65, -20.5 + i * 5.45, 20.35), (1.35, 4.75, 4.1), era,
                rot=(0, sx * math.radians(19), 0), bevel=0.32, seg=1)
        # side stowage bin at rear
        box("turret_bin", (sx * 12.7, -25.0, 20.0), (3.6, 8.4, 4.6), camo_tan, bevel=0.55, seg=2)
        box("turret_bin_lid", (sx * 12.75, -25.0, 22.3), (3.9, 8.8, 0.42), dark, bevel=0.14)
        box("turret_bin_strap", (sx * 14.6, -25.0, 20.1), (0.4, 1.1, 4.4), gd, bevel=0.1)

    # Rear bustle rack with stowage rolls and boxes
    box("bustle_rack_base", (0, -34.8, 19.1), (19.0, 3.4, 0.55), gr, bevel=0.2)
    for i in range(4):
        box("bustle_slat", (-7.2 + i * 4.8, -36.3, 21.1), (0.55, 0.55, 4.0), gr, bevel=0.1)
    box("bustle_tarp", (0.5, -34.7, 21.4), (14.0, 3.6, 3.5), camo_tan, bevel=0.9, seg=2)
    box("bustle_box", (-6.2, -34.7, 20.7), (4.2, 3.3, 3.1), dark, bevel=0.45)
    # straps
    for xx in (-2.4, 3.2):
        box("tarp_strap", (xx, -34.7, 21.5), (0.75, 3.9, 3.75), gd, bevel=0.14)

    # Gun mantlet
    box("mantlet", (0, 25.7, 19.9), (10.8, 5.2, 5.2), camo, bevel=1.15, seg=3)
    box("mantlet_cover", (0, 27.6, 20.15), (8.4, 2.2, 3.7), camo_tan, bevel=0.6, seg=2)
    cyl("mantlet_boot", (0, 28.6, 20.15), 2.25, 2.8, MATS["rubber"], axis="Y", verts=18, bevel=0.35)

    # Main gun: thermal sleeve, bore evacuator, muzzle brake
    gz = 20.15
    cyl("gun_rear", (0, 35.0, gz), 1.72, 13.0, MATS["barrel"], axis="Y", verts=18, bevel=0.35)
    cyl("gun_sleeve", (0, 43.0, gz), 1.48, 9.5, MATS["barrel"], axis="Y", verts=18, bevel=0.35)
    cyl("gun_clamp1", (0, 38.6, gz), 1.95, 1.25, gd, axis="Y", verts=18, bevel=0.3)
    cyl("gun_clamp2", (0, 47.3, gz), 1.95, 1.25, gd, axis="Y", verts=18, bevel=0.3)
    # bore evacuator (bulge about 2/3 out)
    cyl("evac_body", (0, 51.8, gz), 2.32, 8.0, MATS["barrel"], axis="Y", verts=20, bevel=0.95, seg=2)
    cyl("evac_front", (0, 56.2, gz), 1.8, 1.2, gd, axis="Y", verts=18, bevel=0.3)
    cyl("evac_rear", (0, 47.4, gz), 1.8, 1.2, gd, axis="Y", verts=18, bevel=0.3)
    cyl("gun_forward", (0, 59.3, gz), 1.36, 5.5, MATS["barrel"], axis="Y", verts=18, bevel=0.3)
    # muzzle brake with reference / side ports
    cyl("muzzle", (0, 63.6, gz), 2.15, 5.2, gd, axis="Y", verts=18, bevel=0.5, seg=2)
    for i in range(3):
        box("muzzle_slot", (0, 62.2 + i * 1.25, gz + 1.65), (3.9, 0.55, 1.0), MATS["rubber"], bevel=0.12)
    cyl("muzzle_ring", (0, 61.25, gz), 2.35, 0.9, MATS["steel_dark"], axis="Y", verts=18, bevel=0.25)
    cyl("muzzle_bore", (0, 66.25, gz), 1.2, 0.35, MATS["rubber"], axis="Y", verts=16, bevel=0.1)
    # Coaxial MG port
    cyl("coax", (3.9, 28.8, 19.9), 0.48, 5.2, gd, axis="Y", verts=10, bevel=0.1)

    # Commander's cupola (right side, -X is right? facing +Y, +X is right/starboard; use +x)
    cx, cy = 4.1, -5.2
    cyl("cupola", (cx, cy, 23.85), 4.3, 2.7, camo, verts=24, bevel=0.6, seg=2)
    add_hatch((cx, cy, 25.2), 2.65, camo_tan, gr, hinge_side=1)
    # commander panoramic sight (left-front of cupola)
    cyl("cupola_sight_base", (cx + 2.6, cy + 3.4, 24.8), 1.65, 2.1, gd, verts=16, bevel=0.35)
    box("cupola_sight", (cx + 2.6, cy + 3.5, 26.45), (2.5, 2.3, 1.85), gr, bevel=0.45)
    box("cupola_sight_glass", (cx + 2.6, cy + 4.68, 26.6), (1.75, 0.28, 0.95), MATS["glass"], bevel=0.1)
    # independent thermal viewer housing
    box("citv", (cx + 0.6, cy - 4.6, 24.95), (3.1, 4.8, 2.1), camo, bevel=0.55)
    box("citv_glass", (cx + 0.6, cy - 2.1, 25.15), (2.2, 0.35, 1.15), MATS["glass_light"], bevel=0.12)
    # Loader hatch (left side)
    add_hatch((-4.4, -6.0, 23.6), 3.0, camo, gr, hinge_side=-1)
    box("loader_peri", (-5.9, -10.0, 24.0), (2.4, 1.3, 1.15), gd, bevel=0.25)
    box("loader_peri_glass", (-5.9, -10.68, 24.1), (1.9, 0.3, 0.6), MATS["glass"], bevel=0.1)
    # Smoke grenade dischargers, four per side on turret cheeks
    for sx in (-1, 1):
        box("smoke_rail", (sx * 8.35, 8.2, 22.25), (1.1, 4.6, 0.9), gr,
            rot=(0, 0, sx * math.radians(-12)), bevel=0.2)
        for i in range(4):
            bx = sx * (8.35 + i * 0.42)
            _cyl_quat("smoke_tube", (bx, 9.7 + i * 0.72, 23.0), 0.78, 3.3, gd,
                      Vector((sx * 0.45, 0.55, 0.75)), verts=10, bevel=0.18)

    # Antennas and lifter rings / lifting eyes
    add_antenna((-9.6, -29.0, 21.0), 12.5, lean_y=-2.2, lean_x=-0.8)
    add_antenna((9.8, -28.3, 21.0), 9.5, lean_y=-1.4, lean_x=0.4)
    for sx in (-1, 1):
        box("lifting_eye", (sx * 7.2, 4.0, 23.55), (1.0, 1.8, 0.8), gd, bevel=0.25)
    # Spare track links on turret front
    for i in range(5):
        box("spare_link", (-5.2 + i * 2.6, 21.8, 22.05), (2.15, 1.15, 0.75), MATS["track_wear"],
            rot=(math.radians(22), 0, 0), bevel=0.18)

    # Driver's wing mirror stubs, fire extinguisher bottles etc
    for sx in (-1, 1):
        cyl("fire_bottle", (sx * 13.2, -53.5, 18.2), 0.95, 4.2, MATS["lamp_red"] if sx > 0 else gr,
            axis="Y", verts=12, bevel=0.3)

    add_contact_shadow(length=110.0, width=40.0, strength=0.34)


def build_ifv():
    camo = MATS["camo_green"]
    dark = MATS["olive_dark"]
    gr = MATS["graphite"]
    gd = MATS["graphite_dark"]
    era = MATS["tan_dark"]
    steel = MATS["steel_dark"]
    trackmat = MATS["track"]
    tread = MATS["track_wear"]

    add_tracks(cy_rear=-55.2, cy_front=38.8, outer_x=17.4, track_w=7.0, belt_r=4.55, wheel_r=3.5,
               road_ys=[-49.6, -38.5, -26.0, -13.5, -1.0, 11.5, 23.5, 33.0], sprocket_y=-49.6,
               idler_y=33.0, belt_mat=trackmat, wheel_mat=MATS["roadwheel"], hub_mat=steel,
               tread_mat=tread, fender_mat=camo, sprocket_r=3.85, idler_r=3.75)

    # lower tub + tall boxy hull with sloped glacis
    loft_rect("hull_tub", [(-58, 10.4, 5.6, 10.8), (-50, 11.8, 4.6, 12.2), (36, 11.8, 4.6, 12.2),
                           (44, 10.0, 5.6, 11.4)], camo, bevel=0.65, chamfer=0.94)
    hull_pts = [(-60.0, 8.4), (-61.2, 14.8), (-57.0, 19.6), (-47.0, 21.6), (8.0, 21.6), (19.0, 20.6),
                (41.0, 13.7), (46.0, 11.6), (45.4, 7.6), (-57.5, 7.6)]
    prism_yz("hull", hull_pts, 25.0, camo, bevel=0.95, seg=2)
    for sx in (-1, 1):
        box("side_shoulder", (sx * 12.85, -8, 14.1), (2.8, 96, 10.2), camo, bevel=0.7, seg=2)
        box("fender_root", (sx * 14.8, -8, 9.6), (5.0, 93, 0.9), camo, bevel=0.35)
        # upper skirt / side armour panels over tracks
        for py, plen in ((-38, 28), (-8, 28), (20, 22)):
            add_track_skirt_segment(sx * 17.85, py, 11.25, plen, 4.1, camo, thickness=0.9,
                                    angle=math.radians(sx * 5.0))
            box("skirt_trim", (sx * 18.05, py, 9.35), (0.5, plen * 0.92, 0.5), dark, bevel=0.14)
        # reactive armour / add-on armour tiles along the tall flank
        for i in range(8):
            yy = -44 + i * 8.3
            if yy > 19:
                break
            box("hull_era", (sx * 14.25, yy, 16.0), (1.65, 7.3, 5.0), era,
                rot=(0, sx * math.radians(11), 0), bevel=0.35, seg=1)
            box("hull_era_strap", (sx * 14.85, yy, 18.55), (0.6, 7.4, 0.5), dark, bevel=0.1)
            box("hull_era_band", (sx * 14.6, yy, 13.45), (0.65, 7.4, 0.45), dark, bevel=0.1)
    # Rear troop ramp with vision blocks, hinges, steps
    box("ramp_panel", (0, -61.05, 14.7), (19.0, 1.25, 11.2), camo, rot=(math.radians(-3.0), 0, 0), bevel=0.55)
    box("ramp_center", (0, -61.85, 14.7), (12.6, 0.55, 9.8), MATS["olive_dark"],
        rot=(math.radians(-3.0), 0, 0), bevel=0.3)
    for i in range(3):
        box("ramp_vision", (-4.4 + i * 4.4, -62.1, 18.9), (2.5, 0.4, 1.2), MATS["glass"],
            rot=(math.radians(-3.0), 0, 0), bevel=0.15)
        box("ramp_grip", (0, -62.2, 10.2 + i * 1.7), (10.0, 0.45, 0.5), gd, bevel=0.12)
    for sx in (-1, 1):
        cyl("ramp_hinge", (sx * 9.6, -61.8, 20.2), 0.8, 2.8, steel, axis="X", verts=10, bevel=0.2)
        box("rear_light_cluster", (sx * 8.9, -62.1, 9.5), (1.6, 0.6, 1.2), MATS["lamp_red"], bevel=0.2)
    # Engine deck grilles and rear roof hatches
    box("engine_grille", (-3.8, 2.8, 21.65), (12.6, 13.2, 0.65), dark, bevel=0.3)
    for i in range(6):
        box("engine_louvre", (-3.8, -2.6 + i * 2.15, 22.05), (10.4, 0.95, 0.4), gd, bevel=0.12)
    box("engine_hatch", (-3.8, 12.3, 21.55), (8.2, 3.3, 0.55), camo, bevel=0.25)
    for i in range(2):
        add_hatch((-6.0 + i * 6.2, -29.0 - i * 0.5, 21.55), 2.25, camo, gr, hinge_side=1 if i else -1)
    for i in range(3):
        box("troop_peri", (-2.6 + i * 2.6, -36.0, 21.55), (1.8, 1.0, 1.0), gd, bevel=0.22)
        box("troop_peri_glass", (-2.6 + i * 2.6, -36.55, 21.62), (1.35, 0.3, 0.5), MATS["glass"], bevel=0.08)
    # Glacis add-on armour & driver's hatch
    glacis_ang = math.degrees(math.atan2(13.7 - 20.6, 41.0 - 19.0))
    add_era_patch_front(center=(0, 30.6, 17.2), cols=4, rows=2, pitch_x=5.8, pitch_z=3.1,
                        brick_size=(1.3, 4.9, 2.65), slope_deg=glacis_ang, mat=era)
    box("driver_hatch_plate", (0, 21.8, 21.6), (10.0, 4.4, 0.55), camo, bevel=0.3)
    for i in range(3):
        box("driver_peri", (-2.5 + i * 2.5, 25.6, 21.85), (1.85, 1.2, 1.15), gd,
            rot=(math.radians(-20), 0, 0), bevel=0.25)
        box("driver_glass", (-2.5 + i * 2.5, 26.25, 22.12), (1.45, 0.3, 0.55), MATS["glass"],
            rot=(math.radians(-20), 0, 0), bevel=0.1)
    # Nose details, bumper, winch
    box("nose_lip", (0, 45.1, 10.7), (23.0, 1.6, 3.1), camo, rot=(math.radians(-12), 0, 0), bevel=0.45)
    for i in range(5):
        box("nose_rib", (-8.4 + i * 4.2, 45.9, 10.9), (1.2, 0.55, 2.2), dark, bevel=0.15)
    box("winch_housing", (0, 44.0, 13.8), (8.2, 3.2, 3.3), gr, bevel=0.55)
    cyl("winch_drum", (0, 45.6, 13.8), 1.35, 6.6, gd, axis="X", verts=14, bevel=0.2)
    for sx in (-1, 1):
        box("tow_hook", (sx * 9.0, 46.7, 9.7), (1.5, 2.1, 1.8), steel, bevel=0.35)
        cyl("tow_shackle", (sx * 9.0, 47.6, 9.7), 1.0, 0.9, MATS["steel"], axis="X", verts=12, bevel=0.25)
        box("front_fender_tip", (sx * 14.9, 42.4, 10.0), (5.6, 4.4, 0.9), camo, bevel=0.35)
        box("marker_stalk", (sx * 16.8, 39.8, 12.0), (0.45, 0.45, 3.1), gr, bevel=0.12)
        box("marker_light", (sx * 16.8, 39.8, 13.7), (0.9, 0.8, 0.75), MATS["lamp_red"], bevel=0.2)
    add_headlights(half_w=14.6, y=43.8, z=11.6, x_inset=1.9, lens_r=1.1)

    # ---- Turret ----
    tsecs = [(-17.0, 8.2, 21.3, 24.6), (-13.0, 9.4, 21.3, 26.4), (-3.0, 9.9, 21.3, 27.0),
             (5.0, 8.9, 21.4, 26.0), (11.5, 6.9, 21.7, 24.6), (13.5, 5.6, 22.0, 23.6)]
    loft_rect("turret", tsecs, camo, bevel=0.8, seg=2, chamfer=0.82)
    cyl("turret_ring", (0, -2.0, 21.55), 10.6, 1.15, dark, verts=26, bevel=0.28)
    # Turret side add-on armour and rear bustle
    for sx in (-1, 1):
        for i in range(3):
            box("turret_era", (sx * 9.55, -10.2 + i * 5.6, 23.45), (1.35, 4.85, 4.4), era,
                rot=(0, sx * math.radians(17), 0), bevel=0.32, seg=1)
        box("bustle_box", (sx * 8.6, -18.2, 23.4), (4.6, 4.8, 4.2), camo, bevel=0.55)
        # smoke launchers, 3 per side
        box("smoke_rail", (sx * 6.4, 5.2, 25.9), (1.0, 3.4, 0.85), gr, bevel=0.2)
        for i in range(3):
            _cyl_quat("smoke_tube", (sx * (6.5 + i * 0.3), 6.2 + i * 0.55, 26.65), 0.72, 2.9, gd,
                      Vector((sx * 0.5, 0.5, 0.7)), verts=10, bevel=0.18)
    box("bustle_rack", (0, -19.0, 25.0), (15.0, 3.4, 2.8), MATS["camo_tan"], bevel=0.8, seg=2)
    box("bustle_rack_lid", (0, -19.0, 26.35), (14.2, 2.7, 0.45), dark, bevel=0.14)
    box("bustle_strap1", (-4.6, -19.0, 25.05), (0.75, 3.6, 3.0), gd, bevel=0.14)
    box("bustle_strap2", (4.6, -19.0, 25.05), (0.75, 3.6, 3.0), gd, bevel=0.14)

    # Mantlet + 30 mm autocannon
    box("mantlet", (0, 14.2, 23.9), (7.4, 4.6, 5.2), camo, bevel=1.1, seg=3)
    box("mantlet_cover", (0, 15.9, 24.0), (5.4, 2.0, 3.7), era, bevel=0.55)
    cyl("mantlet_boot", (0.4, 17.0, 24.0), 1.25, 2.6, MATS["rubber"], axis="Y", verts=16, bevel=0.3)
    acz = 24.0
    acx = 0.6
    cyl("ac_receiver", (acx, 25.6, acz), 1.25, 15.2, MATS["barrel"], axis="Y", verts=16, bevel=0.35)
    cyl("ac_band1", (acx, 20.6, acz), 1.52, 1.15, gd, axis="Y", verts=16, bevel=0.25)
    cyl("ac_band2", (acx, 31.8, acz), 1.5, 1.15, gd, axis="Y", verts=16, bevel=0.25)
    cyl("ac_barrel", (acx, 36.6, acz), 0.82, 15.6, MATS["gunmetal"], axis="Y", verts=14, bevel=0.22)
    cyl("ac_flash", (acx, 46.9, acz), 1.16, 3.7, gd, axis="Y", verts=14, bevel=0.35)
    for i in range(3):
        box("ac_flash_slot", (acx, 45.9 + i * 0.95, acz + 0.86), (2.05, 0.42, 0.8), MATS["rubber"], bevel=0.1)
    cyl("ac_bore", (acx, 48.9, acz), 0.58, 0.35, MATS["rubber"], axis="Y", verts=12, bevel=0.1)
    # Coaxial MG
    cyl("coax_mg", (3.0, 20.0, 23.6), 0.45, 6.2, gd, axis="Y", verts=10, bevel=0.1)

    # Twin ATGM launcher on the port side of the turret
    box("atgm_arm", (-7.6, 7.4, 25.2), (3.2, 6.6, 2.2), gr, bevel=0.4)
    box("atgm_mount", (-8.5, 10.0, 26.1), (5.4, 4.4, 4.8), camo, bevel=0.6)
    for i, (tx, tz) in enumerate(((-9.65, 26.3), (-7.35, 26.3))):
        cyl("atgm_tube", (tx, 25.6, tz), 1.52, 30.4, MATS["olive_light"], axis="Y", verts=18, bevel=0.35)
        cyl("atgm_front", (tx, 41.5, tz), 1.72, 1.5, gd, axis="Y", verts=18, bevel=0.3)
        cyl("atgm_bore", (tx, 42.35, tz), 1.12, 0.4, MATS["rubber"], axis="Y", verts=16, bevel=0.1)
        cyl("atgm_rear", (tx, 10.2, tz), 1.72, 1.4, gd, axis="Y", verts=18, bevel=0.3)
        for by in (15.4, 34.4):
            cyl("atgm_band", (tx, by, tz), 1.72, 1.1, era, axis="Y", verts=18, bevel=0.25)
        # warm seeker glint inside tube
        cyl("atgm_seeker", (tx, 42.2, tz), 0.62, 0.25, MATS["lamp"], axis="Y", verts=12, bevel=0.06)

    # Roof optics, hatches, sights, antennae
    box("gunner_sight", (3.4, 9.2, 26.65), (3.0, 3.5, 2.2), camo, rot=(math.radians(-8), 0, 0), bevel=0.5)
    box("gunner_sight_glass", (3.4, 11.05, 26.85), (2.15, 0.35, 1.35), MATS["glass_light"], bevel=0.12)
    cyl("panoramic_sight", (-3.0, 6.4, 27.1), 1.55, 1.9, gd, verts=16, bevel=0.35)
    box("panoramic_head", (-3.0, 6.5, 28.45), (2.5, 2.4, 1.6), gr, bevel=0.4)
    box("panoramic_glass", (-3.0, 7.75, 28.55), (1.7, 0.3, 0.8), MATS["glass_light"], bevel=0.1)
    add_hatch((3.9, -5.2, 26.95), 2.45, camo, gr, hinge_side=1)
    add_hatch((-3.4, -6.8, 26.95), 2.25, camo, gr, hinge_side=-1)
    box("loader_peri", (-4.9, -10.0, 27.2), (2.1, 1.2, 1.0), gd, bevel=0.22)
    box("loader_peri_glass", (-4.9, -10.65, 27.28), (1.55, 0.3, 0.5), MATS["glass"], bevel=0.08)
    add_antenna((-7.0, -15.2, 25.6), 10.2, lean_y=-1.8, lean_x=-0.7)
    add_antenna((6.8, -15.0, 25.6), 7.6, lean_y=-1.2, lean_x=0.4)
    # Lifting eyes / spare links
    for sx in (-1, 1):
        box("lifting_eye", (sx * 5.8, 1.2, 27.05), (0.9, 1.7, 0.8), gd, bevel=0.22)
        box("spare_link", (sx * 2.6, 11.8, 25.0), (1.9, 0.95, 0.7), MATS["track_wear"],
            rot=(math.radians(22), 0, 0), bevel=0.18)
    # Headlights and tail details on hull
    add_taillights(half_w=10.6, y=-61.9, z=13.6)

    add_contact_shadow(length=108.0, width=39.0, strength=0.34)


def build_spg():
    camo = MATS["camo_green"]
    dark = MATS["olive_dark"]
    gr = MATS["graphite"]
    gd = MATS["graphite_dark"]
    era = MATS["tan_dark"]
    steel = MATS["steel_dark"]
    trackmat = MATS["track"]
    tread = MATS["track_wear"]

    add_tracks(cy_rear=-62.0, cy_front=31.0, outer_x=18.4, track_w=7.6, belt_r=4.85, wheel_r=3.8,
               road_ys=[-56.0, -43.5, -29.0, -14.5, 0.0, 12.5, 22.5], sprocket_y=-56.0,
               idler_y=22.5, belt_mat=trackmat, wheel_mat=MATS["roadwheel"], hub_mat=steel,
               tread_mat=tread, fender_mat=camo, sprocket_r=4.05, idler_r=3.95)

    loft_rect("hull_tub", [(-65, 11.0, 5.8, 11.2), (-57, 12.5, 4.7, 12.6), (29, 12.5, 4.7, 12.6),
                           (36, 10.6, 5.8, 11.8)], camo, bevel=0.7, chamfer=0.94)
    hull_pts = [(-66.5, 8.2), (-68.0, 15.2), (-64.0, 19.0), (-56.0, 20.9), (19.0, 20.9), (26.5, 20.1),
                (35.5, 14.6), (38.0, 11.9), (37.2, 7.6), (-64.0, 7.6)]
    prism_yz("hull", hull_pts, 26.0, camo, bevel=0.95, seg=2)
    for sx in (-1, 1):
        box("side_shoulder", (sx * 13.3, -13, 14.0), (2.8, 100, 9.6), camo, bevel=0.7, seg=2)
        box("fender_root", (sx * 15.5, -15, 9.9), (5.1, 98, 0.9), camo, bevel=0.35)
        for py, plen in ((-42, 29), (-12, 28), (17, 25)):
            add_track_skirt_segment(sx * 18.9, py, 11.4, plen, 4.0, camo, thickness=0.9,
                                    angle=math.radians(sx * 5.0))
            box("skirt_trim", (sx * 19.1, py, 9.55), (0.5, plen * 0.92, 0.5), dark, bevel=0.14)
        # side stowage lockers (the big turret overhangs most of this)
        add_backpack_boxes(sx, 14.55, -52.0, 2, 10.5, 15.9, (2.6, 9.0, 5.8), camo, strap_mat=gd)
        # front track guard lamps / tools
        box("tool_shovel", (sx * 15.6, 17.0, 21.1), (0.6, 15.0, 1.4), MATS["tan_dark"], bevel=0.25)
        box("tool_handle", (sx * 15.6, 26.0, 21.1), (0.45, 5.0, 0.7), gd, bevel=0.15)

    # engine deck at front of hull
    box("engine_deck", (-1.5, 9.0, 21.05), (17.0, 15.0, 0.8), camo, bevel=0.35)
    for i in range(5):
        box("engine_louvre", (-1.5, 3.0 + i * 2.7, 21.6), (14.0, 1.25, 0.42), gd, bevel=0.14)
    box("engine_hatch", (-1.5, 17.8, 21.45), (8.6, 3.0, 0.55), camo, bevel=0.25)
    # driver's hatch and periscopes on left front
    add_hatch((7.3, 12.0, 21.05), 2.35, camo, gr, hinge_side=1)
    for i in range(3):
        box("driver_peri", (6.2 + i * 2.0, 16.6, 21.55), (1.45, 1.1, 1.1), gd,
            rot=(math.radians(-18), 0, 0), bevel=0.25)
        box("driver_glass", (6.2 + i * 2.0, 17.15, 21.78), (1.1, 0.3, 0.55), MATS["glass"],
            rot=(math.radians(-18), 0, 0), bevel=0.1)
    # bow details
    glare_ang = math.degrees(math.atan2(14.6 - 20.1, 35.5 - 26.5))
    # travel lock for the long gun, folded on the glacis
    box("travel_lock_base", (0, 31.8, 16.9), (7.6, 4.4, 1.2), gr, bevel=0.25)
    for sx in (-1, 1):
        cyl("travel_lock_arm", (sx * 3.2, 33.6, 19.2), 0.65, 7.6, gr, rot=(math.radians(-18), 0, 0),
            verts=10, bevel=0.2)
        box("tow_hook", (sx * 9.8, 37.6, 10.0), (1.5, 2.1, 1.8), steel, bevel=0.35)
        cyl("tow_shackle", (sx * 9.8, 38.5, 10.0), 1.0, 0.9, MATS["steel"], axis="X", verts=12, bevel=0.25)
        box("front_fender_tip", (sx * 15.6, 34.6, 10.15), (5.8, 4.6, 0.9), camo, bevel=0.35)
        box("marker_stalk", (sx * 17.5, 31.6, 12.1), (0.45, 0.45, 3.2), gr, bevel=0.12)
        box("marker_light", (sx * 17.5, 31.6, 13.8), (0.9, 0.8, 0.75), MATS["lamp_red"], bevel=0.2)
    add_headlights(half_w=15.6, y=35.4, z=11.7, x_inset=2.0, lens_r=1.12)
    # nose stiffening ribs
    box("nose_lip", (0, 36.6, 10.8), (23.0, 1.6, 2.9), camo, rot=(math.radians(-12), 0, 0), bevel=0.42)
    for i in range(5):
        box("nose_rib", (-8.2 + i * 4.1, 37.35, 11.0), (1.15, 0.55, 2.0), dark, bevel=0.15)

    # ---- Huge rear turret ----
    tsecs = [(-55.5, 11.6, 19.4, 25.8), (-53.0, 13.8, 19.2, 28.8), (-45.0, 14.3, 19.2, 30.7),
             (-22.0, 14.3, 19.2, 31.0), (-9.0, 12.6, 19.3, 29.3), (-1.5, 9.4, 19.8, 25.8)]
    loft_rect("turret", tsecs, camo, bevel=1.0, seg=2, chamfer=0.82)
    cyl("turret_ring", (0, -26.5, 19.55), 13.7, 1.4, dark, verts=30, bevel=0.3)
    # add-on armour tiles on turret cheeks and sides
    for sx in (-1, 1):
        for i in range(3):
            for j in range(2):
                box("cheek_era", (sx * (6.2 + i * 3.35), 0.2 - i * 2.0, 21.3 + j * 3.1),
                    (3.05, 4.4, 2.8), era, rot=(0, sx * math.radians(25), 0), bevel=0.32, seg=1)
        for i in range(5):
            box("turret_era", (sx * 14.35, -44.0 + i * 7.4, 25.1), (1.3, 6.5, 7.4), era,
                rot=(0, sx * math.radians(19), 0), bevel=0.35, seg=1)
            box("turret_era_strap", (sx * 15.25, -44.0 + i * 7.4, 25.1), (0.55, 1.0, 7.8), gr, bevel=0.12)
        # rear stowage baskets
        box("basket_box", (sx * 10.6, -58.0, 24.4), (7.2, 5.0, 7.2), era, bevel=0.65, seg=2)
        box("basket_box_lid", (sx * 10.6, -58.0, 28.1), (7.6, 5.4, 0.5), dark, bevel=0.16)
        box("basket_strap", (sx * 10.6, -60.55, 24.4), (1.0, 0.45, 7.1), gd, bevel=0.12)
    # turret roof anti-slip strips (raised thin panels)
    for i in range(4):
        box("roof_strip", (0, -43.0 + i * 7.0, 31.06), (17.0, 0.65, 0.28), dark, bevel=0.1)

    # Gun mantlet + long 155 mm howitzer
    box("mantlet", (0, 3.2, 24.7), (11.4, 7.4, 7.0), camo, bevel=1.25, seg=3)
    box("mantlet_plate", (0, 6.3, 24.7), (8.4, 2.4, 5.0), era, bevel=0.65, seg=2)
    cyl("mantlet_boot", (0, 8.6, 24.7), 2.55, 3.6, MATS["rubber"], axis="Y", verts=20, bevel=0.4)
    gz = 24.7
    cyl("gun_rear", (0, 15.2, gz), 2.05, 11.5, MATS["barrel"], axis="Y", verts=20, bevel=0.4)
    cyl("gun_sleeve", (0, 27.0, gz), 1.72, 13.5, MATS["barrel"], axis="Y", verts=20, bevel=0.38)
    cyl("gun_clamp1", (0, 19.8, gz), 2.32, 1.5, gd, axis="Y", verts=20, bevel=0.3)
    cyl("gun_clamp2", (0, 33.2, gz), 2.25, 1.45, gd, axis="Y", verts=20, bevel=0.3)
    # bore evacuator
    cyl("evac_body", (0, 40.2, gz), 2.75, 9.6, MATS["barrel"], axis="Y", verts=22, bevel=1.05, seg=2)
    cyl("evac_band", (0, 36.4, gz), 2.95, 1.1, gd, axis="Y", verts=22, bevel=0.28)
    cyl("evac_band_f", (0, 44.6, gz), 2.5, 1.1, gd, axis="Y", verts=22, bevel=0.28)
    cyl("gun_forward", (0, 51.6, gz), 1.55, 10.5, MATS["barrel"], axis="Y", verts=20, bevel=0.35)
    cyl("gun_forward_clamp", (0, 57.2, gz), 2.05, 1.3, gd, axis="Y", verts=20, bevel=0.28)
    # large double-baffle muzzle brake
    cyl("muzzle_main", (0, 64.2, gz), 2.75, 9.0, gd, axis="Y", verts=22, bevel=0.6, seg=2)
    cyl("muzzle_ring1", (0, 60.0, gz), 3.15, 1.25, steel, axis="Y", verts=22, bevel=0.3)
    cyl("muzzle_ring2", (0, 64.5, gz), 3.15, 1.3, steel, axis="Y", verts=22, bevel=0.3)
    cyl("muzzle_ring3", (0, 69.1, gz), 3.1, 1.2, steel, axis="Y", verts=22, bevel=0.3)
    for ox in (-1, 1):
        for oy in (62.2, 66.8):
            box("muzzle_port", (0, oy, gz + ox * 2.25), (5.4, 2.5, 1.25), MATS["rubber"], bevel=0.2)
    cyl("muzzle_bore", (0, 70.05, gz), 1.5, 0.35, MATS["rubber"], axis="Y", verts=16, bevel=0.1)

    # roof: commander cupola, loader hatch, sight, ammo hatch, antennae
    cx, cy = 6.5, -29.5
    cyl("cupola", (cx, cy, 31.55), 4.1, 2.5, camo, verts=24, bevel=0.6, seg=2)
    add_hatch((cx, cy, 32.8), 2.55, era, gr, hinge_side=1)
    box("cupola_mg_mount", (cx + 2.6, cy + 3.2, 32.7), (1.6, 1.8, 1.4), gr, bevel=0.3)
    cyl("cupola_mg", (cx + 3.5, cy + 6.2, 33.6), 0.42, 6.5, gd, axis="Y", verts=10, bevel=0.1)
    add_hatch((-5.6, -39.5, 31.05), 2.9, camo, gr, hinge_side=-1)
    box("ammo_hatch", (0.0, -20.5, 31.25), (11.0, 9.0, 0.75), camo, bevel=0.45)
    box("ammo_hatch_hinge", (0.0, -25.2, 31.65), (9.0, 0.8, 0.6), gr, bevel=0.15)
    # panoramic sight housing (front left)
    cyl("panoramic_base", (-8.0, -8.5, 30.2), 2.0, 1.9, gr, verts=18, bevel=0.35)
    box("panoramic_head", (-8.0, -8.4, 31.55), (3.1, 3.1, 2.0), camo, bevel=0.5)
    box("panoramic_glass", (-8.0, -6.65, 31.65), (2.2, 0.35, 1.05), MATS["glass_light"], bevel=0.12)
    # direct-fire sight box on right
    box("direct_sight", (7.0, -10.6, 31.5), (3.4, 3.6, 2.2), camo, rot=(math.radians(-10), 0, 0), bevel=0.55)
    box("direct_sight_glass", (7.0, -8.55, 31.7), (2.4, 0.35, 1.25), MATS["glass"], bevel=0.12)
    add_antenna((-11.5, -49.0, 29.4), 14.0, lean_y=-2.2, lean_x=-0.8)
    add_antenna((12.0, -48.0, 29.4), 10.5, lean_y=-1.5, lean_x=0.5)
    # smoke dischargers on turret front sides
    for sx in (-1, 1):
        box("smoke_rail", (sx * 11.2, -6.2, 27.8), (1.1, 4.2, 0.9), gr, bevel=0.2)
        for i in range(4):
            _cyl_quat("smoke_tube", (sx * (11.35 + i * 0.32), -4.8 + i * 0.62, 28.65), 0.78, 3.3, gd,
                      Vector((sx * 0.55, 0.55, 0.65)), verts=10, bevel=0.18)

    # Recoil spade at rear hull, lowered onto the ground
    for sx in (-1, 1):
        _cyl_quat("spade_arm", (sx * 8.8, -66.8, 11.0), 1.15, 13.0, gr,
                  Vector((0.0, -1.0, -0.62)), verts=14, bevel=0.3)
        box("spade_brace", (sx * 8.8, -66.2, 15.8), (1.6, 8.6, 1.5), gr,
            rot=(math.radians(32), 0, 0), bevel=0.35)
        cyl("spade_pivot", (sx * 8.8, -65.0, 15.5), 1.3, 2.8, steel, axis="X", verts=14, bevel=0.3)
    box("spade_blade", (0, -69.6, 7.2), (25.0, 1.6, 6.4), camo, rot=(math.radians(22), 0, 0), bevel=0.55)
    box("spade_wear_edge", (0, -70.7, 5.1), (25.4, 1.0, 1.8), steel, rot=(math.radians(22), 0, 0), bevel=0.3)
    for i in range(5):
        box("spade_rib", (-9.0 + i * 4.5, -69.0, 7.6), (1.3, 0.9, 6.0), era, rot=(math.radians(22), 0, 0), bevel=0.25)
    # spare track links on hull front sides
    for sx in (-1, 1):
        for i in range(4):
            box("spare_link", (sx * 12.2, 27.0 + i * 2.5, 18.2), (2.3, 2.1, 0.9), MATS["track_wear"],
                rot=(math.radians(-15), 0, 0), bevel=0.22)
    add_taillights(half_w=11.0, y=-68.2, z=16.2)

    # hull smoke / exhaust detail
    for sx in (-1, 1):
        box("exhaust_grille", (sx * 12.9, 9.0, 19.9), (3.2, 12.0, 1.2), gr, bevel=0.3)
        for i in range(4):
            box("exhaust_slat", (sx * 12.9, 4.8 + i * 2.7, 20.55), (2.6, 1.2, 0.38), gd, bevel=0.1)

    add_contact_shadow(length=122.0, width=41.0, strength=0.34)


def build_mlrs():
    camo = MATS["camo_tan"]
    dark = MATS["olive_dark"]
    gr = MATS["graphite"]
    gd = MATS["graphite_dark"]
    steel = MATS["steel_dark"]
    olive = MATS["olive"]

    # Chassis rails and crossmembers
    for sx in (-1, 1):
        box("chassis_rail", (sx * 7.2, -1.0, 11.7), (2.1, 118.0, 2.6), gd, bevel=0.3)
    for yy in (-52, -34, -8, 12, 30, 50, 58):
        box("crossmember", (0, yy, 11.4), (16.0, 1.8, 2.0), gd, bevel=0.25)

    # 8x8 wheels + fenders
    wheel_r = 5.65
    for wy in (40.0, 22.0, -22.0, -42.0):
        for sx in (-1, 1):
            add_wheel(sx * 12.9, wy, wheel_r, 4.6, rim_mat=dark, hub_mat=steel, lugs=6)
            box("mudguard_top", (sx * 13.4, wy, wheel_r * 2 + 0.9), (6.6, 13.2, 1.0), camo, bevel=0.4)
            box("mudguard_front", (sx * 13.4, wy + 6.6, wheel_r + 1.6), (6.4, 0.75, 3.8), camo,
                rot=(math.radians(18), 0, 0), bevel=0.28)
            box("mudguard_rear", (sx * 13.4, wy - 6.6, wheel_r + 1.6), (6.4, 0.75, 3.8), camo,
                rot=(math.radians(-18), 0, 0), bevel=0.28)
    # axle hubs / differentials
    for wy in (40.0, 22.0, -22.0, -42.0):
        cyl("axle", (0, wy, wheel_r), 1.25, 24.0, gd, axis="X", verts=12, bevel=0.25)
        sphere("diff", (0, wy, wheel_r), 2.3, gd, scale=(1.0, 1.25, 0.95))

    # Chassis side stowage between rear axles and under bed edge
    for sx in (-1, 1):
        box("side_locker", (sx * 12.8, 0.0, 12.6), (3.4, 31.0, 5.6), camo, bevel=0.55, seg=2)
        box("side_locker_lid", (sx * 12.9, 0.0, 15.45), (3.6, 30.4, 0.45), dark, bevel=0.14)
        box("side_locker_strap", (sx * 14.55, 0.0, 12.6), (0.35, 1.1, 5.4), gd, bevel=0.12)
        # fuel tank cylinder between front axles
        cyl("fuel_tank", (sx * 13.7, 8.0, 11.7), 2.65, 13.0, olive, axis="Y", verts=20, bevel=0.8, seg=2)
        cyl("fuel_band", (sx * 13.7, 4.8, 11.7), 2.85, 1.0, gd, axis="Y", verts=20, bevel=0.25)
        cyl("fuel_band2", (sx * 13.7, 11.2, 11.7), 2.85, 1.0, gd, axis="Y", verts=20, bevel=0.25)
        box("side_step", (sx * 13.9, 30.5, 8.8), (2.6, 9.0, 0.65), gd, bevel=0.25)

    # Rear deck / launch platform
    box("launch_deck", (0, -19.0, 14.6), (25.0, 84.0, 2.4), dark, bevel=0.5)
    box("deck_treadplate", (0, -19.0, 15.9), (22.0, 78.0, 0.4), MATS["graphite"], bevel=0.15)
    # rear stabiliser jacks (down)
    for sx in (-1, 1):
        cyl("stab_jack", (sx * 10.4, -55.5, 9.6), 1.0, 13.0, gd, axis="Z", verts=14, bevel=0.3)
        cyl("stab_jack_inner", (sx * 10.4, -55.5, 3.6), 0.62, 5.2, MATS["steel"], axis="Z", verts=12, bevel=0.2)
        box("stab_foot", (sx * 10.4, -55.5, 0.85), (4.6, 4.6, 1.1), gd, bevel=0.35)
        box("stab_brace", (sx * 10.4, -52.8, 8.0), (1.4, 7.0, 1.4), gd, rot=(math.radians(-42), 0, 0), bevel=0.3)

    # Rear blast deflector, tilted up-back behind the pod
    with _Group("blast_group", (0, -57.8, 22.6), (math.radians(-17), 0, 0)):
        box("blast_plate", (0, 0, 0), (25.4, 1.0, 16.0), camo, bevel=0.45, seg=1)
        box("blast_face", (0, -0.55, 0), (22.8, 0.35, 13.2), gd, bevel=0.2)
        for i in range(4):
            box("blast_rib", (-8.4 + i * 5.6, -0.82, 0), (1.0, 0.35, 13.2), gd, bevel=0.12)
        for sx in (-1, 1):
            box("blast_brace", (sx * 11.4, 2.2, 0.0), (1.3, 5.2, 1.8), gd, bevel=0.3)

    # ---- Launch pod (elevated ~5 deg) ----
    pod_ang = math.radians(5.0)
    pod_center = (0.0, -22.0, 23.8)
    with _Group("pod", pod_center, (pod_ang, 0, 0)):
        # pivot cradle & hydraulic ram behind/below
        for sx in (-1, 1):
            _cyl_quat("cradle_arm", (sx * 8.0, -1.0, -6.5), 1.4, 17.0, gd, Vector((0, 1, 0.52)),
                      verts=14, bevel=0.3)
            cyl("cradle_pivot", (sx * 11.9, -14.0, -4.8), 2.1, 2.8, steel, axis="X", verts=18, bevel=0.4)
            cyl("ram_body", (sx * 7.8, 8.0, -8.2), 1.2, 13.0, gd, verts=14, bevel=0.3)
        box("cradle_cross", (0, 0.2, -5.5), (18.0, 2.2, 2.2), gd, bevel=0.4)
        # Main pod armoured box
        box("pod_body", (0, 0, 0), (23.6, 52.0, 12.2), camo, bevel=1.05, seg=2)
        # Top roof spine + transverse ribs
        box("pod_roof", (0, 0, 6.2), (19.0, 48.5, 0.65), dark, bevel=0.28)
        for i in range(9):
            box("pod_rib", (0, -22.1 + i * 5.5, 6.55), (22.4, 1.15, 0.55), gr, bevel=0.2)
        for sx in (-1, 1):
            box("pod_side_panel", (sx * 12.0, 0, 0.4), (0.75, 49.0, 9.6), camo, bevel=0.4, seg=2)
            box("pod_side_rail_top", (sx * 12.35, 0, 4.7), (0.45, 50.0, 0.7), gr, bevel=0.16)
            box("pod_side_rail_bot", (sx * 12.35, 0, -4.2), (0.45, 50.0, 0.7), gr, bevel=0.16)
            for j in range(3):
                box("pod_side_strap", (sx * 12.45, -15.0 + j * 15.0, 0.4), (0.45, 1.15, 9.9), dark, bevel=0.15)
            # forward lifting eye / tie down
            box("pod_tiedown", (sx * 10.2, 26.7, 3.2), (1.4, 0.9, 2.0), gd, bevel=0.25)
        # Front face frame
        box("pod_front_frame", (0, 26.2, 0), (24.2, 1.3, 12.8), camo, bevel=0.55, seg=1)
        box("pod_front_dark", (0, 26.95, 0), (21.0, 0.35, 9.8), gd, bevel=0.2)
        # Six rocket tubes, 2 rows x 3 columns
        for xi in (-7.0, 0.0, 7.0):
            for zi in (-2.65, 2.65):
                cyl("tube_rim", (xi, 27.35, zi), 2.78, 1.35, gr, axis="Y", verts=20, bevel=0.32)
                cyl("tube_inner", (xi, 28.0, zi), 2.15, 0.4, MATS["rubber"], axis="Y", verts=18, bevel=0.12)
                cyl("tube_ring", (xi, 28.2, zi), 1.62, 0.28, MATS["steel_dark"], axis="Y", verts=18, bevel=0.08)
                cyl("rocket_tip", (xi, 28.32, zi), 1.1, 0.3, MATS["missile_red"], axis="Y", verts=16, r2=0.45, bevel=0.08)
        # rear pod edge / hoist
        box("pod_rear_plate", (0, -26.2, 0), (23.8, 1.0, 12.0), dark, bevel=0.4)
        for sx in (-1, 1):
            box("pod_rear_handle", (sx * 8.0, -26.9, 3.6), (2.2, 0.7, 1.6), gd, bevel=0.25)

    # ---- Armoured cab-over truck cab ----
    cab_pts = [(24.8, 13.0), (24.8, 28.4), (27.5, 32.0), (33.0, 32.6), (57.2, 30.4),
               (61.2, 26.8), (62.0, 17.5), (59.8, 12.2), (28.0, 11.6)]
    prism_yz("cab", cab_pts, 25.0, camo, bevel=1.0, seg=2)
    # cab roof cap + hatch / AC unit
    box("cab_roof", (0, 43.8, 32.1), (22.6, 17.0, 0.8), camo, bevel=0.45)
    box("cab_ac", (0, 35.5, 33.1), (9.8, 8.6, 1.9), gr, bevel=0.55)
    for i in range(4):
        box("cab_ac_grille", (-3.6 + i * 2.4, 35.5, 34.12), (1.1, 7.0, 0.3), gd, bevel=0.1)
    add_hatch((-6.8, 45.8, 32.55), 2.15, camo, gr, hinge_side=-1)
    add_antenna((-9.6, 31.2, 31.9), 10.5, lean_y=-1.8, lean_x=-0.7)
    add_antenna((9.4, 31.4, 31.9), 8.0, lean_y=-1.2, lean_x=0.4)
    # roof marker lamps
    for xx in (-9.2, -4.6, 0.0, 4.6, 9.2):
        box("roof_marker", (xx, 53.8, 31.85), (1.5, 0.8, 0.65), MATS["lamp"], bevel=0.2)
    # windshield: sloped plane from (y=57.2,z=30.4) to (y=61.2,z=26.8)
    ws_ang = math.atan2(26.8 - 30.4, 61.2 - 57.2)   # ~ -42 deg
    for sx in (-1, 1):
        box("windshield_frame", (sx * 5.7, 59.25, 28.75), (10.2, 0.95, 5.0), gr,
            rot=(ws_ang, 0, 0), bevel=0.35)
        box("windshield_glass", (sx * 5.7, 59.45, 28.9), (8.9, 0.55, 3.7), MATS["glass"],
            rot=(ws_ang, 0, 0), bevel=0.3)
        # sun visor above windscreen
        box("sun_visor", (sx * 5.7, 58.2, 30.95), (10.6, 3.2, 0.45), dark, rot=(math.radians(-8), 0, 0), bevel=0.2)
    box("windshield_pillar", (0, 59.1, 28.85), (1.3, 1.1, 4.9), camo, rot=(ws_ang, 0, 0), bevel=0.28)
    # side windows + door details
    for sx in (-1, 1):
        box("side_window_frame", (sx * 12.55, 45.8, 25.5), (0.65, 12.4, 5.8), gr, bevel=0.35)
        box("side_window_glass", (sx * 12.72, 45.8, 25.5), (0.45, 10.9, 4.5), MATS["glass"], bevel=0.3)
        box("door_seam", (sx * 12.6, 39.4, 20.8), (0.35, 0.55, 14.0), gd, bevel=0.1)
        box("door_handle", (sx * 12.85, 42.0, 22.6), (0.45, 2.4, 0.65), gd, bevel=0.18)
        box("door_step", (sx * 13.2, 44.0, 11.8), (2.0, 6.8, 0.7), gd, bevel=0.22)
        # mirrors
        box("mirror_arm", (sx * 14.2, 54.6, 27.6), (2.8, 0.55, 0.55), gr, rot=(0, 0, sx * math.radians(15)), bevel=0.16)
        box("mirror_housing", (sx * 15.7, 54.9, 26.9), (0.7, 2.5, 5.2), camo, bevel=0.35)
        box("mirror_glass", (sx * 15.3, 54.9, 26.9), (0.25, 1.9, 4.3), MATS["glass_light"], bevel=0.2)
    # front grille, bumper, lights, tow hooks
    box("front_panel", (0, 61.5, 21.2), (23.0, 0.9, 8.0), camo, bevel=0.4)
    for i in range(5):
        box("grille_slat", (0, 62.05, 18.4 + i * 1.45), (16.0, 0.5, 0.72), gd, bevel=0.16)
    box("grille_surround", (0, 61.85, 21.3), (18.2, 0.55, 8.2), gr, bevel=0.3)
    box("bumper", (0, 62.6, 13.6), (27.0, 3.2, 4.2), gr, bevel=0.65, seg=2)
    for sx in (-1, 1):
        cyl("tow_hook", (sx * 9.0, 64.2, 13.4), 1.15, 1.0, MATS["steel"], axis="Z", verts=14, bevel=0.3)
        box("headlight_housing", (sx * 10.0, 62.7, 18.2), (3.3, 1.2, 2.6), gd, bevel=0.35)
        box("headlight_lens", (sx * 10.0, 63.35, 18.2), (2.4, 0.4, 1.75), MATS["lamp"], bevel=0.3)
        box("fog_lamp", (sx * 10.0, 62.55, 15.4), (1.8, 0.6, 1.0), MATS["lamp"], bevel=0.25)
        box("front_fender", (sx * 13.1, 39.2, 12.4), (6.2, 14.5, 0.95), camo, bevel=0.4)
    # rear tail lights + reflectors + plate
    for sx in (-1, 1):
        box("tail_light", (sx * 9.2, -60.4, 12.6), (2.2, 0.7, 1.5), MATS["lamp_red"], bevel=0.25)
        box("rear_bumper", (sx * 6.3, -61.6, 9.8), (8.6, 2.0, 2.1), gd, bevel=0.35)

    add_contact_shadow(length=128.0, width=40.0, strength=0.36)


def build_sam():
    camo = MATS["camo_green"]
    dark = MATS["olive_dark"]
    gr = MATS["graphite"]
    gd = MATS["graphite_dark"]
    era = MATS["tan_dark"]
    steel = MATS["steel_dark"]
    trackmat = MATS["track"]
    tread = MATS["track_wear"]

    add_tracks(cy_rear=-51.0, cy_front=34.0, outer_x=17.7, track_w=7.2, belt_r=4.6, wheel_r=3.55,
               road_ys=[-45.5, -34.5, -22.0, -9.5, 3.0, 15.5, 26.5], sprocket_y=-45.5,
               idler_y=26.5, belt_mat=trackmat, wheel_mat=MATS["roadwheel"], hub_mat=steel,
               tread_mat=tread, fender_mat=camo, sprocket_r=3.9, idler_r=3.8)

    loft_rect("hull_tub", [(-54, 10.6, 5.6, 11.0), (-47, 12.0, 4.6, 12.2), (31, 12.0, 4.6, 12.2),
                           (38, 10.2, 5.6, 11.4)], camo, bevel=0.65, chamfer=0.94)
    hull_pts = [(-56.5, 8.2), (-58.0, 14.6), (-53.5, 19.2), (-45.0, 20.8), (16.0, 20.8), (26.5, 19.5),
                (36.0, 14.0), (39.0, 11.4), (38.0, 7.6), (-54.0, 7.6)]
    prism_yz("hull", hull_pts, 25.0, camo, bevel=0.95, seg=2)
    for sx in (-1, 1):
        box("side_shoulder", (sx * 12.85, -8, 14.1), (2.8, 88, 9.8), camo, bevel=0.7, seg=2)
        box("fender_root", (sx * 14.9, -8, 9.65), (5.0, 86, 0.9), camo, bevel=0.35)
        for py, plen in ((-33, 27), (-5, 27), (22, 21)):
            add_track_skirt_segment(sx * 18.15, py, 11.35, plen, 3.9, camo, thickness=0.9,
                                    angle=math.radians(sx * 5.0))
            box("skirt_trim", (sx * 18.35, py, 9.5), (0.5, plen * 0.92, 0.5), dark, bevel=0.14)
        for i in range(8):
            yy = -42.0 + i * 7.6
            if yy > 17:
                break
            box("hull_era", (sx * 14.25, yy, 16.0), (1.65, 6.7, 5.0), era,
                rot=(0, sx * math.radians(11), 0), bevel=0.35, seg=1)
            box("hull_era_strap", (sx * 14.85, yy, 18.55), (0.6, 6.8, 0.5), dark, bevel=0.1)
            box("hull_era_band", (sx * 14.6, yy, 13.45), (0.65, 6.8, 0.45), dark, bevel=0.1)
        # front stowage boxes
        add_backpack_boxes(sx, 14.55, 20.0, 1, 9.0, 15.9, (2.5, 8.0, 5.6), camo, strap_mat=gd)
        box("front_fender_tip", (sx * 15.0, 36.4, 10.0), (5.8, 4.8, 0.9), camo, bevel=0.35)
        box("marker_stalk", (sx * 16.9, 33.8, 12.0), (0.45, 0.45, 3.1), gr, bevel=0.12)
        box("marker_light", (sx * 16.9, 33.8, 13.7), (0.9, 0.8, 0.75), MATS["lamp_red"], bevel=0.2)
        box("tow_hook", (sx * 9.4, 38.6, 9.9), (1.5, 2.1, 1.8), steel, bevel=0.35)
        cyl("tow_shackle", (sx * 9.4, 39.5, 9.9), 1.0, 0.9, MATS["steel"], axis="X", verts=12, bevel=0.25)

    # engine deck + driver's cab area at the front
    box("engine_deck", (0.0, 9.0, 21.0), (19.0, 15.0, 0.85), dark, bevel=0.35)
    for i in range(6):
        box("engine_louver", (0.0, 2.8 + i * 2.35, 21.55), (15.0, 1.05, 0.42), gd, bevel=0.13)
    box("engine_hatch", (5.6, 16.2, 21.45), (6.6, 3.0, 0.55), camo, bevel=0.25)
    add_hatch((-6.4, 16.8, 21.0), 2.15, camo, gr, hinge_side=-1)
    for i in range(3):
        box("driver_peri", (-7.5 + i * 2.0, 20.8, 21.55), (1.45, 1.1, 1.08), gd,
            rot=(math.radians(-18), 0, 0), bevel=0.24)
        box("driver_glass", (-7.5 + i * 2.0, 21.35, 21.78), (1.1, 0.3, 0.55), MATS["glass"],
            rot=(math.radians(-18), 0, 0), bevel=0.1)
    # front glacis applique armour and winch
    glacis_ang = math.degrees(math.atan2(14.0 - 19.5, 36.0 - 26.5))
    add_era_patch_front(center=(0, 31.0, 17.1), cols=4, rows=2, pitch_x=5.8, pitch_z=3.0,
                        brick_size=(1.3, 4.9, 2.6), slope_deg=glacis_ang, mat=era)
    box("nose_lip", (0, 38.0, 10.7), (23.0, 1.6, 3.0), camo, rot=(math.radians(-12), 0, 0), bevel=0.42)
    for i in range(5):
        box("nose_rib", (-8.3 + i * 4.15, 38.7, 10.85), (1.15, 0.55, 2.1), dark, bevel=0.15)
    box("winch_housing", (0, 37.0, 13.8), (7.8, 3.0, 3.1), gr, bevel=0.5)
    add_headlights(half_w=14.6, y=39.4, z=11.4, x_inset=1.9, lens_r=1.08)

    # ---- Turret / weapon station ----
    tsecs = [(-27.5, 8.6, 21.4, 24.8), (-24.5, 10.8, 21.4, 27.0), (-16.0, 11.4, 21.4, 27.8),
             (-7.5, 10.2, 21.5, 26.8), (-2.0, 7.8, 21.7, 24.6)]
    loft_rect("turret", tsecs, camo, bevel=0.85, seg=2, chamfer=0.82)
    cyl("turret_ring", (0, -15.0, 21.55), 11.4, 1.2, dark, verts=28, bevel=0.28)
    for sx in (-1, 1):
        for i in range(3):
            box("turret_era", (sx * 10.75, -20.0 + i * 5.4, 23.7), (1.35, 4.8, 4.5), era,
                rot=(0, sx * math.radians(17), 0), bevel=0.32, seg=1)
        box("bustle_box", (sx * 8.6, -27.8, 23.5), (4.8, 4.4, 4.2), camo, bevel=0.55)
    box("turret_rear_rail", (0, -28.2, 26.0), (16.0, 2.4, 1.4), gr, bevel=0.3)

    # Radar pedestal at the rear of the turret
    cyl("radar_pedestal", (0, -20.5, 28.3), 3.2, 6.4, camo, verts=20, bevel=0.5, seg=2)
    cyl("radar_pedestal_ring", (0, -20.5, 31.3), 3.7, 1.2, gd, verts=20, bevel=0.3)
    # Big tilted phased-array acquisition radar panel (grouped, leaning back)
    with _Group("acq_radar", (0, -23.6, 39.4), (math.radians(20.0), 0, 0)):
        # backing structure and frame
        box("radar_back", (0, -0.9, 0), (19.2, 1.2, 14.4), camo, bevel=0.55, seg=2)
        box("radar_frame", (0, 0.15, 0), (18.4, 1.0, 13.6), gr, bevel=0.45, seg=1)
        box("radar_face", (0, 0.78, 0), (16.8, 0.55, 12.0), MATS["radar_face"], bevel=0.35, seg=1)
        # sensor element grid (4 columns x 3 rows of subtle raised cells)
        for ci in range(4):
            for ri in range(3):
                box("radar_cell", (-6.0 + ci * 4.0, 1.11, -4.0 + ri * 4.0), (3.5, 0.22, 3.45),
                    MATS["radar_face_dark"], bevel=0.12, seg=1)
                box("radar_cell_in", (-6.0 + ci * 4.0, 1.26, -4.0 + ri * 4.0), (2.75, 0.16, 2.7),
                    MATS["radar_face"], bevel=0.1, seg=1)
        # top and bottom trim bars
        box("radar_top_bar", (0, 0.35, 6.95), (19.8, 1.6, 1.25), gd, bevel=0.3)
        box("radar_bot_bar", (0, 0.35, -6.95), (19.8, 1.6, 1.25), gd, bevel=0.3)
        for sx in (-1, 1):
            box("radar_side_bar", (sx * 9.65, 0.35, 0), (1.05, 1.6, 13.0), gd, bevel=0.28)
            box("radar_corner", (sx * 9.5, 0.35, 6.7), (1.5, 1.9, 1.5), era, bevel=0.28)
            box("radar_corner_b", (sx * 9.5, 0.35, -6.7), (1.5, 1.9, 1.5), era, bevel=0.28)
            # IFF antenna bars on top corners
            box("iff_antenna", (sx * 6.8, -0.9, 8.1), (0.55, 0.55, 3.4), gd, bevel=0.14)
        # warning receiver nub
        cyl("radar_center_sensor", (0, 1.35, 6.1), 0.85, 0.6, MATS["lamp"], axis="Y", verts=12, bevel=0.15)
        # arms down to pedestal (local space, behind panel)
        for sx in (-1, 1):
            _cyl_quat("radar_arm", (sx * 4.3, -2.6, -7.0), 1.15, 6.8, gd, Vector((0, 0.5, -1.0)),
                      verts=14, bevel=0.3)
    # gunner's tracking radar dish on the front roof (tilted up/forward)
    cyl("track_pedestal", (0.0, -6.4, 28.4), 2.0, 3.2, camo, verts=18, bevel=0.4)
    with _Group("track_radar", (0.0, -5.6, 31.7), (math.radians(-52.0), 0, 0)):
        cyl("track_dish_back", (0, 0, 0), 4.55, 1.5, camo, verts=24, bevel=0.45, seg=2, r2=3.55)
        cyl("track_dish_rim", (0, 0, 0.95), 3.75, 0.45, gr, verts=24, bevel=0.2)
        cyl("track_dish_face", (0, 0, 1.12), 3.2, 0.3, MATS["radar_face"], verts=24, bevel=0.15)
        cyl("track_dish_hub", (0, 0, 1.34), 0.9, 0.45, gd, verts=14, bevel=0.15)
        for a in range(0, 360, 90):
            _cyl_quat("track_dish_rib", (math.cos(math.radians(a)) * 1.95, math.sin(math.radians(a)) * 1.95, 1.28),
                      0.22, 2.3, gr, Vector((math.cos(math.radians(a)), math.sin(math.radians(a)), 0)),
                      verts=6, bevel=0.05)

    # Missile canister clusters on both turret flanks, elevated ~33 degrees
    for sx in (-1, 1):
        # mount arm from turret side to the cluster
        box("canister_mount", (sx * 11.0, -8.2, 23.8), (4.8, 8.0, 3.4), gr, rot=(0, sx * math.radians(12), 0), bevel=0.5)
        cyl("canister_trunnion", (sx * 13.8, -8.2, 24.6), 1.7, 3.6, steel, axis="X", verts=16, bevel=0.35)
        with _Group("canisters", (sx * 14.2, -7.6, 25.8), (math.radians(33.0), 0, 0)):
            for zc_off, tz in ((-2.85, -2.85), (2.85, 2.85)):
                cyl("canister", (0, 0, tz), 2.42, 28.0, camo, axis="Y", verts=22, bevel=0.55, seg=2)
                # front launch cap and recessed warm-glinting seeker
                cyl("canister_cap", (0, 14.45, tz), 2.62, 1.9, gd, axis="Y", verts=22, bevel=0.4)
                cyl("canister_rim", (0, 15.45, tz), 2.25, 0.5, steel, axis="Y", verts=22, bevel=0.2)
                cyl("canister_bore", (0, 15.55, tz), 1.72, 0.4, MATS["rubber"], axis="Y", verts=20, bevel=0.12)
                cyl("canister_seeker", (0, 15.7, tz), 0.72, 0.25, MATS["lamp"], axis="Y", verts=14, bevel=0.08)
                # rear blast cap + exhaust ring
                cyl("canister_rear", (0, -14.4, tz), 2.55, 1.5, gd, axis="Y", verts=22, bevel=0.35)
                cyl("canister_rear_bore", (0, -15.2, tz), 1.45, 0.35, MATS["rubber"], axis="Y", verts=18, bevel=0.12)
                # securing bands
                for by in (-8.5, 0.2, 8.7):
                    cyl("canister_band", (0, by, tz), 2.66, 1.25, era, axis="Y", verts=22, bevel=0.28)
                # longitudinal conduit on top tube
                if tz > 0:
                    box("canister_conduit", (0, 0, tz + 2.55), (0.9, 22.0, 0.7), gr, bevel=0.2)
            # central spine between tubes
            box("canister_spine", (0, 0.0, 0), (1.7, 25.0, 2.2), gr, bevel=0.35)
            box("canister_front_bridge", (0, 13.2, 0), (5.2, 1.6, 2.0), gd, bevel=0.35)
            box("canister_rear_bridge", (0, -13.2, 0), (5.2, 1.6, 2.0), gd, bevel=0.35)

        # Electro-optical / IR sight ball at front of turret, one each side
        box("eo_mount", (sx * 5.9, -3.0, 26.5), (2.2, 2.8, 1.9), gr, bevel=0.35)
        sphere("eo_ball", (sx * 5.9, -1.3, 27.2), 1.65, gr, scale=(1.0, 1.05, 0.95), segs=18, rings=10)
        cyl("eo_lens", (sx * 5.9, 0.35, 27.25), 0.82, 0.45, MATS["glass_light"], axis="Y", verts=14, bevel=0.15)
        # smoke launchers, 3 per side
        box("smoke_rail", (sx * 7.2, 1.4, 25.9), (1.0, 3.4, 0.85), gr, bevel=0.2)
        for i in range(3):
            _cyl_quat("smoke_tube", (sx * (7.3 + i * 0.3), 2.5 + i * 0.55, 26.6), 0.72, 2.9, gd,
                      Vector((sx * 0.5, 0.5, 0.7)), verts=10, bevel=0.18)

    # roof hatches and details
    add_hatch((-4.8, -13.5, 27.45), 2.2, camo, gr, hinge_side=-1)
    add_hatch((4.8, -13.5, 27.45), 2.2, camo, gr, hinge_side=1)
    box("turret_top_box", (0.0, -15.0, 28.3), (4.8, 5.2, 2.0), era, bevel=0.45)
    add_antenna((7.8, -22.0, 27.0), 9.0, lean_y=-1.6, lean_x=0.5)
    add_antenna((-7.8, -22.0, 27.0), 6.5, lean_y=-1.2, lean_x=-0.4)
    # cooling / electronics boxes on rear turret flanks
    for sx in (-1, 1):
        box("elec_box", (sx * 9.2, -28.8, 25.4), (4.4, 3.8, 3.2), gd, bevel=0.45)
        for i in range(3):
            box("elec_fin", (sx * 9.2, -30.8 + i * 1.2, 27.15), (3.6, 0.5, 0.45), gr, bevel=0.12)

    add_taillights(half_w=10.8, y=-58.4, z=14.2)
    add_contact_shadow(length=106.0, width=39.0, strength=0.34)


def build_truck():
    camo = MATS["camo_green"]
    canvas = MATS["camo_canvas"]
    cvdark = MATS["canvas_dark"]
    dark = MATS["olive_dark"]
    gr = MATS["graphite"]
    gd = MATS["graphite_dark"]
    steel = MATS["steel_dark"]
    olive = MATS["olive"]

    # Chassis rails
    for sx in (-1, 1):
        box("chassis_rail", (sx * 7.0, -1.0, 11.9), (2.0, 118.0, 2.6), gd, bevel=0.3)
    for yy in (-58, -34, -6, 16, 35, 54, 60):
        box("crossmember", (0, yy, 11.6), (15.6, 1.8, 2.0), gd, bevel=0.25)

    # 6x6 wheels and fenders
    wheel_r = 5.6
    for wy in (40.0, -22.0, -43.0):
        for sx in (-1, 1):
            add_wheel(sx * 12.7, wy, wheel_r, 4.7, rim_mat=dark, hub_mat=steel, lugs=6)
            box("mudguard_top", (sx * 13.2, wy, wheel_r * 2 + 0.95), (6.8, 13.0, 1.05), camo, bevel=0.4)
            box("mudguard_front", (sx * 13.2, wy + 6.5, wheel_r + 1.65), (6.6, 0.75, 3.9), camo,
                rot=(math.radians(18), 0, 0), bevel=0.28)
            box("mudguard_rear", (sx * 13.2, wy - 6.5, wheel_r + 1.65), (6.6, 0.75, 3.9), camo,
                rot=(math.radians(-18), 0, 0), bevel=0.28)
    for wy in (40.0, -22.0, -43.0):
        cyl("axle", (0, wy, wheel_r), 1.25, 24.0, gd, axis="X", verts=12, bevel=0.25)
        sphere("diff", (0, wy, wheel_r), 2.25, gd, scale=(1.0, 1.25, 0.95))
    # mud flaps
    for sx in (-1, 1):
        for wy in (40.0, -22.0, -43.0):
            box("mudflap", (sx * 13.2, wy - 6.8, 5.6), (5.8, 0.65, 5.0), MATS["rubber"],
                rot=(math.radians(-6), 0, 0), bevel=0.2)

    # Under-bed stowage: fuel tanks, lockers, battery box, spare wheel
    for sx in (-1, 1):
        # between cab and rear bogie (y 8..12)
        box("side_locker", (sx * 12.4, -2.0, 12.6), (3.2, 24.0, 5.4), camo, bevel=0.55, seg=2)
        box("side_locker_lid", (sx * 12.5, -2.0, 15.35), (3.4, 23.4, 0.45), dark, bevel=0.14)
        box("side_locker_strap", (sx * 14.05, -2.0, 12.6), (0.35, 1.0, 5.2), gd, bevel=0.12)
        cyl("fuel_tank", (sx * 13.6, 12.4, 12.0), 2.65, 10.5, olive, axis="Y", verts=20, bevel=0.8, seg=2)
        cyl("fuel_band", (sx * 13.6, 9.6, 12.0), 2.85, 1.0, gd, axis="Y", verts=20, bevel=0.25)
        cyl("fuel_band2", (sx * 13.6, 15.2, 12.0), 2.85, 1.0, gd, axis="Y", verts=20, bevel=0.25)
        box("side_step", (sx * 14.0, 29.2, 8.8), (2.5, 8.0, 0.65), gd, bevel=0.25)
        # tools mounted on the bed side
        box("tool_shovel", (sx * 13.15, -32.0, 20.4), (0.6, 14.0, 1.2), MATS["tan_dark"], bevel=0.24)
        box("tool_shovel_head", (sx * 13.15, -38.2, 20.4), (0.85, 3.4, 2.0), MATS["tan_dark"], bevel=0.35)

    # Cargo bed floor, sideboards, headboard
    box("bed_floor", (0, -22.0, 15.6), (25.2, 82.0, 2.2), camo, bevel=0.45)
    box("bed_floor_plate", (0, -22.0, 16.86), (24.0, 80.0, 0.35), MATS["deck_light"], bevel=0.12)
    for sx in (-1, 1):
        box("bed_side", (sx * 12.3, -22.0, 19.8), (0.95, 81.0, 5.3), camo, bevel=0.4, seg=2)
        for i in range(4):
            box("bed_stake", (sx * 12.85, -56.0 + i * 22.5, 20.4), (0.7, 1.5, 5.8), dark, bevel=0.2)
        for i in range(3):
            box("bed_rope_hook", (sx * 12.95, -48.0 + i * 25.0, 22.4), (0.65, 1.3, 1.0), MATS["steel_dark"], bevel=0.2)
    box("bed_headboard", (0, 17.8, 21.0), (25.2, 1.3, 8.2), camo, bevel=0.45)
    for sx in (-1, 1):
        box("headboard_post", (sx * 11.2, 17.8, 21.6), (1.6, 1.9, 9.8), dark, bevel=0.35)
    box("bed_tailgate", (0, -63.2, 19.6), (25.2, 1.2, 5.4), camo, bevel=0.45)
    for i in range(3):
        box("tailgate_rib", (-8.0 + i * 8.0, -63.9, 19.5), (1.1, 0.45, 4.8), dark, bevel=0.15)
    for sx in (-1, 1):
        box("rear_bumper", (sx * 6.3, -64.0, 11.8), (9.4, 2.0, 1.8), gd, bevel=0.35)
        box("tail_light", (sx * 10.0, -63.5, 12.8), (2.0, 0.7, 1.4), MATS["lamp_red"], bevel=0.25)
        cyl("rear_tow_hook", (sx * 5.8, -64.8, 10.6), 0.95, 0.85, MATS["steel"], axis="Z", verts=12, bevel=0.25)
        # frangible mud flaps behind rear wheels already added

    # ---- Canvas canopy with rounded arch and ribs ----
    c_bot, c_top = 19.3, 38.0
    arch = [(-12.75, c_bot), (-12.95, 25.6), (-12.45, 30.4), (-10.8, 34.2), (-7.8, 36.8),
            (-3.9, 37.9), (0.0, 38.2), (3.9, 37.9), (7.8, 36.8), (10.8, 34.2), (12.45, 30.4),
            (12.95, 25.6), (12.75, c_bot)]
    canopy_yc, canopy_len = -24.2, 78.0
    prism_xz("canopy", arch, canopy_len, canvas, loc=(0, canopy_yc, 0), bevel=0.65, seg=2)
    # raised bow hoops
    hoop = [(x * 1.035, (z - 26.5) * 1.04 + 26.5) for x, z in arch]
    for hy in (-61.2, -51.5, -41.8, -32.1, -22.4, -12.7, -3.0, 6.7, 13.8):
        prism_xz("canopy_hoop", hoop, 1.2, cvdark, loc=(0, hy, 0), bevel=0.28, seg=1)
    # longitudinal top seam / lashing
    box("canopy_topseam", (0, canopy_yc, 38.35), (0.95, 76.0, 0.45), cvdark, bevel=0.15)
    # side rope tie-downs
    for sx in (-1, 1):
        for hy in (-56.0, -36.5, -17.0, 2.5):
            box("canopy_tie", (sx * 12.95, hy, 22.0), (0.45, 0.9, 5.4), MATS["tan_dark"],
                rot=(0, sx * math.radians(-3), 0), bevel=0.14)
    # rear curtain opening with rolled flap
    box("rear_curtain", (0, -63.35, 23.8), (22.4, 0.65, 8.4), MATS["canvas_dark"], bevel=0.35)
    box("rear_curtain_inner", (0, -63.75, 23.0), (17.2, 0.35, 6.4), MATS["graphite_dark"], bevel=0.25)
    for i in range(4):
        box("curtain_strap", (-7.2 + i * 4.8, -64.05, 23.3), (0.95, 0.45, 6.6), MATS["tan_dark"], bevel=0.15)
    cyl("curtain_roll", (0, -63.85, 28.9), 1.55, 23.6, MATS["canvas"], axis="X", verts=18, bevel=0.5, seg=2)
    for sx in (-1, 1):
        cyl("curtain_roll_strap", (sx * 7.6, -63.85, 28.9), 1.75, 0.8, MATS["tan_dark"], axis="X",
            verts=18, bevel=0.2)
    # side canvas lashing rail
    for sx in (-1, 1):
        box("canopy_lash_rail", (sx * 13.0, canopy_yc, 19.65), (0.55, 77.0, 0.85), dark, bevel=0.18)

    # ---- Cab ----
    cab_pts = [(25.5, 13.0), (25.5, 29.2), (28.0, 33.0), (34.0, 34.0), (53.0, 33.2),
               (58.2, 31.0), (61.4, 27.6), (62.4, 18.0), (60.2, 12.4), (28.5, 11.6)]
    prism_yz("cab", cab_pts, 25.0, camo, bevel=1.05, seg=2)
    # roof visor / wind deflector
    box("roof_deflector", (0, 48.0, 34.4), (23.6, 12.5, 1.2), camo, rot=(math.radians(7), 0, 0), bevel=0.5)
    box("roof_hatch", (0, 39.0, 34.3), (8.5, 7.0, 0.65), camo, bevel=0.3)
    # roof marker lamps
    for xx in (-9.0, -4.5, 0.0, 4.5, 9.0):
        box("roof_marker", (xx, 54.6, 33.25), (1.4, 0.75, 0.6), MATS["lamp"], bevel=0.2)
    # split windscreen on sloped face (53,33.2)->(61.4,27.6)
    ws_ang = math.atan2(27.6 - 33.2, 61.4 - 53.0)   # ~ -33.7 deg
    ws_cy, ws_cz = 57.2, 30.4
    for sx in (-1, 1):
        box("windshield_frame", (sx * 5.9, ws_cy, ws_cz), (10.4, 0.95, 5.2), gr, rot=(ws_ang, 0, 0), bevel=0.38)
        box("windshield_glass", (sx * 5.9, ws_cy + 0.2, ws_cz + 0.1), (9.1, 0.55, 3.85), MATS["glass"],
            rot=(ws_ang, 0, 0), bevel=0.32)
        box("wiper", (sx * 4.4, ws_cy + 0.62, ws_cz - 1.0), (0.35, 0.35, 2.5), gd, rot=(ws_ang, 0, math.radians(-18)), bevel=0.08)
    box("windshield_pillar", (0, ws_cy - 0.08, ws_cz + 0.08), (1.5, 1.15, 5.2), camo, rot=(ws_ang, 0, 0), bevel=0.3)
    # side windows and doors
    for sx in (-1, 1):
        box("side_window_frame", (sx * 12.55, 44.8, 26.8), (0.65, 13.0, 6.0), gr, bevel=0.35)
        box("side_window_glass", (sx * 12.72, 44.8, 26.8), (0.45, 11.5, 4.65), MATS["glass"], bevel=0.3)
        box("door_seam_f", (sx * 12.6, 38.2, 21.4), (0.35, 0.55, 15.0), gd, bevel=0.1)
        box("door_seam_r", (sx * 12.6, 51.6, 21.2), (0.35, 0.55, 13.0), gd, bevel=0.1)
        box("door_handle", (sx * 12.85, 40.8, 23.4), (0.45, 2.5, 0.65), gd, bevel=0.18)
        box("door_step", (sx * 13.1, 44.2, 11.8), (2.0, 7.2, 0.7), gd, bevel=0.22)
        # mirrors on tubular arms
        box("mirror_arm", (sx * 14.2, 53.0, 29.2), (3.0, 0.55, 0.55), gr, rot=(0, 0, sx * math.radians(14)), bevel=0.16)
        box("mirror_arm2", (sx * 14.2, 53.6, 26.8), (3.0, 0.5, 0.5), gr, rot=(0, 0, sx * math.radians(14)), bevel=0.15)
        box("mirror_housing", (sx * 15.8, 53.4, 28.3), (0.75, 2.7, 5.6), camo, bevel=0.4)
        box("mirror_glass", (sx * 15.4, 53.4, 28.3), (0.25, 2.0, 4.6), MATS["glass_light"], bevel=0.2)
    # front fascia: grille, bumper, lamps
    box("front_panel", (0, 61.7, 21.5), (23.4, 0.9, 9.0), camo, bevel=0.45)
    box("grille_surround", (0, 62.05, 22.2), (16.4, 0.6, 7.2), gr, bevel=0.35)
    for i in range(5):
        box("grille_slat", (0, 62.42, 19.5 + i * 1.35), (14.2, 0.5, 0.68), gd, bevel=0.16)
    box("bumper", (0, 62.6, 13.7), (27.0, 3.2, 4.2), gr, bevel=0.65, seg=2)
    for sx in (-1, 1):
        cyl("tow_hook", (sx * 8.8, 64.2, 13.5), 1.15, 1.0, MATS["steel"], axis="Z", verts=14, bevel=0.3)
        box("headlight_housing", (sx * 10.4, 62.6, 18.6), (3.3, 1.25, 2.7), gd, bevel=0.35)
        box("headlight_lens", (sx * 10.4, 63.25, 18.6), (2.35, 0.4, 1.8), MATS["lamp"], bevel=0.3)
        box("fog_lamp", (sx * 10.4, 62.55, 15.5), (1.8, 0.6, 1.0), MATS["lamp"], bevel=0.25)
        box("front_fender", (sx * 13.0, 39.4, 12.45), (6.2, 14.5, 0.95), camo, bevel=0.4)
    # exhaust stack behind cab on the right side (+X) with heat shield
    cyl("exhaust_stack", (11.6, 25.6, 25.0), 0.95, 20.0, gd, axis="Z", verts=14, bevel=0.3)
    cyl("exhaust_shield", (11.6, 25.6, 27.5), 1.5, 11.0, steel, axis="Z", verts=14, bevel=0.4)
    cyl("exhaust_tip", (11.6, 25.6, 35.3), 1.05, 1.5, gr, axis="Z", verts=14, bevel=0.35)
    # air intake snorkel on left side
    box("air_intake", (-11.9, 26.3, 30.0), (2.3, 2.8, 8.0), camo, bevel=0.45)
    box("air_intake_cap", (-11.9, 26.5, 34.2), (2.7, 3.2, 1.2), gd, bevel=0.3)
    # spare wheel lying on bed just behind cab? Use upright spare behind cab, partially hidden by canopy
    # cab antennas
    add_antenna((-9.4, 31.5, 33.4), 11.5, lean_y=-1.9, lean_x=-0.8)
    add_antenna((8.8, 31.5, 33.4), 8.5, lean_y=-1.3, lean_x=0.5)

    add_contact_shadow(length=128.0, width=40.0, strength=0.36)


# ---------------------------------------------------------------------------
# Air units
# ---------------------------------------------------------------------------
def build_fighter():
    camo = MATS["camo_air"]
    camo_dark = MATS["camo_helo"]
    gr = MATS["graphite"]
    gd = MATS["graphite_dark"]
    steel = MATS["steel_dark"]
    glass = MATS["glass"]
    gun = MATS["gunmetal"]

    # Blended fuselage (elliptical loft along +Y)
    fus = [(62.6, 0.55, 0.50, 0.0), (60.0, 1.55, 1.25, 0.06), (55.8, 2.65, 2.15, 0.16),
           (48.5, 3.60, 2.85, 0.30), (38.0, 4.60, 3.45, 0.42), (26.0, 5.60, 4.00, 0.50),
           (10.0, 6.50, 4.35, 0.50), (-6.0, 6.50, 4.00, 0.45), (-24.0, 6.00, 3.45, 0.35),
           (-42.0, 5.00, 2.80, 0.25), (-56.0, 3.90, 2.15, 0.20), (-62.0, 3.20, 1.85, 0.15)]
    loft_round("fuselage", fus, camo, n=22)
    # Lighter composite radome
    radome = [(62.95, 0.58, 0.53, 0.0), (60.15, 1.65, 1.32, 0.06), (56.0, 2.77, 2.24, 0.16),
              (50.6, 3.55, 2.93, 0.29)]
    loft_round("radome", radome, MATS["jet_dark"], n=22)
    # Nose pitot + AoA probes
    cyl("pitot", (0, 65.1, 0.02), 0.17, 5.2, steel, axis="Y", verts=8, bevel=0.05)
    for sx in (-1, 1):
        box("aoa_vane", (sx * 2.35, 57.4, 0.75), (0.5, 2.2, 0.2), gd, bevel=0.08)

    # Bubble canopy + framing
    canopy = [(35.0, 0.50, 0.42, 4.45), (31.0, 1.45, 1.22, 4.72), (25.0, 2.28, 1.82, 4.92),
              (16.0, 2.38, 1.92, 4.86), (8.0, 1.80, 1.40, 4.72), (3.2, 0.65, 0.45, 4.45)]
    loft_round("canopy", canopy, glass, n=18)
    canopy_rail([(0, 35.0, 4.94), (0, 31.0, 5.97), (0, 25.0, 6.77), (0, 16.0, 6.81),
                 (0, 8.0, 6.15), (0, 3.6, 4.93)], gd, r=0.16)
    canopy_hoop(28.6, 1.92, 1.57, 4.83, gd, r=0.15)
    canopy_hoop(21.0, 2.40, 1.92, 4.90, gd, r=0.15)
    canopy_hoop(13.0, 2.27, 1.80, 4.81, gd, r=0.15)
    canopy_hoop(6.4, 1.48, 1.15, 4.62, gd, r=0.14)
    # IRST sensor ball just ahead of the windscreen
    sphere("irst", (0, 38.2, 4.72), 0.85, MATS["glass_light"], scale=(1.0, 1.15, 0.95), segs=16, rings=10)
    box("irst_base", (0, 38.0, 4.25), (1.5, 2.1, 0.6), gr, bevel=0.25)

    # Leading-edge root extensions (LERX) blended into the wings
    lerx = [(4.2, 35.5), (12.0, 7.5), (10.4, 0.0), (5.0, 5.5)]
    for sx in (-1, 1):
        pts = [(sx * x, y) for x, y in lerx]
        plate_xy("lerx", pts, (0, 0, 0), 0.42, camo, bevel=0.5, seg=2,
                 z_fn=lambda x, y: 0.55 - (abs(x) - 4.0) * 0.012)

    # Engine humps
    for sx in (-1, 1):
        with _Group("engine_group", (sx * 3.35, 0.0, 0.0), (0, 0, 0)):
            loft_round("engine_hump", [(-36.0, 3.05, 2.55, 0.0), (-47.0, 2.95, 2.55, 0.0),
                                       (-56.0, 2.75, 2.40, 0.0), (-62.0, 2.50, 2.20, 0.0)],
                       camo, n=18)

    # Main wings with dihedral, tapered thickness, leading-edge and flaperon accents
    wing_t = lambda x, y: max(0.135, 0.46 - 0.0062 * (abs(x) - 6.3))
    wing_z = lambda x, y: -0.55 + (abs(x) - 6.3) * 0.031
    wpts = [(6.3, 15.5), (56.0, -27.0), (56.0, -35.5), (48.0, -43.0), (6.3, -29.5)]
    for sx in (-1, 1):
        pts = [(sx * x, y) for x, y in wpts]
        plate_xy("wing", pts, (0, 0, 0), wing_t, camo, bevel=0.55, seg=2, z_fn=wing_z)
        top_t = lambda x, y: wing_z(x, y) + wing_t(x, y) + 0.02
        le = [(20.0, 3.9), (55.2, -26.3), (55.2, -29.0), (20.0, 1.35)]
        plate_xy("wing_le", [(sx * x, y) for x, y in le], (0, 0, 0), 0.11, MATS["jet_dark"],
                 bevel=0.16, seg=1, z_fn=top_t)
        fl = [(30.0, -34.6), (47.7, -38.5), (47.7, -42.6), (42.7, -40.8), (30.0, -36.8)]
        plate_xy("flaperon", [(sx * x, y) for x, y in fl], (0, 0, 0), 0.10, MATS["jet_dark"],
                 bevel=0.15, seg=1, z_fn=top_t)

    # Pylons and underwing missiles (two stations per side)
    for sx in (-1, 1):
        for station, mmat in ((22.0, MATS["missile"]), (37.5, MATS["olive_light"])):
            wz = wing_z(station, 0)
            wt = wing_t(station, 0)
            pz = wz - wt - 0.62
            box("pylon", (sx * station, -8.2, pz), (1.3, 7.4, 1.7), gr, bevel=0.35)
            mz = wz - wt - 1.95
            cyl("missile_body", (sx * station, -7.0, mz), 0.72, 24.0, mmat, axis="Y", verts=16, bevel=0.32)
            cyl("missile_nose", (sx * station, 6.6, mz), 0.72, 3.2, MATS["missile"], axis="Y", verts=16,
                r2=0.10, bevel=0.1)
            cyl("missile_band", (sx * station, 2.6, mz), 0.80, 0.75, gd, axis="Y", verts=16, bevel=0.16)
            for k in range(4):
                a = math.pi * 0.5 * k + math.pi * 0.25
                # cruciform fins: two horizontal-ish, two vertical-ish boxes
                if k % 2 == 0:
                    box("missile_fin", (sx * station + math.cos(a) * 1.15, -16.8, mz + math.sin(a) * 1.15),
                        (1.3, 3.2, 0.24), steel, rot=(0, 0, 0), bevel=0.1)
                else:
                    box("missile_fin", (sx * station, -16.8, mz + math.sin(a) * 1.15),
                        (0.24, 3.2, 1.3), steel, bevel=0.1)
            # forward canard strakes
            box("missile_strake", (sx * station, 8.4, mz), (1.45, 2.0, 0.2), steel, bevel=0.08)

    # Wingtip rails and wingtip missiles
    for sx in (-1, 1):
        tz = wing_z(56.5, 0)
        box("wingtip_rail", (sx * 56.3, -30.8, tz), (1.15, 15.0, 0.95), gr, bevel=0.32)
        cyl("tip_missile", (sx * 57.3, -28.5, tz + 1.02), 0.62, 23.0, MATS["missile"], axis="Y", verts=14, bevel=0.28)
        cyl("tip_missile_nose", (sx * 57.3, -15.4, tz + 1.02), 0.62, 3.4, MATS["missile"], axis="Y",
            verts=14, r2=0.08, bevel=0.1)
        box("tip_missile_fin", (sx * 57.3, -38.0, tz + 1.02), (2.2, 2.8, 0.22), steel, bevel=0.08)
        box("tip_missile_fin_v", (sx * 57.3, -38.0, tz + 1.02), (0.22, 2.8, 2.0), steel, bevel=0.08)
        box("tip_missile_band", (sx * 57.3, -31.5, tz + 1.02), (0.7, 0.75, 0.7), gd, bevel=0.14)

    # Horizontal stabilators
    hpts = [(6.8, -44.0), (25.0, -53.0), (25.0, -58.5), (20.0, -61.0), (6.8, -56.5)]
    for sx in (-1, 1):
        pts = [(sx * x, y) for x, y in hpts]
        plate_xy("stabilator", pts, (0, 0, 0), 0.22, camo, bevel=0.45, seg=2,
                 z_fn=lambda x, y: 0.15 + (abs(x) - 6.8) * 0.03)

    # Canted twin vertical tails
    tail_pts = [(-33.0, 0.1), (-49.5, 11.4), (-61.8, 11.9), (-62.2, 0.4), (-52.0, -0.3)]
    for sx in (-1, 1):
        prism_yz("vertical_tail", tail_pts, 1.25, camo, loc=(sx * 8.1, 0, 4.0),
                 rot=(0, sx * math.radians(22.0), 0), bevel=0.45, seg=2)
        # subtle stiffener plate on tail
        box("tail_strip", (sx * 8.35, -53.5, 10.2), (0.42, 8.8, 0.7), MATS["jet_dark"],
            rot=(math.radians(18), sx * math.radians(22.0), 0), bevel=0.18)

    # Ventral fins
    for sx in (-1, 1):
        prism_yz("ventral_fin", [(-45.0, -2.6), (-55.5, -6.3), (-60.8, -6.2), (-56.0, -1.9)],
                 0.95, camo, loc=(sx * 3.9, 0, 0), rot=(0, sx * math.radians(18.0), 0), bevel=0.35)

    # Twin afterburner nozzles with petals, dark liners and warm cores
    for sx in (-1, 1):
        nx, nz = sx * 3.35, 0.0
        tube_ring("nozzle_shroud", (nx, -64.8, nz), 2.30, 1.86, 6.0, gun, axis="Y", verts=24, bevel=0.35, seg=2)
        cyl("nozzle_liner", (nx, -66.3, nz), 1.83, 4.8, gd, axis="Y", verts=22, r2=1.28, bevel=0.25)
        cyl("afterburner_glow", (nx, -68.55, nz), 1.26, 0.26, MATS["afterburner"], axis="Y", verts=20, bevel=0.08)
        cyl("nozzle_core", (nx, -68.72, nz), 0.52, 0.2, gd, axis="Y", verts=14, bevel=0.06)
        for a_i in range(10):
            ang = 2.0 * math.pi * a_i / 10.0
            box("nozzle_petal", (nx + math.cos(ang) * 2.26, -64.9, nz + math.sin(ang) * 2.26),
                (0.52, 5.9, 0.52), steel, rot=(0, H - ang, 0), bevel=0.16, seg=1)
        # outer actuator fairing before the nozzle
        cyl("nozzle_collar", (nx, -61.8, nz), 2.55, 1.1, gr, axis="Y", verts=20, bevel=0.3)

    # Dorsal blade antenna, gun port, tie-down details
    box("dorsal_antenna", (0, -14.0, 4.62), (0.28, 2.6, 1.25), gd, rot=(math.radians(-18), 0, 0), bevel=0.1)
    box("gun_port", (3.6, 30.5, 1.65), (0.7, 2.4, 0.5), gd, bevel=0.14)
    box("gun_port_l", (-3.6, 30.5, 1.65), (0.45, 1.8, 0.4), gd, bevel=0.12)
    for sx in (-1, 1):
        box("nav_light", (sx * 8.5, 7.5, 2.5), (0.45, 1.2, 0.45),
            MATS["lamp"] if sx < 0 else MATS["lamp_blue"], bevel=0.14)
    # tail stinger between engines
    box("tail_stinger", (0, -63.0, 1.15), (1.5, 6.0, 1.1), gr, bevel=0.35)
    add_antenna((0.0, -58.5, 2.3), 3.2, lean_y=-1.2, mat=steel, radius=0.15)


def build_heli():
    camo = MATS["camo_helo"]
    gr = MATS["graphite"]
    gd = MATS["graphite_dark"]
    steel = MATS["steel_dark"]
    glass = MATS["glass"]
    gun = MATS["gunmetal"]

    # Fuselage + tail boom (smooth blended loft)
    fus = [(51.0, 0.8, 0.7, -1.2), (47.0, 2.4, 2.1, -0.8), (39.0, 3.7, 3.3, -0.2),
           (29.0, 4.3, 4.1, 0.2), (18.0, 4.6, 4.6, 0.5), (6.0, 4.3, 4.5, 0.8),
           (-4.0, 3.4, 3.8, 1.2), (-14.0, 2.2, 2.6, 1.6), (-30.0, 1.55, 1.9, 2.1),
           (-48.0, 1.25, 1.55, 2.6), (-58.0, 1.0, 1.2, 2.9), (-63.0, 0.55, 0.7, 3.0)]
    loft_round("fuselage", fus, camo, n=18)

    # Tandem stepped cockpits: rear pilot + front gunner, framed glass
    rear_canopy = [(30.5, 0.85, 0.65, 4.25), (26.5, 2.15, 1.85, 4.7), (18.5, 2.62, 2.25, 4.9),
                   (11.5, 2.05, 1.72, 4.62), (8.0, 0.9, 0.75, 4.3)]
    loft_round("rear_canopy", rear_canopy, glass, n=18)
    front_canopy = [(45.5, 0.6, 0.55, 2.55), (42.5, 1.65, 1.45, 2.95), (36.5, 2.25, 1.88, 3.32),
                    (32.2, 1.95, 1.62, 3.28), (29.8, 0.82, 0.72, 3.22)]
    loft_round("front_canopy", front_canopy, glass, n=18)
    # canopy frame rails + hoops
    canopy_rail([(0, 30.2, 4.92), (0, 26.5, 5.92), (0, 18.5, 7.16), (0, 11.5, 6.33), (0, 8.2, 5.0)], gd, r=0.15)
    canopy_hoop(23.0, 2.48, 2.08, 4.82, gd, r=0.14)
    canopy_hoop(15.0, 2.40, 1.98, 4.80, gd, r=0.14)
    canopy_rail([(0, 45.0, 3.08), (0, 42.5, 4.40), (0, 36.5, 5.2), (0, 32.2, 4.9), (0, 30.0, 3.92)], gd, r=0.14)
    canopy_hoop(38.8, 2.16, 1.82, 3.2, gd, r=0.13)
    canopy_hoop(33.6, 2.08, 1.72, 3.28, gd, r=0.13)
    # side frame rails beside canopies
    for sx in (-1, 1):
        canopy_rail([(sx * 0.95, 30.4, 4.5), (sx * 2.35, 27.0, 4.45), (sx * 2.65, 19.0, 4.55),
                     (sx * 2.1, 12.0, 4.4), (sx * 1.0, 8.5, 4.2)], gd, r=0.13)
        canopy_rail([(sx * 0.75, 45.2, 2.95), (sx * 2.0, 42.5, 2.95), (sx * 2.3, 36.5, 3.05),
                     (sx * 2.0, 32.2, 3.1), (sx * 0.9, 30.0, 3.1)], gd, r=0.13)

    # Nose sensor turret (EO/IR ball) and chin gun
    sphere("nose_sensor", (0, 46.8, -3.4), 2.15, gr, scale=(1.0, 1.08, 1.0), segs=18, rings=10)
    cyl("nose_sensor_lens", (0, 49.0, -3.3), 1.25, 0.65, MATS["glass_light"], axis="Y", verts=16, bevel=0.22)
    cyl("nose_sensor_lens2", (-1.2, 48.7, -4.4), 0.55, 0.55, MATS["lamp"], axis="Y", verts=12, bevel=0.15)
    box("nose_sensor_mount", (0, 45.6, -1.7), (3.1, 5.2, 1.4), camo, bevel=0.45)
    box("chain_gun_housing", (0, 40.2, -4.7), (1.9, 6.2, 1.8), gr, bevel=0.45)
    cyl("chain_gun_barrel", (0, 44.2, -5.15), 0.46, 9.4, gun, axis="Y", verts=12, bevel=0.14)
    cyl("chain_gun_tip", (0, 49.0, -5.15), 0.72, 1.5, gd, axis="Y", verts=12, bevel=0.25)

    # Side engine nacelles with intake grilles and exhausts
    for sx in (-1, 1):
        with _Group("nacelle", (sx * 5.8, 0.0, 0.0), (0, 0, 0)):
            loft_round("nacelle_body", [(14.0, 2.15, 2.05, 1.35), (8.0, 2.45, 2.35, 1.35),
                                        (-2.0, 2.35, 2.2, 1.25), (-8.5, 1.5, 1.45, 1.1)], camo, n=16)
            cyl("engine_intake", (0, 14.1, 1.35), 1.72, 1.3, gd, axis="Y", verts=16, bevel=0.32)
            cyl("engine_intake_lip", (0, 14.5, 1.35), 2.0, 0.7, gr, axis="Y", verts=16, bevel=0.25)
            _cyl_quat("engine_exhaust", (sx * 0.5, -10.0, 1.9), 1.15, 4.2, gun, Vector((sx * 0.25, -1.0, 0.35)),
                      verts=14, bevel=0.35)
            # vertical exhaust deflector / heat shield
            box("exhaust_shield", (sx * 0.8, -8.6, 2.8), (2.4, 2.2, 0.65), gr, rot=(math.radians(-24), 0, 0), bevel=0.25)
            # intake particle separator grille
            for i in range(3):
                box("intake_grid", (sx * 5.8, 14.78, 0.7 + i * 0.62), (2.5, 0.3, 0.3), gr, bevel=0.1)

    # Stub wings with pylons, rocket pods and ATGM quad racks
    swpts = [(5.4, 7.5), (21.0, 4.0), (22.3, -3.2), (19.2, -7.2), (5.4, -8.2)]
    sw_z = lambda x, y: 0.25 + (abs(x) - 5.4) * 0.028
    for sx in (-1, 1):
        pts = [(sx * x, y) for x, y in swpts]
        plate_xy("stub_wing", pts, (0, 0, 0), 0.72, camo, bevel=0.55, seg=2, z_fn=sw_z)
        # wingtip fairing / ECM pod
        box("wingtip_fairing", (sx * 21.7, -1.6, 0.95), (1.6, 8.4, 2.5), camo, bevel=0.65, seg=2)
        box("wingtip_light", (sx * 22.55, 2.0, 1.15), (0.35, 1.2, 0.6), MATS["lamp"] if sx < 0 else MATS["lamp_blue"], bevel=0.14)

        # Rocket pod on outer station
        px = sx * 15.8
        pz = -1.75
        box("pod_pylon", (px, -0.6, 0.05), (1.5, 7.2, 1.7), gr, bevel=0.35)
        cyl("rocket_pod", (px, -0.6, pz), 2.35, 15.5, camo, axis="Y", verts=20, bevel=0.65, seg=2)
        cyl("pod_front_band", (px, 6.95, pz), 2.48, 1.35, gd, axis="Y", verts=20, bevel=0.3)
        cyl("pod_rear_band", (px, -8.1, pz), 2.42, 1.4, MATS["olive_dark"], axis="Y", verts=20, bevel=0.3)
        cyl("pod_front_disc", (px, 7.72, pz), 1.92, 0.3, gd, axis="Y", verts=20, bevel=0.12)
        # 7 rocket tubes (one centre + six around)
        cyl("pod_tube", (px, 7.95, pz), 0.55, 0.4, MATS["rubber"], axis="Y", verts=10, bevel=0.08)
        for ti in range(6):
            a = math.pi / 3 * ti + 0.3
            cyl("pod_tube", (px + math.cos(a) * 1.18, 7.95, pz + math.sin(a) * 1.18), 0.52, 0.4,
                MATS["rubber"], axis="Y", verts=10, bevel=0.08)
        # rear exhaust disc
        cyl("pod_rear_disc", (px, -8.45, pz), 1.55, 0.3, gd, axis="Y", verts=16, bevel=0.14)

        # ATGM quad launcher on inner station
        ax = sx * 9.2
        az = -1.95
        box("atgm_pylon", (ax, -2.2, -0.45), (1.3, 5.6, 1.5), gr, bevel=0.32)
        box("atgm_rack", (ax, -2.2, az), (3.8, 5.0, 0.85), gd, bevel=0.28)
        for dx in (-0.82, 0.82):
            for dz in (-0.85, 0.85):
                tx, tz = ax + dx, az + dz
                cyl("atgm_tube", (tx, -1.7, tz), 0.66, 11.6, MATS["missile"], axis="Y", verts=14, bevel=0.22)
                cyl("atgm_tip", (tx, 4.35, tz), 0.68, 0.9, MATS["olive_light"], axis="Y", verts=14, bevel=0.2)
                cyl("atgm_tip_cap", (tx, 4.95, tz), 0.42, 0.55, gd, axis="Y", verts=12, bevel=0.14)
                cyl("atgm_tail", (tx, -7.65, tz), 0.55, 0.6, gd, axis="Y", verts=12, bevel=0.14)
                sphere("atgm_glint", (tx, 5.26, tz), 0.18, MATS["lamp"], segs=8, rings=6)

    # Landing gear (main + tail wheel)
    for sx in (-1, 1):
        cyl("main_strut", (sx * 4.6, 11.8, 1.8), 0.45, 5.8, gr, axis="Z", verts=10, bevel=0.18)
        add_wheel(sx * 5.8, 11.8, 2.35, 1.6, rim_mat=gr, hub_mat=steel, lugs=4)
        box("gear_door", (sx * 4.0, 11.8, 1.8), (1.4, 3.6, 0.3), camo, rot=(0, 0, 0), bevel=0.12)
    cyl("tail_strut", (0.0, -51.5, 2.2), 0.4, 3.8, gr, rot=(math.radians(24), 0, 0), verts=10, bevel=0.15)
    add_wheel(-1.9, -51.5, 1.75, 1.25, rim_mat=gr, hub_mat=steel, lugs=3)

    # Tail fin, stabilators with endplates, and tail rotor on starboard side
    prism_yz("tail_fin", [(-47.0, 2.9), (-54.0, 10.6), (-60.5, 14.2), (-65.2, 14.4), (-64.2, 3.2)],
             1.45, camo, bevel=0.45, seg=2)
    # fin tip cap + stripe
    box("fin_cap", (0.0, -61.0, 14.5), (1.75, 5.2, 0.65), gr, rot=(math.radians(-3), 0, 0), bevel=0.25)
    box("fin_stripe", (0.0, -55.7, 12.2), (1.56, 5.6, 0.55), MATS["olive_dark"], rot=(math.radians(38), 0, 0), bevel=0.15)
    for sx in (-1, 1):
        sp = [(0.7, -56.0), (12.5, -59.0), (13.1, -62.8), (0.7, -62.2)]
        pts = [(sx * x, y) for x, y in sp]
        plate_xy("stabilator", pts, (0, 0, 3.55), 0.36, camo, bevel=0.4, seg=2)
        box("stabilator_endplate", (sx * 13.1, -61.0, 3.85), (0.55, 4.4, 3.4), camo, bevel=0.32)
        box("stabilator_light", (sx * 13.45, -59.8, 4.1), (0.3, 0.9, 0.45), MATS["lamp"] if sx < 0 else MATS["lamp_blue"], bevel=0.1)

    # Tail rotor (4 semi-transparent blades; no opaque blur disc) on starboard side
    tr_c = (2.2, -58.0, 9.8)
    if ROTOR_DISC:
        no_shadow(cyl("tail_rotor_disc", tr_c, 10.6, 0.16, MATS["rotor_disc"], axis="X", verts=32, bevel=0.0))
    cyl("tail_rotor_hub", (1.65, -58.0, 9.8), 1.5, 1.9, gr, axis="X", verts=16, bevel=0.35)
    for bi in range(4):
        a = bi * math.pi * 0.5 + math.radians(18.0)
        cy = tr_c[1] + math.cos(a) * 5.3
        cz = tr_c[2] + math.sin(a) * 5.3
        no_shadow(box("tail_rotor_blade", (tr_c[0], cy, cz), (0.26, 1.9, 10.4), MATS["rotor_blade_dark"],
                      rot=(a - H, 0, 0), bevel=0.2, seg=1))
        no_shadow(box("tail_rotor_tip", (tr_c[0], tr_c[1] + math.cos(a) * 10.1, tr_c[2] + math.sin(a) * 10.1),
                      (0.3, 2.0, 1.1), MATS["blade_tip"], rot=(a - H, 0, 0), bevel=0.14, seg=1))

    # Main rotor: mast, hub, translucent blur disc, 4 blades with tip bands
    hub_y = -1.0
    cyl("mast", (0.0, hub_y, 6.7), 1.25, 4.2, gun, verts=18, bevel=0.35)
    cyl("rotor_hub", (0.0, hub_y, 9.45), 3.0, 1.35, gr, verts=20, bevel=0.45, seg=2)
    cyl("hub_cap", (0.0, hub_y, 10.25), 1.45, 0.65, steel, verts=16, bevel=0.3)
    if ROTOR_DISC:
        no_shadow(cyl("rotor_disc", (0.0, hub_y, 10.15), 52.0, 0.22, MATS["rotor_disc"], verts=48, bevel=0.0))
    for bi in range(4):
        a = bi * math.pi * 0.5 + math.radians(26.0)
        rr = 28.2
        bx, by = math.cos(a) * rr, hub_y + math.sin(a) * rr
        no_shadow(box("rotor_blade", (bx, by, 10.42), (4.5, 49.5, 0.32), MATS["rotor_blade"],
                      rot=(0, 0, a - H), bevel=0.22, seg=1))
        tx, ty = math.cos(a) * 50.4, hub_y + math.sin(a) * 50.4
        no_shadow(box("rotor_tip", (tx, ty, 10.43), (4.58, 2.4, 0.34), MATS["blade_tip"],
                      rot=(0, 0, a - H), bevel=0.16, seg=1))
        # blade grip at hub
        gx, gy = math.cos(a) * 3.9, hub_y + math.sin(a) * 3.9
        box("blade_grip", (gx, gy, 10.0), (2.2, 3.2, 1.1), gr, rot=(0, 0, a - H), bevel=0.3)

    # Mast-mounted radar dome above the rotor hub (Longbow-style)
    cyl("radar_mast", (0.0, hub_y, 11.5), 0.95, 2.4, gr, verts=14, bevel=0.25)
    cyl("radar_dome", (0.0, hub_y, 13.55), 4.3, 2.6, camo, verts=24, bevel=0.85, seg=2, r2=3.6)
    cyl("radar_dome_band", (0.0, hub_y, 13.45), 4.12, 0.55, gr, verts=24, bevel=0.22)
    cyl("radar_dome_top", (0.0, hub_y, 14.95), 2.55, 0.55, gd, verts=20, bevel=0.25)
    cyl("radar_dome_bolt", (0.0, hub_y, 15.3), 0.65, 0.35, steel, verts=12, bevel=0.14)

    # Small airframe details
    for sx in (-1, 1):
        # avionics bay bulges and tie-downs
        box("avionics_bay", (sx * 3.9, 23.5, 1.6), (0.8, 8.2, 2.6), camo, bevel=0.4, rot=(0, sx * math.radians(7), 0))
        box("step", (sx * 4.4, 29.0, 1.0), (1.5, 1.2, 0.3), gd, bevel=0.12)
        box("boom_antenna", (sx * 1.25, -36.0, 3.1), (0.25, 3.0, 1.1), gd, rot=(math.radians(-20), 0, 0), bevel=0.1)
    _cyl_quat("pitot", (1.8, 50.8, -2.1), 0.16, 4.4, steel, Vector((0.25, 1.0, -0.08)), verts=8, bevel=0.06)
    add_antenna((0.0, 34.0, -3.1), 4.2, lean_y=-1.6, mat=gr, radius=0.2)
    add_antenna((0.0, -24.0, 3.1), 4.8, lean_y=-1.8, mat=gr, radius=0.16)


# ---------------------------------------------------------------------------
# Naval units
# ---------------------------------------------------------------------------
def marking_strip(name, a, b, width, z, mat, thickness=0.10, bevel=0.05):
    """Flat strip on a deck between points a=(x,y) and b=(x,y), width in world units."""
    ax, ay = a
    bx, by = b
    dx, dy = bx - ax, by - ay
    ln = math.hypot(dx, dy)
    px, py = -dy / ln * width * 0.5, dx / ln * width * 0.5
    pts = [(ax + px, ay + py), (bx + px, by + py), (bx - px, by - py), (ax - px, ay - py)]
    return plate_xy(name, pts, (0, 0, z), thickness, mat, bevel=bevel, seg=1)


def deck_rect(name, center, size, z_top, thickness, mat, rot_z=0.0, bevel=0.2, seg=1):
    return plate_xy(name, [(-size[0] * 0.5, -size[1] * 0.5), (size[0] * 0.5, -size[1] * 0.5),
                           (size[0] * 0.5, size[1] * 0.5), (-size[0] * 0.5, size[1] * 0.5)],
                    (center[0], center[1], z_top - thickness * 0.5), thickness, mat,
                    rot=(0, 0, rot_z), bevel=bevel, seg=seg)


def build_frigate():
    hull_mat = MATS["hull_navy"]
    deck_mat = MATS["deck"]
    navyl = MATS["navy_light"]
    navyd = MATS["navy_dark"]
    gr = MATS["graphite"]
    gd = MATS["graphite_dark"]
    steel = MATS["steel_dark"]
    gun = MATS["gunmetal"]

    # Sleek flared hull with rising bow sheer
    secs = [(-72.0, 6.2, 7.0, 8.0, 0.0, 4.5), (-66.0, 7.4, 8.2, 9.2, 0.0, 4.7),
            (-52.0, 8.2, 9.2, 10.0, 0.0, 4.9), (-30.0, 8.6, 9.6, 10.3, 0.0, 5.05),
            (-8.0, 8.7, 9.7, 10.3, 0.0, 5.15), (14.0, 8.5, 9.6, 10.2, 0.0, 5.25),
            (30.0, 7.9, 9.1, 9.8, 0.1, 5.45), (44.0, 6.4, 7.8, 8.6, 0.4, 5.85),
            (55.0, 4.3, 5.8, 6.5, 0.9, 6.35), (63.5, 2.1, 3.2, 3.6, 1.5, 6.9),
            (69.0, 0.75, 1.3, 1.55, 2.1, 7.35), (72.0, 0.12, 0.3, 0.4, 2.6, 7.65)]
    loft_hull("hull", secs, hull_mat, deck_mat, bevel=0.35, seg=1)
    # deck-edge sheer trim / rubbing strake and portholes / scuppers
    for sx in (-1, 1):
        box("rubrail", (sx * 10.02, -29.0, 4.72), (0.22, 46.0, 0.32), navyl, bevel=0.08)
        for py in (-46, -38, -30, -22, 2, 10, 18, 26, 34):
            sphere("porthole", (sx * 10.02, py, 4.32 if py < 20 else 4.55), 0.34, MATS["lamp"],
                   scale=(0.5, 1.0, 0.75), segs=8, rings=6)
        # bow anchor recess
        box("anchor_recess", (sx * 2.35, 63.2, 5.75), (1.05, 2.6, 1.25), gd, rot=(0, 0, 0), bevel=0.25)
        box("anchor", (sx * 2.92, 63.2, 5.6), (0.4, 1.6, 0.55), steel, bevel=0.18)
        # draft marks
        for i in range(4):
            box("draft_mark", (sx * 8.95 + sx * (0.35 + i * 0.18), 50.0 + i * 1.9, 3.1 + i * 0.35),
                (0.16, 1.0, 0.32), MATS["white"], bevel=0.04)

    # Stern flight deck platform with helipad ring
    box("flightdeck_support", (0, -62.5, 4.9), (14.0, 18.0, 1.15), navyd, bevel=0.4)
    plate_xy("flightdeck", [(-6.9, -53.8), (6.9, -53.8), (6.5, -71.2), (-6.4, -71.2)],
             (0, 0, 5.58 - 0.09), 0.18, deck_mat, bevel=0.25, seg=1)
    tube_ring("helipad_ring", (0, -62.5, 5.62), 5.15, 4.82, 0.10, MATS["deck_line"], axis="Z", verts=36,
              bevel=0.03)
    cyl("helipad_center", (0, -62.5, 5.63), 4.8, 0.08, MATS["deck_strip"], verts=32, bevel=0.0)
    tube_ring("helipad_inner", (0, -62.5, 5.69), 3.1, 2.86, 0.09, MATS["deck_line"], axis="Z", verts=28,
              bevel=0.03)
    for sx in (-1, 1):
        box("helipad_line", (sx * 1.3, -62.5, 5.69), (0.55, 6.4, 0.09), MATS["deck_line"], bevel=0.03)
    for ly in (-56.2, -68.8):
        for lx in (-5.0, 0.0, 5.0):
            sphere("helipad_light", (lx, ly, 5.7), 0.33, MATS["lamp"] if lx >= 0 else MATS["lamp_blue"],
                   segs=8, rings=6)

    # Aft hangar with twin doors and roof equipment
    loft_rect("hangar", [(-53.0, 6.0, 4.95, 11.4), (-51.0, 6.6, 4.95, 12.0), (-32.0, 6.8, 4.95, 12.2),
                         (-28.5, 6.2, 4.95, 11.8)], hull_mat, bevel=0.55, seg=2, chamfer=0.86)
    box("hangar_door_frame", (0, -53.05, 8.2), (10.6, 0.55, 6.8), navyl, bevel=0.35)
    for sx in (-1, 1):
        box("hangar_door", (sx * 2.55, -53.45, 8.2), (4.75, 0.4, 5.85), navyd, bevel=0.25)
        for i in range(3):
            box("hangar_door_rib", (sx * 2.55, -53.72, 6.3 + i * 1.9), (4.3, 0.25, 0.32), navyl, bevel=0.08)
        box("hangar_door_edge", (sx * 4.6, -53.72, 8.2), (0.4, 0.25, 5.4), navyl, bevel=0.08)
    box("hangar_pillar", (0, -53.62, 8.2), (0.55, 0.5, 6.1), navyl, bevel=0.16)
    box("hangar_roof_pad", (0, -40.5, 12.28), (11.2, 23.0, 0.36), deck_mat, bevel=0.25)
    # CIWS on hangar roof
    cyl("ciws_base", (0, -31.8, 12.75), 2.15, 1.4, navyd, verts=20, bevel=0.35)
    box("ciws_housing", (0, -31.8, 14.25), (3.2, 3.6, 2.7), navyl, bevel=0.6, seg=2)
    sphere("ciws_radome", (0, -31.8, 16.25), 1.42, MATS["white"], scale=(1.0, 1.0, 1.06), segs=18, rings=10)
    for bx in (-0.42, 0.42):
        cyl("ciws_barrel", (bx, -27.2, 14.25), 0.34, 6.4, gun, axis="Y", verts=10, bevel=0.14)
        cyl("ciws_muzzle", (bx, -24.0, 14.25), 0.48, 0.9, gd, axis="Y", verts=10, bevel=0.18)
    box("ciws_shroud", (0, -28.6, 14.25), (2.0, 2.4, 1.5), gr, bevel=0.4)
    # SATCOM dome + small mast on hangar roof
    sphere("satcom_aft", (0, -44.6, 13.45), 1.38, MATS["white"], scale=(1.0, 1.0, 0.92), segs=18, rings=10)
    cyl("satcom_aft_base", (0, -44.6, 12.65), 1.45, 0.65, gd, verts=18, bevel=0.22)
    cyl("hangar_mast", (-4.6, -37.0, 14.0), 0.42, 3.4, steel, verts=10, bevel=0.12)
    box("hangar_mast_yard", (-4.6, -37.0, 15.2), (2.6, 0.35, 0.32), steel, bevel=0.08)

    # Midship deckhouse (under funnel) + angled anti-ship missile canisters
    loft_rect("mid_deckhouse", [(-31.0, 6.3, 4.95, 8.3), (-27.0, 6.9, 4.95, 9.2), (-6.0, 7.0, 4.95, 9.6),
                                (2.0, 6.7, 4.95, 9.2)], hull_mat, bevel=0.55, seg=2, chamfer=0.86)
    box("mid_roof_pad", (0, -15.5, 9.42), (11.6, 23.0, 0.35), deck_mat, bevel=0.22)
    for sx in (-1, 1):
        with _Group("ssm_group", (sx * 6.25, -13.0, 10.15), (math.radians(30.0), 0, 0)):
            box("ssm_mount", (0, -0.8, -0.55), (3.7, 10.5, 1.2), gd, bevel=0.35)
            for cx in (-1.02, 1.02):
                cyl("ssm_canister", (cx, 0.0, 0.35), 1.12, 14.6, MATS["olive_dark"], axis="Y", verts=16, bevel=0.42)
                cyl("ssm_cap", (cx, 7.35, 0.35), 1.25, 1.6, gd, axis="Y", verts=16, bevel=0.35)
                cyl("ssm_cap_in", (cx, 8.1, 0.35), 0.8, 0.35, MATS["missile_red"], axis="Y", verts=12, bevel=0.1)
                for by in (-4.1, 0.2, 4.4):
                    cyl("ssm_band", (cx, by, 0.35), 1.27, 0.9, MATS["tan_dark"], axis="Y", verts=16, bevel=0.2)
                cyl("ssm_rear", (cx, -7.25, 0.35), 1.2, 1.1, gd, axis="Y", verts=16, bevel=0.3)

    # Forward deckhouse + bridge with wraparound windows and wings
    loft_rect("fwd_deckhouse", [(0.0, 6.5, 4.95, 9.6), (6.0, 7.2, 4.95, 10.4), (16.0, 6.9, 4.95, 10.6),
                                (20.0, 5.2, 4.95, 8.9)], hull_mat, bevel=0.55, seg=2, chamfer=0.84)
    loft_rect("bridge", [(4.5, 5.2, 10.2, 14.0), (8.0, 6.25, 10.2, 15.0), (14.0, 6.25, 10.6, 15.2),
                         (17.8, 4.8, 11.4, 14.4)], navyl, bevel=0.5, seg=2, chamfer=0.80)
    # bridge windows (front, angled side cheeks, sides)
    box("bridge_win_frame_f", (0, 17.72, 13.55), (7.4, 0.5, 1.55), gr, rot=(math.radians(-8), 0, 0), bevel=0.25)
    for wx in (-2.55, 0.0, 2.55):
        box("bridge_window_f", (wx, 17.92, 13.55), (2.25, 0.4, 1.05), MATS["glass_light"],
            rot=(math.radians(-8), 0, 0), bevel=0.2)
    # sloped cheeks between front and side (two panes each side)
    for sx in (-1, 1):
        box("bridge_cheek_frame", (sx * 5.25, 15.5, 13.55), (0.6, 4.2, 1.5), gr,
            rot=(0, 0, sx * math.radians(38)), bevel=0.25)
        box("bridge_window_cheek", (sx * 5.32, 15.55, 13.55), (0.45, 3.5, 1.0), MATS["glass_light"],
            rot=(0, 0, sx * math.radians(38)), bevel=0.2)
        box("bridge_window_s", (sx * 6.22, 10.7, 13.75), (0.4, 4.6, 1.08), MATS["glass_light"], bevel=0.2)
        box("bridge_win_frame_s", (sx * 6.12, 10.7, 13.75), (0.45, 5.4, 1.55), gr, bevel=0.25)
        # bridge wings with lamps
        box("bridge_wing", (sx * 7.55, 12.3, 13.05), (2.7, 4.9, 0.35), navyd, bevel=0.25)
        box("bridge_wing_rail", (sx * 8.82, 12.3, 13.55), (0.25, 4.9, 0.7), navyl, bevel=0.12)
        sphere("bridge_wing_lamp", (sx * 8.5, 14.2, 13.65), 0.42, MATS["lamp"] if sx < 0 else MATS["lamp_blue"],
               segs=8, rings=6)
    box("bridge_roof", (0, 10.7, 15.32), (9.7, 9.6, 0.4), navyd, bevel=0.25)
    # satcom domes on the bridge roof
    for sx in (-1, 1):
        cyl("bridge_dome_base", (sx * 3.25, 7.9, 15.72), 1.0, 0.6, gd, verts=14, bevel=0.2)
        sphere("bridge_dome", (sx * 3.25, 7.9, 16.45), 1.05, MATS["white"], scale=(1, 1, 0.9), segs=16, rings=10)

    # Faceted integrated mast with four AESA radar arrays
    loft_rect("mast_tower", [(3.2, 4.7, 15.2, 25.4), (6.8, 4.95, 15.2, 26.3), (10.0, 4.6, 15.2, 26.0)],
              navyl, bevel=0.45, seg=2, chamfer=0.58)
    box("mast_radar_frame_f", (0, 9.85, 20.6), (5.5, 0.55, 6.6), gr, bevel=0.25)
    box("mast_radar_f", (0, 10.08, 20.6), (4.65, 0.42, 5.75), MATS["radar_face"], bevel=0.18)
    box("mast_radar_frame_r", (0, 3.55, 20.6), (5.5, 0.55, 6.6), gr, bevel=0.25)
    box("mast_radar_r", (0, 3.32, 20.6), (4.65, 0.42, 5.75), MATS["radar_face"], bevel=0.18)
    for sx in (-1, 1):
        box("mast_radar_frame_s", (sx * 3.32, 6.7, 20.8), (0.55, 5.9, 6.7), gr,
            rot=(0, -sx * math.radians(10.0), 0), bevel=0.25)
        box("mast_radar_s", (sx * 3.55, 6.7, 20.8), (0.42, 5.05, 5.85), MATS["radar_face"],
            rot=(0, -sx * math.radians(10.0), 0), bevel=0.18)
        # cooling vents / cable trunks at mast foot
        box("mast_trunk", (sx * 4.15, 6.5, 17.0), (0.7, 2.6, 2.3), gd, bevel=0.25)
        box("mast_radar_dot", (sx * 3.72, 8.7, 23.0), (0.25, 0.55, 0.55), MATS["lamp_red"], bevel=0.1)
    # mast top platform, rotating air-search radar and antennas
    cyl("mast_top", (0, 6.5, 26.45), 2.15, 0.7, navyd, verts=20, bevel=0.25)
    cyl("radar_post", (0, 6.5, 27.9), 0.58, 2.6, steel, verts=12, bevel=0.18)
    box("air_radar", (0, 6.5, 29.45), (11.6, 1.25, 1.05), MATS["radar_face"], bevel=0.35)
    box("air_radar_back", (0, 6.5, 29.45), (4.6, 1.55, 1.35), gr, bevel=0.35)
    box("air_radar_cap", (0, 6.5, 30.05), (11.4, 0.5, 0.22), gr, bevel=0.08)
    # two whip antennas + ESM
    cyl("whip_l", (-3.0, 5.0, 28.3), 0.13, 6.0, steel, verts=6, bevel=0.04)
    cyl("whip_r", (3.0, 5.0, 28.0), 0.13, 5.2, steel, verts=6, bevel=0.04)
    sphere("esm_dome", (0, 4.6, 26.95), 0.62, MATS["dark_grey"], scale=(1, 1, 1.15), segs=12, rings=8)
    sphere("mast_lamp", (0, 10.15, 17.2), 0.38, MATS["lamp"], segs=8, rings=6)

    # Funnel / stack behind mast
    loft_rect("funnel", [(-22.5, 3.0, 9.0, 15.5), (-20.0, 4.1, 9.0, 18.3), (-11.0, 4.1, 9.0, 18.6),
                         (-7.5, 3.0, 9.0, 16.2)], hull_mat, bevel=0.55, seg=2, chamfer=0.78)
    box("funnel_collar", (0, -15.2, 18.55), (6.6, 10.2, 0.5), steel, bevel=0.2)
    box("funnel_top", (0, -15.2, 18.9), (5.9, 9.2, 0.45), navyd, bevel=0.22)
    for ey in (-18.0, -13.2):
        box("funnel_exhaust", (0, ey, 19.18), (4.4, 2.6, 0.32), MATS["rubber"], bevel=0.18)
        box("funnel_exhaust2", (0, ey, 19.32), (3.1, 1.6, 0.22), gd, bevel=0.12)

    # Deck gun on the forecastle (faceted stealth cupola)
    cyl("gun_barbette", (0, 41.5, 5.95), 3.55, 1.3, navyd, verts=24, bevel=0.35)
    with _Group("deck_gun", (0, 41.5, 6.55), (0, 0, 0)):
        loft_rect("gun_turret", [(-4.6, 2.6, 0.0, 2.7), (-2.6, 3.15, 0.0, 3.15), (0.6, 3.05, 0.0, 2.95),
                                 (3.8, 1.65, 0.15, 2.15)], navyl, bevel=0.45, seg=2, chamfer=0.72)
        box("gun_mantlet", (0, 4.25, 1.45), (2.0, 2.3, 1.8), gd, bevel=0.45)
        cyl("gun_barrel", (0, 10.1, 1.45), 0.54, 11.8, gun, axis="Y", verts=16, bevel=0.22)
        cyl("gun_brake", (0, 15.6, 1.45), 0.78, 2.0, gd, axis="Y", verts=16, bevel=0.3)
        cyl("gun_bore", (0, 16.62, 1.45), 0.4, 0.25, MATS["rubber"], axis="Y", verts=12, bevel=0.06)
        cyl("gun_hatch", (-0.8, -1.2, 3.22), 1.0, 0.28, navyd, verts=14, bevel=0.14)
        box("gun_sight", (1.55, 0.0, 3.25), (1.25, 1.7, 0.95), gd, bevel=0.3)

    # Forward VLS farm (12 cells)
    box("vls_base", (0, 26.6, 5.52), (13.2, 9.4, 1.15), navyd, bevel=0.35)
    box("vls_deck", (0, 26.6, 6.13), (12.3, 8.5, 0.25), gr, bevel=0.18)
    for ix in (-4.35, -1.45, 1.45, 4.35):
        for iy in (23.75, 26.6, 29.45):
            box("vls_hatch", (ix, iy, 6.3), (2.35, 2.35, 0.3), steel, bevel=0.2)
            cyl("vls_cap", (ix, iy, 6.48), 0.82, 0.14, gd, verts=14, bevel=0.06)
            box("vls_tab", (ix, iy + 1.0, 6.48), (0.55, 0.22, 0.12), navyl, bevel=0.04)

    # Life raft canisters along the forward deckhouse
    for sx in (-1, 1):
        for ry, rz in ((0.5, 8.6), (4.2, 8.85), (7.9, 9.1)):
            cyl("liferaft", (sx * 7.25, ry, rz), 0.86, 3.3, MATS["white"], axis="X", verts=16, bevel=0.35)
            cyl("liferaft_band", (sx * 7.55, ry, rz), 0.9, 0.42, MATS["orange"], axis="X", verts=16, bevel=0.14)
        # bridge-deck side rail accent
        box("fwd_trim", (sx * 7.02, 4.0, 9.95), (0.28, 12.5, 0.35), navyl, bevel=0.1)

    # Forecastle fittings: bollards, anchor windlass, jackstaff, breakwater
    for sx in (-1, 1):
        for by, bz in ((35.0, 5.62), (49.5, 6.08)):
            for dx in (-0.45, 0.45):
                cyl("bollard", (sx * 3.2 + dx, by, bz + 0.55), 0.32, 1.2, navyd, verts=10, bevel=0.14)
            box("bollard_base", (sx * 3.2, by, bz + 0.18), (2.2, 0.8, 0.3), gr, bevel=0.1)
    box("windlass_base", (0, 63.0, 6.52), (4.2, 3.4, 1.4), gr, bevel=0.4)
    cyl("windlass_drum", (0, 63.4, 7.35), 0.95, 3.6, steel, axis="X", verts=14, bevel=0.22)
    box("breakwater", (0, 36.8, 6.02), (8.6, 0.55, 1.0), navyl, rot=(math.radians(-20), 0, 0), bevel=0.2)
    cyl("jackstaff", (0, 70.9, 9.9), 0.16, 5.2, steel, verts=8, bevel=0.05)
    sphere("jackstaff_light", (0, 70.9, 12.6), 0.32, MATS["lamp"], segs=8, rings=6)

    # RHIB boats in davits plus deck cranes on both sides amidships
    for sx in (-1, 1):
        bx, by, bz = sx * 9.25, -45.2, 5.7
        for ox in (-0.95, 0.95):
            cyl("rhib_pontoon", (bx + ox, by, bz), 0.62, 10.2, MATS["rubber"], axis="Y", verts=14, bevel=0.45)
        box("rhib_floor", (bx, by, bz - 0.1), (2.2, 9.2, 0.55), gd, bevel=0.25)
        box("rhib_console", (bx, by + 1.4, bz + 0.55), (1.6, 2.0, 1.05), navyl, bevel=0.35)
        box("rhib_outboard", (bx, by - 5.6, bz + 0.15), (0.95, 1.5, 1.35), gr, bevel=0.35)
        cyl("davit_post", (sx * 8.6, by - 2.4, 7.25), 0.38, 4.8, gr, verts=10, bevel=0.16)
        _cyl_quat("davit_arm", (sx * 9.45, by - 2.4, 9.4), 0.34, 4.8, gr, Vector((sx * 0.78, 0.0, 0.62)),
                  verts=10, bevel=0.15)
    # Amidship autocannon sponsons
    for sx in (-1, 1):
        box("sponson", (sx * 10.6, -2.5, 6.25), (2.6, 6.2, 0.8), navyd, bevel=0.3)
        box("auto_turret", (sx * 11.0, -1.8, 7.15), (1.8, 2.0, 1.3), navyl, bevel=0.4)
        cyl("auto_barrel", (sx * 11.0, 1.4, 7.15), 0.24, 5.2, gun, axis="Y", verts=8, bevel=0.1)

    # Stern transom details: towed array, stern light, transom name plate
    cyl("stern_tube", (0, -71.2, 3.4), 0.55, 3.0, gd, axis="Y", verts=12, bevel=0.2)
    sphere("stern_light", (0, -72.2, 5.0), 0.36, MATS["lamp"], segs=8, rings=6)
    for sx in (-1, 1):
        box("stern_bollard", (sx * 4.5, -70.6, 4.95), (1.6, 0.8, 0.9), navyd, bevel=0.25)
        box("quarter_deck_locker", (sx * 5.8, -70.2, 5.1), (2.4, 2.2, 1.2), hull_mat, bevel=0.35)


def mini_jet(name, loc, heading_deg, scale=0.96, body_mat=None, dark_mat=None):
    """Small parked carrier air wing aircraft (original stealthy canard-less twin-tail silhouette)."""
    body = body_mat or MATS["jet_light"]
    dark = dark_mat or MATS["jet_dark"]
    with _Group(name, loc, (0, 0, -math.radians(heading_deg))) as g:
        g.scale = (scale, scale, scale)
        box("mj_body", (0, 0.4, 0.15), (2.5, 10.8, 1.85), body, bevel=0.8, seg=2)
        cyl("mj_nose", (0, 7.1, 0.05), 0.95, 3.2, body, axis="Y", verts=14, r2=0.16, bevel=0.15)
        box("mj_radome", (0, 8.0, 0.02), (0.72, 1.4, 0.6), dark, bevel=0.28)
        for sx in (-1, 1):
            plate_xy("mj_wing", [(sx * 1.0, 1.9), (sx * 6.3, -2.8), (sx * 6.3, -4.4), (sx * 4.8, -5.2),
                                 (sx * 1.0, -4.2)], (0, 0, -0.18), 0.32, body, bevel=0.2, seg=1)
            plate_xy("mj_wing_tip", [(sx * 5.3, -2.0), (sx * 6.3, -2.8), (sx * 6.3, -4.4), (sx * 5.5, -4.5)],
                     (0, 0, -0.15), 0.34, dark, bevel=0.1, seg=1)
            prism_yz("mj_tail", [(-2.8, 0.5), (-5.2, 3.0), (-6.5, 3.05), (-6.1, 0.5)], 0.36, body,
                     loc=(sx * 1.12, 0, 0), rot=(0, sx * math.radians(17), 0), bevel=0.14, seg=1)
            plate_xy("mj_stab", [(sx * 0.8, -4.5), (sx * 3.4, -5.5), (sx * 3.4, -6.4), (sx * 0.8, -6.1)],
                     (0, 0, 0.12), 0.2, body, bevel=0.12, seg=1)
            # tiny weaponrail / pylon detail closest to deck
            box("mj_pylon", (sx * 3.9, -2.4, -0.45), (0.55, 2.8, 0.4), dark, bevel=0.12)
            box("mj_missile", (sx * 3.9, -2.2, -0.85), (0.32, 4.4, 0.32), MATS["missile"], bevel=0.12)
        box("mj_spine", (0, -2.2, 1.02), (1.15, 5.2, 0.72), dark, bevel=0.32)
        sphere("mj_canopy", (0, 2.7, 1.0), 0.68, MATS["glass_light"], scale=(0.72, 2.0, 0.62), segs=14, rings=8)
        cyl("mj_nozzle1", (-0.62, -6.45, 0.12), 0.62, 1.3, MATS["gunmetal"], axis="Y", verts=12, bevel=0.25)
        cyl("mj_nozzle2", (0.62, -6.45, 0.12), 0.62, 1.3, MATS["gunmetal"], axis="Y", verts=12, bevel=0.25)
        box("mj_gear", (0, 1.8, -0.9), (0.42, 2.2, 0.5), MATS["graphite_dark"], bevel=0.12)
        box("mj_gear_nose", (0, 5.4, -0.85), (0.35, 1.6, 0.45), MATS["graphite_dark"], bevel=0.12)


def mini_tug(name, loc, heading_deg, body_mat=None):
    body_mat = body_mat or MATS["deck_vehicle"]
    with _Group(name, loc, (0, 0, -math.radians(heading_deg))) as g:
        g.scale = (0.9, 0.9, 0.9)
        box("tug_body", (0, 0, 0.65), (2.5, 4.8, 1.2), body_mat, bevel=0.45, seg=2)
        box("tug_cab", (0, 0.3, 1.65), (2.05, 1.9, 1.25), body_mat, bevel=0.4)
        box("tug_windows", (0, 0.3, 2.05), (2.12, 1.25, 0.55), MATS["glass"], bevel=0.18)
        for sx in (-1, 1):
            for sy in (-1.45, 1.45):
                cyl("tug_wheel", (sx * 1.18, sy, 0.42), 0.44, 0.38, MATS["rubber"], axis="X", verts=12, bevel=0.14)
        sphere("tug_beacon", (0, 0.3, 2.48), 0.22, MATS["lamp"], segs=8, rings=6)


def build_carrier():
    hull_mat = MATS["hull_navy"]
    deck_mat = MATS["deck"]
    deckl = MATS["deck_light"]
    line = MATS["deck_line"]
    strip = MATS["deck_strip"]
    navyl = MATS["navy_light"]
    navyd = MATS["navy_dark"]
    gr = MATS["graphite"]
    gd = MATS["graphite_dark"]
    steel = MATS["steel_dark"]
    gun = MATS["gunmetal"]
    DT = 7.30

    # Hull below the broad flight deck
    hull_secs = [(-74.0, 10.0, 11.2, 12.8, 0.0, 5.65), (-68.0, 11.4, 12.6, 14.0, 0.0, 5.75),
                 (-52.0, 12.2, 13.4, 14.8, 0.0, 5.85), (-25.0, 12.8, 14.0, 15.2, 0.0, 5.9),
                 (5.0, 12.8, 14.0, 15.2, 0.0, 5.9), (35.0, 12.4, 13.6, 14.9, 0.0, 5.95),
                 (55.0, 10.6, 11.8, 13.2, 0.3, 6.25), (66.0, 7.4, 8.6, 10.0, 0.8, 6.65),
                 (71.0, 4.6, 5.8, 7.0, 1.4, 6.95), (75.0, 2.0, 3.0, 3.8, 2.0, 7.15)]
    loft_hull("hull", hull_secs, hull_mat, deck_mat, bevel=0.4, seg=1)
    # Hull side rub rail, hangar bay openings, boat sponsons
    for sx in (-1, 1):
        box("hull_rubrail", (sx * 15.48, -15.0, 5.35), (0.3, 86.0, 0.42), navyl, bevel=0.1)
        for by in (-34.0, -10.0, 14.0):
            box("hangar_bay_door", (sx * 15.3, by, 3.3), (0.45, 9.5, 2.4), gd, bevel=0.25)
            box("hangar_bay_rib", (sx * 15.52, by, 4.45), (0.25, 10.2, 0.32), navyl, bevel=0.08)
            box("hangar_bay_sill", (sx * 15.52, by, 2.15), (0.3, 10.2, 0.38), navyl, bevel=0.08)
        # weapon sponsons below the deck edge (two per side)
        for py, pz in ((26.0, 5.85), (-30.0, 5.85)):
            box("weapon_sponson", (sx * 16.45, py, pz), (3.2, 6.4, 0.75), navyd, bevel=0.3)
            box("sponson_turret", (sx * 16.7, py + 0.3, pz + 0.9), (1.8, 2.2, 1.3), navyl, bevel=0.4)
            cyl("sponson_barrel", (sx * 16.7, py + 3.8, pz + 0.9), 0.24, 5.2, gun, axis="Y", verts=8, bevel=0.1)
            box("sponson_rail", (sx * 17.95, py, pz + 0.75), (0.22, 6.4, 0.65), navyl, bevel=0.08)
    # Bow anchor recesses and draft marks
    for sx in (-1, 1):
        box("anchor_recess", (sx * 5.2, 68.0, 5.7), (1.1, 2.8, 1.35), gd, rot=(0, 0, 0), bevel=0.25)
        box("anchor", (sx * 5.82, 68.0, 5.55), (0.4, 1.7, 0.6), steel, bevel=0.18)
        for i in range(4):
            box("draft_mark", (sx * 12.85 + sx * (0.35 + i * 0.2), 58.0 + i * 1.9, 3.55 + i * 0.3),
                (0.16, 1.0, 0.32), MATS["white"], bevel=0.04)

    # Flight deck slab (thick armoured gallery deck edge)
    deck_pts = [(0.0, 77.0), (6.5, 76.4), (12.0, 74.4), (15.4, 71.2), (16.6, 65.5), (17.0, 54.0),
                (16.6, 30.0), (16.3, 0.0), (16.4, -30.0), (16.1, -56.0), (15.4, -68.0), (13.4, -72.6),
                (10.2, -74.0), (2.0, -74.0), (-8.0, -74.0), (-14.5, -73.0), (-17.6, -70.4), (-19.2, -65.5),
                (-19.6, -57.5), (-18.5, -48.0), (-16.7, -36.0), (-16.5, -18.0), (-17.0, 0.0), (-17.2, 22.0),
                (-16.9, 42.0), (-15.9, 58.0), (-14.2, 67.0), (-11.3, 73.0), (-7.2, 76.2), (-3.2, 77.0)]
    plate_xy("flight_deck", deck_pts, (0, 0, DT - 0.80), 1.60, deck_mat, bevel=0.75, seg=2)

    # Catwalks / galleries hanging off the deck edges
    box("catwalk_stbd_f", (17.15, 23.0, DT - 0.72), (1.55, 56.0, 0.34), navyd, bevel=0.22)
    box("catwalk_stbd_a", (16.95, -48.0, DT - 0.72), (1.55, 34.0, 0.34), navyd, bevel=0.22)
    box("catwalk_port_f", (-17.65, 8.0, DT - 0.72), (1.45, 46.0, 0.34), navyd, bevel=0.22)
    box("catwalk_port_a", (-19.85, -62.0, DT - 0.72), (1.45, 13.0, 0.34), navyd, bevel=0.22)

    # --- Flight deck markings ---
    # Angled landing strip (dark non-skid) from port quarter toward port bow
    A, B = (1.4, -73.4), (-11.4, 27.0)
    dx, dy = B[0] - A[0], B[1] - A[1]
    slen = math.hypot(dx, dy)
    ux, uy = dx / slen, dy / slen
    px, py = -uy, ux
    ang = math.atan2(-dx, dy)
    marking_strip("landing_strip", A, B, 6.6, DT + 0.015, strip, thickness=0.10)
    # solid edge lines and dashed centreline
    for off in (-3.35, 3.35):
        marking_strip("landing_edge", (A[0] + px * off, A[1] + py * off), (B[0] + px * off, B[1] + py * off),
                      0.30, DT + 0.06, line, thickness=0.10)
    for i in range(13):
        t = 0.055 + i * 0.076
        cx, cy = A[0] + dx * t, A[1] + dy * t
        box("centerline_dash", (cx, cy, DT + 0.065), (0.48, 4.2, 0.08), line, rot=(0, 0, ang), bevel=0.04)
    # arresting wires across the angled strip
    for t in (0.085, 0.135, 0.185, 0.235):
        cx, cy = A[0] + dx * t, A[1] + dy * t
        box("arresting_wire", (cx, cy, DT + 0.07), (9.0, 0.34, 0.11), steel, rot=(0, 0, ang), bevel=0.05)
    # Bow catapult tracks (two parallel) and jet blast deflectors
    for sx in (-1, 1):
        box("cat_track", (sx * 4.45, 51.0, DT + 0.06), (0.46, 35.5, 0.12), strip, bevel=0.05)
        for off in (-0.48, 0.48):
            box("cat_track_rail", (sx * 4.45 + off, 51.0, DT + 0.10), (0.14, 35.5, 0.09), steel, bevel=0.04)
        box("cat_shuttle", (sx * 4.45, 67.4, DT + 0.17), (0.95, 1.7, 0.26), navyl, bevel=0.14)
        # jet blast deflector (raised)
        box("jbd_panel", (sx * 4.45, 32.4, DT + 0.48), (4.5, 1.55, 0.32), gr, rot=(math.radians(-32), 0, 0), bevel=0.18)
        cyl("jbd_hinge", (sx * 4.45, 33.1, DT + 0.22), 0.26, 4.6, steel, axis="X", verts=10, bevel=0.08)
        for hx in (-1.5, 0.0, 1.5):
            box("jbd_rib", (sx * 4.45 + hx, 32.3, DT + 0.56), (0.28, 1.35, 0.36), navyd, rot=(math.radians(-32), 0, 0), bevel=0.1)
    # Deck-edge elevators (lighter deck panels with dark frames)
    for ex, ey, ew, el in ((14.35, 37.0, 5.0, 12.5), (14.35, -17.0, 5.0, 12.5), (-14.45, -27.0, 5.0, 12.5)):
        box("elevator_frame", (ex, ey, DT + 0.03), (ew + 0.55, el + 0.55, 0.07), gd, bevel=0.1)
        deck_rect("elevator", (ex, ey), (ew, el), DT + 0.14, 0.12, deckl, bevel=0.22)
        for oy in (-el * 0.5 + 1.3, el * 0.5 - 1.3):
            box("elevator_hinge", (ex + (1.8 if ex > 0 else -1.8), ey + oy, DT + 0.18), (1.2, 1.1, 0.14), gd, bevel=0.1)
    # Deck edge / foul lines
    box("foul_line_stbd", (15.35, -8.0, DT + 0.055), (0.32, 72.0, 0.09), line, bevel=0.04)
    box("foul_line_stbd_2", (14.7, 59.0, DT + 0.055), (0.32, 15.0, 0.09), line, rot=(0, 0, math.radians(-16)), bevel=0.04)
    # Small tie-down dots along parking areas would be too fine at 160 px; add two parking "T" marks
    for tx, ty in ((12.8, 12.5), (-13.2, 22.0), (-12.8, -8.0), (11.2, -52.0)):
        box("park_line", (tx, ty, DT + 0.055), (2.2, 0.32, 0.09), line, bevel=0.04)

    # --- Island superstructure on starboard side ---
    ix = 11.0
    # base island block
    loft_rect("island_base", [(-16.0, 3.2, 7.25, 15.0), (-12.5, 3.8, 7.25, 16.0), (4.0, 3.8, 7.25, 16.2),
                              (10.0, 3.25, 7.25, 15.4)], hull_mat, loc=(ix, 0, 0), bevel=0.55, seg=2, chamfer=0.82)
    box("island_base_trim", (ix, -2.5, 11.0), (7.95, 24.8, 0.42), navyd, bevel=0.2)
    for sx in (-1, 1):
        box("island_gallery", (ix + sx * 3.85, -2.5, 12.9), (1.15, 25.0, 0.34), navyd, bevel=0.2)
        for cy in (-11.0, -6.0, 2.0, 6.2):
            cyl("island_liferaft", (ix + sx * 4.15, cy, 11.6), 0.72, 2.7, MATS["white"], axis="Y", verts=14, bevel=0.3)
            cyl("island_liferaft_band", (ix + sx * 4.15, cy, 11.6), 0.77, 0.45, MATS["orange"], axis="Y", verts=14, bevel=0.12)
    # bridge tier
    loft_rect("island_bridge", [(1.2, 3.0, 15.8, 19.2), (9.5, 3.35, 15.8, 19.7)], navyl, loc=(ix, 0, 0),
              bevel=0.45, seg=2, chamfer=0.80)
    box("bridge_window_frame", (ix, 9.62, 18.45), (5.6, 0.42, 1.45), gr, bevel=0.22)
    for wx in (-1.9, 0.0, 1.9):
        box("bridge_window_f", (ix + wx, 9.84, 18.45), (1.58, 0.35, 0.98), MATS["glass_light"], bevel=0.18)
    for sx in (-1, 1):
        box("bridge_window_frame_s", (ix + sx * 3.02, 5.8, 18.45), (0.4, 4.1, 1.4), gr, bevel=0.2)
        box("bridge_window_s", (ix + sx * 3.2, 5.8, 18.45), (0.35, 3.35, 0.98), MATS["glass_light"], bevel=0.18)
        box("bridge_wing", (ix + sx * 4.15, 7.3, 15.95), (2.6, 4.1, 0.34), navyd, bevel=0.25)
        box("bridge_wing_rail", (ix + sx * 5.35, 7.3, 16.42), (0.24, 4.1, 0.65), navyl, bevel=0.1)
        sphere("bridge_wing_lamp", (ix + sx * 5.05, 8.9, 16.55), 0.38, MATS["lamp"] if sx < 0 else MATS["lamp_blue"],
               segs=8, rings=6)
    box("bridge_roof", (ix, 5.3, 19.86), (6.8, 8.8, 0.4), navyd, bevel=0.25)
    for dx_, dy_ in ((-1.55, 4.2), (1.65, 4.2)):
        cyl("satcom_base", (ix + dx_, dy_, 20.25), 0.95, 0.55, gd, verts=14, bevel=0.2)
        sphere("satcom_dome", (ix + dx_, dy_, 20.95), 1.02, MATS["white"], scale=(1, 1, 0.9), segs=16, rings=10)
    # integrated mast tower + radar arrays + rotating air search radar
    loft_rect("island_tower", [(-1.8, 2.45, 20.0, 28.4), (4.8, 2.65, 20.0, 29.2)], navyl, loc=(ix, 0, 0),
              bevel=0.45, seg=2, chamfer=0.60)
    box("tower_radar_frame_f", (ix, 4.86, 25.0), (3.8, 0.5, 5.4), gr, bevel=0.22)
    box("tower_radar_f", (ix, 5.07, 25.0), (3.05, 0.4, 4.62), MATS["radar_face"], bevel=0.18)
    box("tower_radar_frame_r", (ix, -1.84, 25.0), (3.8, 0.5, 5.4), gr, bevel=0.22)
    box("tower_radar_r", (ix, -2.05, 25.0), (3.05, 0.4, 4.62), MATS["radar_face"], bevel=0.18)
    for sx in (-1, 1):
        box("tower_radar_frame_s", (ix + sx * 1.92, 1.5, 25.0), (0.48, 5.0, 5.5), gr,
            rot=(0, -sx * math.radians(11.0), 0), bevel=0.22)
        box("tower_radar_s", (ix + sx * 2.12, 1.5, 25.0), (0.38, 4.25, 4.7), MATS["radar_face"],
            rot=(0, -sx * math.radians(11.0), 0), bevel=0.17)
        box("tower_vent", (ix + sx * 2.3, 0.6, 21.8), (0.6, 2.2, 2.0), gd, bevel=0.25)
    cyl("tower_top", (ix, 1.5, 29.45), 1.85, 0.65, navyd, verts=20, bevel=0.25)
    cyl("tower_radar_post", (ix, 1.5, 30.55), 0.52, 1.8, steel, verts=12, bevel=0.18)
    box("air_radar_back", (ix, 1.5, 31.55), (3.6, 1.45, 1.3), gr, bevel=0.32)
    box("air_radar", (ix, 1.5, 31.55), (8.8, 1.05, 0.95), MATS["radar_face"], bevel=0.32)
    cyl("tower_whip_l", (ix - 2.1, 0.3, 32.3), 0.13, 6.4, steel, verts=6, bevel=0.04)
    cyl("tower_whip_r", (ix + 2.1, 0.3, 31.9), 0.13, 5.2, steel, verts=6, bevel=0.04)
    sphere("tower_lamp", (ix, 5.15, 17.3), 0.36, MATS["lamp"], segs=8, rings=6)
    # funnel behind the tower
    loft_rect("island_funnel", [(-15.6, 1.95, 16.0, 21.2), (-12.0, 2.55, 16.0, 22.4), (-7.0, 2.55, 16.0, 22.4),
                                (-4.4, 2.0, 16.0, 21.3)], navyd, loc=(ix, 0, 0), bevel=0.5, seg=2, chamfer=0.78)
    box("funnel_cap", (ix, -9.8, 22.62), (4.4, 6.9, 0.4), gr, bevel=0.22)
    for ey in (-8.0, -11.6):
        box("funnel_exhaust", (ix, ey, 22.9), (2.8, 2.1, 0.28), MATS["rubber"], bevel=0.14)
    # aft satcom dome on base roof
    cyl("aft_satcom_base", (ix, -14.0, 16.35), 1.05, 0.55, gd, verts=14, bevel=0.2)
    sphere("aft_satcom", (ix, -14.0, 17.05), 1.2, MATS["white"], scale=(1, 1, 0.9), segs=16, rings=10)
    # small mast aft of funnel
    cyl("island_aft_mast", (ix, -15.2, 18.2), 0.35, 4.4, steel, verts=10, bevel=0.12)
    box("island_aft_yard", (ix, -15.2, 19.7), (2.2, 0.3, 0.3), steel, bevel=0.08)
    # CIWS mounts: forward island tip + two quarterdeck corners
    def ciws_group(name, loc, heading=0.0, sc=1.0):
        with _Group(name, loc, (0, 0, -math.radians(heading))) as g:
            g.scale = (sc, sc, sc)
            cyl("ciws_ped", (0, 0, 0.65), 1.75, 1.3, navyd, verts=18, bevel=0.35)
            box("ciws_house", (0, 0, 1.95), (2.9, 3.3, 2.35), navyl, bevel=0.55, seg=2)
            sphere("ciws_dome", (0, 0.1, 3.7), 1.25, MATS["white"], scale=(1, 1, 0.95), segs=16, rings=10)
            box("ciws_gatling", (0, 2.9, 1.9), (0.95, 3.8, 0.95), gr, bevel=0.35)
            cyl("ciws_barrel", (0, 5.4, 1.9), 0.34, 3.4, gun, axis="Y", verts=10, bevel=0.14)
    ciws_group("ciws_fwd", (ix - 0.1, 12.2, DT - 0.02), 0.0, 0.9)
    ciws_group("ciws_stbd_aft", (14.5, -51.5, DT - 0.02), 180.0, 0.86)
    ciws_group("ciws_port_fwd", (-13.3, 34.5, DT - 0.02), 0.0, 0.86)
    # Deck crane just aft of the island
    cyl("crane_post", (14.7, -24.0, DT + 1.4), 0.52, 2.9, steel, verts=12, bevel=0.18)
    _cyl_quat("crane_boom", (13.9, -27.8, DT + 3.6), 0.32, 10.5, gr, Vector((-0.2, -1.0, 0.28)), verts=10, bevel=0.14)
    box("crane_base", (14.7, -24.0, DT + 0.35), (2.4, 2.6, 0.75), navyd, bevel=0.3)
    cyl("crane_cable", (13.5, -33.0, DT + 2.4), 0.1, 3.2, MATS["steel_dark"], verts=6, bevel=0.03)

    # --- Parked carrier air wing and deck vehicles ---
    jet_z = DT + 0.96
    mini_jet("jet_bow", (4.45, 62.2, jet_z), 0.0, 0.95, MATS["jet_light"], MATS["jet_dark"])
    mini_jet("jet_stbd", (10.35, 25.3, jet_z), 16.0, 0.95, MATS["jet_light"], MATS["jet_dark"])
    mini_jet("jet_port", (-9.2, 9.5, jet_z), 338.0, 0.95, MATS["jet_light"], MATS["jet_dark"])
    mini_jet("jet_angled", (-2.05, -46.5, jet_z), 353.0, 0.95, MATS["jet_light"], MATS["jet_dark"])
    mini_jet("jet_stbd_aft", (11.9, -9.0, jet_z), 30.0, 0.95, MATS["jet_dark"], MATS["graphite"])
    mini_tug("tug_a", (5.1, -22.0, DT + 0.25), 10.0, MATS["deck_vehicle"])
    mini_tug("tug_b", (12.2, 48.0, DT + 0.25), 350.0, MATS["white"])
    mini_tug("tug_c", (-12.4, -52.0, DT + 0.25), 90.0, MATS["deck_vehicle"])
    # Bilge keel / propeller shafts hint under stern
    for sx in (-1, 1):
        cyl("shaft_fairing", (sx * 6.0, -68.5, 2.0), 1.0, 12.0, navyd, axis="Y", verts=12, r2=0.6, bevel=0.25)
    # Forecastle rail / bow jackstaff for scale
    cyl("bow_jackstaff", (0.0, 75.9, DT + 2.025), 0.2, 4.05, steel, verts=8, bevel=0.06)
    sphere("bow_light", (0.0, 75.9, DT + 4.15), 0.38, MATS["lamp"], segs=8, rings=6)


def build_submarine():
    hullc = MATS["hull_sub"]
    light = MATS["sub_light"]
    dark = MATS["sub_dark"]
    gr = MATS["graphite"]
    gd = MATS["graphite_dark"]
    steel = MATS["steel_dark"]
    gun = MATS["gunmetal"]
    bronze = MATS["bronze"]

    # Teardrop pressure hull (surfaced)
    secs = [(74.0, 0.2, 0.2, 7.4), (72.0, 1.9, 2.2, 7.4), (68.0, 3.9, 4.5, 7.4),
            (62.0, 5.6, 6.3, 7.4), (53.0, 6.7, 7.1, 7.4), (40.0, 7.2, 7.4, 7.4),
            (20.0, 7.35, 7.5, 7.5), (-10.0, 7.3, 7.45, 7.5), (-35.0, 6.8, 7.0, 7.6),
            (-52.0, 5.6, 5.9, 7.8), (-62.0, 3.6, 4.0, 8.2), (-68.0, 2.2, 2.8, 8.8),
            (-71.0, 1.6, 2.2, 9.2)]
    loft_round("hull", secs, hullc, n=24)
    # Composite sonar dome fairing at the bow (slightly proud of the hull)
    dome = [(74.25, 0.25, 0.25, 7.4), (72.0, 2.04, 2.34, 7.4), (68.0, 4.05, 4.66, 7.4),
            (63.0, 5.42, 6.1, 7.4), (59.0, 6.1, 6.78, 7.4)]
    loft_round("sonar_dome", dome, light, n=24)
    # Casing / deck ridge along the top
    casing = [(52.0, 0.6, 0.22, 14.45), (46.0, 1.6, 0.36, 14.72), (32.0, 2.15, 0.45, 14.92),
              (5.0, 2.35, 0.48, 14.98), (-25.0, 2.0, 0.44, 14.85), (-44.0, 1.35, 0.36, 14.5),
              (-56.0, 0.65, 0.25, 13.9)]
    loft_round("casing", casing, hullc, n=14)
    # deck hatches and access panels
    for hy, hz, hr in ((41.5, 14.86, 1.45), (10.0, 15.02, 1.3), (-8.0, 14.98, 1.55), (-28.0, 14.92, 1.25),
                       (-43.0, 14.72, 1.05)):
        cyl("deck_hatch_ring", (0.0, hy, hz + 0.05), hr + 0.32, 0.25, gr, verts=18, bevel=0.1)
        cyl("deck_hatch", (0.0, hy, hz + 0.2), hr, 0.28, light, verts=18, bevel=0.16)
        box("hatch_handle", (0.0, hy + hr * 0.25, hz + 0.38), (hr * 0.7, 0.32, 0.22), gr, bevel=0.08)
    # small bollards / cleats along casing edges
    for py, pz in ((40.0, 14.8), (28.0, 14.95), (12.0, 15.0), (-12.0, 14.95), (-25.0, 14.86), (-36.0, 14.7)):
        for sx in (-1, 1):
            cyl("cleat", (sx * 2.55, py, pz + 0.2), 0.26, 0.7, gd, verts=8, bevel=0.1)

    # Flank sonar arrays (long lighter panels on both sides)
    for sx in (-1, 1):
        box("flank_array", (sx * 7.28, -3.0, 7.25), (0.55, 38.0, 2.1), light, bevel=0.35, seg=2)
        box("flank_array_band", (sx * 7.52, -3.0, 8.55), (0.3, 38.0, 0.3), gd, bevel=0.08)
        box("flank_array_band2", (sx * 7.52, -3.0, 5.95), (0.3, 38.0, 0.3), gd, bevel=0.08)
        # hull-side limber holes / drainage slots near stern
        for i in range(4):
            box("limber_slot", (sx * 5.75 + sx * i * 0.05, -42.0 - i * 4.2, 6.5 - i * 0.2), (0.28, 1.8, 0.55),
                gd, bevel=0.12)
        # retractable bow plane fairing
        box("bow_plane_fairing", (sx * 6.55, 52.0, 6.5), (0.85, 5.0, 0.75), light, bevel=0.3)

    # ---- Sail / fin ----
    plan = [(0.0, 32.0), (1.35, 29.6), (2.0, 24.5), (2.05, 17.0), (1.5, 11.5), (0.0, 8.8),
            (-1.5, 11.5), (-2.05, 17.0), (-2.0, 24.5), (-1.35, 29.6)]
    def scaled(plan_pts, s, dy=0.0, yoff=20.5):
        return [(x * s, yoff + (y - yoff) * s + dy) for x, y in plan_pts]
    rings = []
    for z, s, dy in ((13.3, 1.06, 0.0), (15.5, 1.0, 0.0), (21.0, 0.88, -0.5), (24.0, 0.76, -1.0), (25.2, 0.64, -1.6)):
        rings.append([(x, y, z) for x, y in scaled(plan, s, dy, 20.3)])
    loft_rings("sail", rings, light, bevel=0.85, seg=3)
    # Sail top fairing / bridge cockpit cap
    box("sail_cap", (0.0, 19.7, 25.32), (1.45, 11.8, 0.55), MATS["sub_hull"], bevel=0.35, seg=2)
    box("sail_cap_dark", (0.0, 22.9, 25.62), (0.9, 3.4, 0.26), gd, bevel=0.15)
    # Fairwater planes on the sail
    for sx in (-1, 1):
        plate_xy("fairwater_plane", [(sx * 1.45, 23.3), (sx * 6.5, 21.6), (sx * 6.5, 18.7), (sx * 1.45, 17.3)],
                 (0, 0, 20.6), 0.55, light, bevel=0.3, seg=2)
        box("fairwater_tip", (sx * 6.45, 20.15, 20.6), (0.45, 3.1, 0.66), hullc, bevel=0.2)
    # Sail leading-edge sonar / windows strip
    box("sail_leading_edge", (0.0, 29.6, 20.1), (1.25, 2.8, 0.5), gd, rot=(math.radians(48), 0, 0), bevel=0.22)
    for sx in (-1, 1):
        box("sail_handrail", (sx * 1.75, 15.0, 21.4), (0.2, 6.2, 0.2), gd, rot=(math.radians(14), 0, 0), bevel=0.06)

    # Masts and sensors on the sail top (z = 25.5+)
    # attack periscope
    cyl("periscope_1", (-0.5, 23.2, 28.25), 0.33, 6.2, hullc, verts=12, bevel=0.12)
    box("periscope_1_head", (-0.5, 23.5, 31.4), (0.72, 1.55, 0.62), light, bevel=0.24)
    box("periscope_1_glass", (-0.5, 24.3, 31.45), (0.5, 0.25, 0.38), MATS["glass_light"], bevel=0.08)
    # search / optronic periscope
    cyl("periscope_2", (0.55, 21.3, 27.55), 0.3, 4.9, hullc, verts=12, bevel=0.12)
    box("periscope_2_head", (0.55, 21.55, 30.05), (0.66, 1.25, 0.58), light, bevel=0.24)
    cyl("periscope_2_lens", (0.55, 22.2, 30.08), 0.2, 0.26, MATS["glass_light"], axis="Y", verts=10, bevel=0.06)
    # radar / ESM mast with yard and dome
    cyl("esm_mast", (0.0, 17.6, 28.25), 0.46, 6.2, hullc, verts=12, bevel=0.14)
    box("esm_yard", (0.0, 17.6, 31.25), (3.2, 0.42, 0.4), steel, bevel=0.12)
    sphere("esm_dome", (0.0, 17.6, 31.75), 0.62, light, scale=(1, 1, 0.8), segs=12, rings=8)
    box("esm_panel", (0.0, 18.2, 29.4), (0.9, 0.65, 1.2), gr, bevel=0.22)
    # snorkel / ESM mast at rear of sail
    cyl("snorkel_mast", (-0.55, 13.8, 27.55), 0.38, 4.9, hullc, verts=12, bevel=0.14)
    box("snorkel_head", (-0.55, 13.8, 30.15), (1.0, 2.1, 0.75), gd, bevel=0.28)
    box("snorkel_cap", (-0.55, 13.8, 30.68), (0.72, 1.6, 0.3), light, bevel=0.15)
    # whip antennas + navigation light
    cyl("whip_1", (0.85, 26.5, 29.6), 0.15, 7.6, steel, verts=6, bevel=0.04)
    cyl("whip_2", (-0.95, 26.2, 29.2), 0.13, 6.4, steel, verts=6, bevel=0.04)
    sphere("sail_nav_light", (0.0, 18.0, 26.05), 0.34, MATS["lamp"], segs=8, rings=6)

    # ---- Stern control surfaces ----
    # horizontal stern planes
    for sx in (-1, 1):
        plate_xy("stern_plane", [(sx * 2.2, -50.5), (sx * 17.3, -57.2), (sx * 18.3, -60.5),
                                 (sx * 16.8, -63.0), (sx * 2.2, -60.0)], (0, 0, 7.75), 0.72, light,
                 bevel=0.4, seg=2)
        box("stern_plane_tip", (sx * 17.6, -60.2, 7.75), (0.55, 4.4, 0.86), hullc, bevel=0.22)
    # upper and lower rudders
    prism_yz("upper_rudder", [(-50.0, 13.0), (-56.8, 20.5), (-63.0, 20.3), (-62.5, 11.6), (-56.5, 10.0)],
             1.35, light, bevel=0.42, seg=2)
    prism_yz("lower_rudder", [(-52.0, 4.4), (-57.0, -2.2), (-63.0, -2.2), (-62.8, 5.2), (-56.5, 6.3)],
             1.35, light, bevel=0.42, seg=2)
    box("rudder_cap_top", (0.0, -60.5, 20.4), (1.55, 3.0, 0.55), hullc, bevel=0.22)
    # Towed array fairing on the upper stern casing
    cyl("towed_array", (0.8, -46.5, 15.2), 0.5, 21.0, light, axis="Y", verts=12, bevel=0.22)

    # ---- Propeller shroud, hub and 7-blade screw ----
    pz = 9.25
    tube_ring("prop_shroud", (0.0, -68.2, pz), 5.65, 5.05, 4.4, light, axis="Y", verts=30, bevel=0.38, seg=2)
    tube_ring("prop_shroud_face", (0.0, -70.38, pz), 5.65, 4.35, 0.35, hullc, axis="Y", verts=30, bevel=0.12)
    cyl("prop_hub", (0.0, -69.0, pz), 1.62, 5.4, gd, axis="Y", verts=18, bevel=0.35)
    cyl("prop_spinner", (0.0, -72.35, pz), 1.62, 2.8, bronze, axis="Y", verts=18, r2=0.28, bevel=0.2)
    for bi in range(7):
        a = 2.0 * math.pi * bi / 7.0 + 0.2
        r = 3.35
        px = math.cos(a) * r
        pzz = pz + math.sin(a) * r
        box("prop_blade", (px, -69.15, pzz), (3.25, 0.36, 2.35), bronze, rot=(0, -a, 0), bevel=0.24, seg=2)
        # skew each blade slightly by adding a tilted tip block
        tx, tzz = math.cos(a + 0.35) * 4.25, pz + math.sin(a + 0.35) * 4.25
        box("prop_tip", (tx, -69.15, tzz), (1.15, 0.3, 1.7), bronze, rot=(0, -(a + 0.35), 0), bevel=0.2, seg=1)
    # stern cone fairing between hull and prop hub
    cyl("stern_cone", (0.0, -66.3, pz), 2.25, 3.2, hullc, axis="Y", verts=18, r2=1.55, bevel=0.3)

    # Bow plane slots / torpedo tube shutters (subtle)
    for sx, yy, zz in ((-1, 58.0, 10.0), (1, 58.0, 10.0), (-1, 55.0, 5.2), (1, 55.0, 5.2)):
        box("tube_shutter", (sx * 4.2, yy, zz), (1.1, 4.6, 1.25), gd,
            rot=(0, sx * math.radians(32), 0), bevel=0.35)
    # Navigation lights on bow / stern
    sphere("bow_nav_light", (0.0, 70.2, 12.5), 0.32, MATS["lamp"], segs=8, rings=6)
    sphere("stern_nav_light", (0.0, -65.8, 12.9), 0.3, MATS["lamp_blue"], segs=8, rings=6)
    # sacrificial zinc anodes / small hull plates
    for sx in (-1, 1):
        for yy in (-20.0, 5.0, 28.0):
            box("hull_plate", (sx * 7.2, yy, 11.5), (0.4, 5.2, 2.4), hullc,
                rot=(0, sx * math.radians(36), 0), bevel=0.25)


# Type key -> builder function
BUILDERS = {
    "mbt": build_mbt,
    "ifv": build_ifv,
    "spg": build_spg,
    "mlrs": build_mlrs,
    "sam": build_sam,
    "truck": build_truck,
    "fighter": build_fighter,
    "heli": build_heli,
    "frigate": build_frigate,
    "carrier": build_carrier,
    "submarine": build_submarine,
}


# ---------------------------------------------------------------------------
# Scene setup, framing and rendering
# ---------------------------------------------------------------------------
def setup_camera_and_lights(sc, samples=32):
    sc.render.engine = "BLENDER_EEVEE"
    sc.render.resolution_x = 160
    sc.render.resolution_y = 160
    sc.render.resolution_percentage = 100
    sc.render.film_transparent = True
    sc.render.image_settings.file_format = "PNG"
    sc.render.image_settings.color_mode = "RGBA"
    sc.render.image_settings.color_depth = "8"
    sc.render.image_settings.compression = 15
    sc.render.fps = 24
    sc.render.use_file_extension = True
    sc.view_settings.view_transform = "AgX"
    sc.view_settings.look = "AgX - Punchy"
    sc.view_settings.exposure = 0.08
    sc.view_settings.gamma = 1.0

    ee = sc.eevee
    ee.taa_render_samples = samples
    ee.use_shadows = True
    ee.shadow_ray_count = 2
    ee.shadow_step_count = 6
    ee.shadow_resolution_scale = 1.0
    ee.use_raytracing = True
    ee.ray_tracing_method = "SCREEN"
    ee.ray_tracing_options.resolution_scale = "1"
    ee.ray_tracing_options.screen_trace_thickness = 0.35
    ee.use_fast_gi = True
    ee.fast_gi_distance = 28.0
    ee.fast_gi_quality = 0.5
    ee.fast_gi_resolution = "2"
    ee.fast_gi_ray_count = 2
    ee.fast_gi_step_count = 8
    ee.use_overscan = True
    ee.overscan_size = 4.0

    # World: cool, soft ambient fill (camera background remains transparent)
    world = bpy.data.worlds.new("World")
    sc.world = world
    world.use_nodes = True
    bg = world.node_tree.nodes.get("Background")
    bg.inputs["Color"].default_value = (0.115, 0.14, 0.175, 1.0)
    bg.inputs["Strength"].default_value = 0.82

    # Camera: orthographic, 52 degrees elevation, fixed azimuth (from -Y)
    camd = bpy.data.cameras.new("Camera")
    camd.type = "ORTHO"
    camd.ortho_scale = 160.0
    camd.clip_start = 1.0
    camd.clip_end = 1500.0
    cam = bpy.data.objects.new("Camera", camd)
    sc.collection.objects.link(cam)
    sc.camera = cam
    el = math.radians(52.0)
    cam.rotation_euler = (math.radians(90.0) - el, 0.0, 0.0)

    # Key sun: warm, from upper-left of frame and toward the viewer
    keyd = bpy.data.lights.new("Key", "SUN")
    keyd.energy = 4.2
    keyd.color = (1.0, 0.86, 0.70)
    keyd.angle = math.radians(9.0)
    key = bpy.data.objects.new("Key", keyd)
    sc.collection.objects.link(key)
    key.rotation_euler = Vector((0.62, 0.52, -0.86)).normalized().to_track_quat("-Z", "Y").to_euler()

    # Fill sun: cool, from lower-right, no shadow for clean readable form shading
    filld = bpy.data.lights.new("Fill", "SUN")
    filld.energy = 1.85
    filld.color = (0.48, 0.66, 1.0)
    filld.angle = math.radians(35.0)
    filld.use_shadow = False
    fill = bpy.data.objects.new("Fill", filld)
    sc.collection.objects.link(fill)
    fill.rotation_euler = Vector((-0.70, -0.35, -0.62)).normalized().to_track_quat("-Z", "Y").to_euler()

    # Rim sun: cool-neutral from behind/above to separate silhouettes from terrain
    rimd = bpy.data.lights.new("Rim", "SUN")
    rimd.energy = 1.3
    rimd.color = (0.66, 0.78, 1.0)
    rimd.angle = math.radians(18.0)
    rimd.use_shadow = False
    rim = bpy.data.objects.new("Rim", rimd)
    sc.collection.objects.link(rim)
    rim.rotation_euler = Vector((0.15, -0.78, -0.60)).normalized().to_track_quat("-Z", "Y").to_euler()

    return cam, el


def compute_union_bounds(sc, cam, el, dirs):
    dg = bpy.context.evaluated_depsgraph_get()
    sx_min = sy_min = 1e9
    sx_max = sy_max = -1e9
    saved = ROOT.rotation_euler.z
    for k in range(dirs):
        ROOT.rotation_euler = (0.0, 0.0, -2.0 * math.pi * k / dirs)
        bpy.context.view_layer.update()
        dg = bpy.context.evaluated_depsgraph_get()
        for obj in sc.objects:
            if obj.type != "MESH" or obj.name.startswith("contact_shadow") or obj.hide_render:
                continue
            # skip objects outside ROOT hierarchy (none expected)
            eo = obj.evaluated_get(dg)
            mw = eo.matrix_world
            for c in eo.bound_box:
                p = mw @ Vector(c)
                # screen coords in world units: X = p.x, V = up . p
                x = p.x
                v = p.y * math.sin(el) + p.z * math.cos(el)
                sx_min = min(sx_min, x); sx_max = max(sx_max, x)
                sy_min = min(sy_min, v); sy_max = max(sy_max, v)
    ROOT.rotation_euler.z = saved
    bpy.context.view_layer.update()
    return sx_min, sx_max, sy_min, sy_max


def frame_camera(cam, el, bounds, margin_px, v_nudge_px=0.0, dist=420.0):
    sx_min, sx_max, sy_min, sy_max = bounds
    span_x = sx_max - sx_min
    span_y = sy_max - sy_min
    span = max(span_x, span_y)
    ortho = span * 160.0 / (160.0 - 2.0 * margin_px)
    px = ortho / 160.0
    cx = (sx_min + sx_max) * 0.5
    cv = (sy_min + sy_max) * 0.5 + v_nudge_px * px
    # Point on the view-centre plane with right-coordinate cx and up-coordinate cv
    up = Vector((0.0, math.sin(el), math.cos(el)))
    right = Vector((1.0, 0.0, 0.0))
    look = Vector((0.0, math.cos(el), -math.sin(el)))
    target = right * cx + up * cv
    cam.location = target - look * dist
    cam.data.ortho_scale = ortho
    cam.data.clip_start = 1.0
    cam.data.clip_end = 2000.0


def render_unit(sc, cam, key, dirs, label, margin, nudge, out_dir, only_dirs=None, samples=32):
    t0 = time.time()
    sc = reset_scene()
    build_materials()
    cam, el = setup_camera_and_lights(sc, samples=samples)
    builder = BUILDERS[key]
    builder()
    bpy.context.view_layer.update()
    bounds = compute_union_bounds(sc, cam, math.radians(52.0), dirs)
    frame_camera(cam, math.radians(52.0), bounds, margin, nudge)
    sx0, sx1, sy0, sy1 = bounds
    print(f"[unit] {key}: span_x={sx1 - sx0:.1f} span_v={sy1 - sy0:.1f} ortho={cam.data.ortho_scale:.2f} "
          f"build={time.time() - t0:.2f}s", flush=True)
    todo = list(range(dirs)) if only_dirs is None else [d for d in only_dirs if 0 <= d < dirs]
    for k in todo:
        ROOT.rotation_euler = (0.0, 0.0, -2.0 * math.pi * k / dirs)
        bpy.context.view_layer.update()
        sc.render.filepath = os.path.join(out_dir, f"{key}_{k:02d}.png")
        bpy.ops.render.render(write_still=True)
    print(f"[unit] {key}: rendered {len(todo)} frame(s) in {time.time() - t0:.1f}s", flush=True)


def parse_args():
    argv = sys.argv
    if "--" in argv:
        argv = argv[argv.index("--") + 1:]
    else:
        argv = []
    ap = argparse.ArgumentParser(description="Render REDLINE unit miniatures")
    ap.add_argument("--out", default="/private/var/folders/ht/5mw6qmvn7xl0m5w82hhyz7_40000gn/T/opencode/redline-units/renders_all",
                    help="output directory for individual PNGs")
    ap.add_argument("--only", default="", help="comma-separated type keys (default: all)")
    ap.add_argument("--dirs", default="", help="comma-separated heading indices (default: all)")
    ap.add_argument("--samples", type=int, default=32, help="Eevee TAA render samples")
    return ap.parse_args(argv)


def main():
    args = parse_args()
    os.makedirs(args.out, exist_ok=True)
    wanted = [s.strip() for s in args.only.split(",") if s.strip()]
    dirs_filter = [int(s) for s in args.dirs.split(",") if s.strip()] if args.dirs else None
    sc = bpy.context.scene
    for key, dirs, label, margin, nudge in TYPE_SPECS:
        if key not in BUILDERS:
            continue
        if wanted and key not in wanted:
            continue
        render_unit(sc, None, key, dirs, label, margin, nudge, args.out, dirs_filter, args.samples)


if __name__ == "__main__":
    main()
