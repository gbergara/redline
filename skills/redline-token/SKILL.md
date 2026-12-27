---
name: redline-token
description: Use when adding or editing a Redline unit token or map symbol — one TOKENS shape table (120×72), five renderers, and the live Token Lab must stay in sync.
---
# Unit token (TOKENS → 5 renderers)

## Rules
- A token is one entry in web/src/tokens: shapes in a 120×72 box centred at (60, 36), ink #0b1016, 2.2-unit outline,
  three flat tones per faction (body / shade / accent), no gradients, readable at 24 px.
- The same TOKENS table feeds inline SVG, SVG.js 3, PixiJS v8, Two.js and the Three.js toon rig; never fork geometry.
- Faction palettes swap body, shade and accent only — never shape.
- Motion is one idle loop per domain (ground bob, sea wake, air afterburner) and respects prefers-reduced-motion.

## Steps
1. Add the silhouette to TOKENS and to UNIT_IDS; keep it under about 20 shapes.
2. Check all five renderers in the Token Lab (offline inline SVG plus compat canvas, and the online libraries).
3. If it has a 3D showcase rig, add it to buildRigs with the same id and palette.
4. Keep the highlighted code panels in the lab in sync; regenerate the silhouette cards if the paper is published.
5. Verify at 24 px (browser zoom) and in the 300-token viewport-culling test.

## Done when
- The lab shows the silhouette in every renderer without console errors;
- Palette swap, motion-off and single-unit views render; no shape carries a hard-coded colour.
