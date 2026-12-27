# REDLINE — unit miniature atlas

Original, procedurally generated 3D miniatures for every REDLINE unit class, rendered headless in
Blender 5.2.3 LTS (Eevee) and packed with `sharp`.

**Licence:** all models, materials and renders in this folder are original procedural work created
for REDLINE by `render-units.py` (no external models, textures, fonts or images). Project-owned / CC0.

## Outputs (`web/public/assets/units/`)

| File | Description |
| --- | --- |
| `units.webp` | 16 × 9 cell atlas, 2560 × 1440 px, RGBA (quality 92, alphaQuality 100), ~493 KiB |
| `units.json` | Atlas contract: cell size, grid, type offsets/directions/labels |
| `preview.png` | 1408 × 996 labelled contact sheet (136 tiles decoded from the final WebP, one type per row) for review |

### Atlas contract

- Cell size **160 × 160 px**, fully transparent background, `cell index = row * 16 + col`, row-major.
- **Direction:** `dir 0` = nose/bow pointing straight **up (north)**; headings advance **clockwise**
  (`dir k` = `360 / dirs * k` degrees). 16-dir types: `dir 4` = east/right. 8-dir types: `dir 2` = east/right.
- **Camera:** orthographic oblique 3/4 view at 52° elevation, identical for every frame/type; the model
  rotates on a turntable while camera and lights stay fixed. Warm key light from upper-left, cool fill
  from lower-right, cool rim light, soft ambient.
- **Framing:** each type is auto-fitted to a fixed maximum sprite extent (130 px for ground vehicles,
  aircraft and helicopter; 144 px for ships) and centred on the union bounding box across all headings,
  leaving 7–28 px of transparent padding. Nothing touches a cell edge.

| Type | Offset | Dirs | Cells | Label |
| --- | ---: | ---: | --- | --- |
| `mbt` | 0 | 16 | 0–15 | Main Battle Tank |
| `ifv` | 16 | 16 | 16–31 | Infantry Fighting Vehicle |
| `spg` | 32 | 16 | 32–47 | Self-Propelled Howitzer |
| `mlrs` | 48 | 16 | 48–63 | Rocket Artillery Truck |
| `sam` | 64 | 16 | 64–79 | Mobile Air-Defence System |
| `truck` | 80 | 16 | 80–95 | Military Logistics Truck |
| `fighter` | 96 | 8 | 96–103 | Multirole Fighter |
| `heli` | 104 | 8 | 104–111 | Attack Helicopter |
| `frigate` | 112 | 8 | 112–119 | Guided-Missile Frigate |
| `carrier` | 120 | 8 | 120–127 | Aircraft Carrier |
| `submarine` | 128 | 8 | 128–135 | Attack Submarine |
| _(blank)_ | 136 | — | 136–143 | Reserved / transparent |

## Model list (all built from `bpy` primitives, lofts, bevel/weighted-normal modifiers and procedural materials)

- **MBT** — tracked hull with sloped glacis, side skirts, ERA brick arrays, 7 road wheels/sprocket/idler,
  wedge turret with cheek ERA, bustle rack and stowage, 120 mm-style gun with thermal sleeve, bore
  evacuator and muzzle brake, cupola/hatches/sights, smoke dischargers, antennae, contact shadow.
- **IFV** — tall tracked troop hull with rear ramp and vision blocks, ERA tiles, compact turret with long
  autocannon and muzzle device, twin ATGM launch tubes with seeker glints, optics, smoke launchers.
- **SPG** — tracked 155 mm self-propelled howitzer: rear turret with bustle/stowage, very long gun with
  bore evacuator and double-baffle muzzle brake, lowered recoil spade, travel lock, roof hatches/sights.
- **MLRS** — armoured 8×8 launcher truck: faceted cab with windscreen/side glass, roof markers, four axles
  with detailed wheels, stabiliser jacks, elevated armoured launch pod with six rocket tubes (2×3),
  roof ribs and blast deflector.
- **SAM** — tracked mobile air-defence vehicle: turret with large tilted phased-array acquisition radar
  (grid face), tracking radar dish, two stacks of missile canisters per side (angled 33°), EO balls,
  smoke dischargers, antennae.
- **Truck** — 6×6 logistics truck: cab with split windscreen, mirrors, roof marker lamps and exhaust
  stack, ribbed canvas canopy with ties and rolled rear curtain, stowage lockers, fuel tanks, spare detail.
- **Fighter** — blended lofted fuselage, radome, framed bubble canopy, LERX, swept wings with dihedral and
  flaperon/leading-edge accents, canted twin tails, stabilators, ventral fins, twin afterburner nozzles
  with petals and warm cores, intakes, pylons, four underwing missiles and wingtip missiles.
