# REDLINE — equipment hero renders

Original, procedurally generated equipment illustrations for the Military Command Center's
Equipment Designer and Armory, rendered headless in Blender 5.2.3 LTS (Eevee) and packed with
`sharp`.

**Licence:** all models, materials and renders in this folder are original procedural work created
for REDLINE by `render-equipment.py` and the reusable builders in `render-units.py` (no external
models, textures, fonts or images are loaded). Project-owned / CC0.

## Outputs

| Location | Description |
| --- | --- |
| `art/military/renders/*.png` (master) | 12 transparent 1600 × 900 RGBA hero renders (git-tracked masters, ~11 MB) |
| `web/public/assets/military/*.webp` (runtime) | 1024 × 576 WebP, quality 82 / alphaQuality 90, ~272 KiB total |
| `web/public/assets/military/manifest.json` | Asset manifest: key, file, family, label, branch, equipment categories, dimensions |
| `web/src/ui/military/common.tsx` | `ART_KEYS`, `EQUIPMENT_ART` and `artKeyForCategory()` map simulation categories to art keys |

## Art keys

| Key | Family | Branch | Categories | Master subject |
| --- | --- | --- | --- | --- |
| `mbt` | ground | army | `equipment.mbt` | Main battle tank — 3/4 view |
| `ifv` | ground | army | `equipment.ifv`, `equipment.apc` | Infantry fighting vehicle — 3/4 view |
| `spg` | ground | army | `equipment.spg` | Self-propelled howitzer — 3/4 view |
| `mlrs` | ground | army | `equipment.mlrs` | Rocket artillery truck — 3/4 view |
| `sam` | ground | army | `equipment.sam` | Mobile air-defence vehicle — 3/4 view |
| `truck` | ground | army | `equipment.truck` | Logistics truck — 3/4 view |
| `rifle` | ground | army | `equipment.rifle` | Small-arms crates and service rifles — 3/4 view |
| `fighter` | air | air | `equipment.fighter` | Multirole fighter — 3/4 view |
| `heli` | air | air | `equipment.helicopter` | Attack helicopter — 3/4 view |
| `frigate` | naval | navy | `equipment.frigate` | Guided-missile frigate — 3/4 broadside |
| `carrier` | naval | navy | `equipment.carrier` | Aircraft carrier — 3/4 broadside |
| `submarine` | naval | navy | `equipment.submarine` | Attack submarine — surfaced 3/4 view |

The 11 vehicle/aircraft/vessel models are the same procedural models used by the unit miniature
atlas (`render-units.py`), re-rendered at 1600 × 900 from a lower 20°–32° elevation for a
technical-illustration profile rather than the atlas's 52° miniature view. The `rifle` hero adds
a small-arms depot still life built from the same primitives and palette inside
`render-equipment.py`.

## Regeneration

Requirements: Blender 5.2 LTS at `/opt/homebrew/bin/blender`, Node 20+, `sharp` installed in the
repo root `node_modules`. Run from the repository root.

```bash
# 1. Render all 12 masters (default: art/military/renders, 1600×900, 32 samples)
/opt/homebrew/bin/blender -b --factory-startup \
  --python web/scripts/assets/render-equipment.py -- \
  --out art/military/renders --samples 48 --width 1600 --height 900

# Partial render: --only mbt,fighter,rifle
# 2. Convert to runtime WebP and write the manifest
node web/scripts/assets/pack-equipment.mjs
```

`render-equipment.py` imports `render-units.py` via `importlib` (no edits to the atlas pipeline),
reuses its scene reset, materials, lights and camera helpers, auto-frames each subject over its
turntable using `frame_hero`, and writes one transparent PNG per key. `pack-equipment.mjs` fits
each master into 1024 × 576 on a transparent canvas and writes `manifest.json`; it fails if a
master is missing.

## Notes / limits

- No text, flags, numbers or copied insignia are baked into the artwork.
- The runtime WebP files are lazy: they are requested only when the Military Command Center chunk
  is loaded, so they do not count against the app-shell bundle gate.
- Equipment families currently share one illustration per platform family: no layered per-module
  geometry swap, no alternate angles and no dedicated hulls for every listed real-world class
  (light tanks, UAVs, destroyers, corvettes, transports). Those remain documented content/art
  limitations; variants are represented by live module hotspots, derived stats and revision
  models from the simulation.