- **Heli** — attack helicopter: tandem stepped glass cockpits with frames, nose sensor ball, chin gun,
  engine nacelles, stub wings with 7-tube rocket pods and quad ATGM racks, tail fin/stabilator/tail rotor,
  mast-mounted radar dome, and four semi-transparent main-rotor blades.
- **Frigate** — flared hull with rising bow, aft flight deck with helipad ring, hangar with twin doors,
  midship deckhouse with angled anti-ship missile canisters, bridge with window band and bridge wings,
  faceted integrated mast with four AESA arrays and rotating radar bar, funnel, forward VLS farm (12 cells),
  stealth cupola deck gun, CIWS, RHIBs, liferafts, portholes and lamps.
- **Carrier** — full-length angled flight deck with landing strip, centreline/edge markings and arresting
  wires, two bow catapults with jet blast deflectors, three deck-edge elevators, island superstructure with
  bridge, four-face radar mast, funnel, satcom domes and CIWS, plus five parked mini jets and three deck tugs,
  weapon sponsons and anchor details.
- **Submarine** — surfaced teardrop hull with lighter bow sonar dome, casing/hatches, flank arrays, sail
  with fairwater planes and six masts/sensors, stern planes and rudders, bronze seven-blade propeller in a
  shroud, and navigation lamps. No wake.

## Regeneration

Requirements: Blender 5.2 LTS at `/opt/homebrew/bin/blender`, Node 20+, `sharp` installed in the repo
root `node_modules`. Run from the repository root.

```bash
# 1. Render 136 PNGs (160x160 RGBA, 32 TAA samples) into scratch.
#    Default --out: /private/var/folders/ht/5mw6qmvn7xl0m5w82hhyz7_40000gn/T/opencode/redline-units/renders_all
/opt/homebrew/bin/blender -b --factory-startup \
  --python web/scripts/assets/render-units.py -- --samples 32

# 2. Validate, compose the atlas + JSON + labelled preview.
#    Defaults: --src = scratch renders above, --out = web/public/assets/units, --quality 92
node web/scripts/assets/pack-units.mjs
```

Useful partial-render flags: `--only mbt,sam,fighter --dirs 0,4,8,12 --samples 24 --out <dir>`
(use matching `--src <dir>` for packing). A full render takes ~1m45s on the reference Mac; packing and
building the preview from the final WebP take ~50s. `pack-units.mjs` fails if any of the 136 renders is missing, wrong-sized, empty, touches a
cell border, leaves a populated cell empty in the WebP, or leaks pixels into cells 136–143; it warns if
`units.webp` exceeds the 1.2 MB budget (current size ~493 KiB).

## Implementation notes / caveats

- **Shading:** AgX view transform with the `AgX - Punchy` look, exposure +0.08; warm key sun (4.2), cool
  fill sun (1.85, no shadow), cool rim sun (1.3), ambient world 0.82. The world lights the scene but the
  film is transparent, so backgrounds are pure alpha.
- **Ground shadows:** ground vehicles bake a soft elliptical **contact shadow** into their cell (a
  blended-alpha card parented to the turntable). It is part of the sprite alpha, subtle, and rotates
  with the heading; it adds ~8 px to the shadow-inclusive bounding box. Aircraft and ships have no
  baked shadow or wake.
- **Helicopter rotors:** the main and tail rotors use four **semi-transparent blades** (alpha 0.74/0.86)
  with light tip bands; no opaque blur disc is rendered (`ROTOR_DISC = False`) because the disc read as a
  muddy halo at 160 px. Blades do not cast shadows on the airframe.
- **Semi-transparent pixels:** rotor blades are stored as straight alpha in the WebP like the rest of
  the atlas; the renderer should draw sprites with normal source-over alpha blending.
- **Submarine** is modelled surfaced (complete hull visible with bronze screw), not clipped at a
  waterline. Aircraft are clean/in-flight (no deployed landing gear); carrier mini jets sit on the deck.
- **No text, flags, numbers or insignia** appear in any sprite. Carrier deck markings are purely generic
  lines and shapes.
- **Preview** shows 11 unit rows × 16 columns (headings 0–15; 8-dir types leave columns 8–15 dashed), so
  the rows are a review aid and do not mirror the atlas row boundaries: in the atlas, `fighter`/`heli`
  share atlas row 6, `frigate`/`carrier` share row 7, and `submarine` occupies the left half of row 8
  with cells 136–143 blank.

## Source files

- `web/scripts/assets/render-units.py` — scene setup, 11 model builders, framing, render loop.
- `web/scripts/assets/pack-units.mjs` — validation, atlas composition, WebP/JSON output, preview sheet.
- `web/scripts/assets/UNITS.md` — this file.
