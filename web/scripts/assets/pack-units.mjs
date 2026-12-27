#!/usr/bin/env node
/**
 * REDLINE — unit miniature atlas packer.
 *
 * Reads the 160x160 RGBA heading renders produced by render-units.py and writes:
 *   units.webp   — 16 x 9 cell atlas (2560 x 1440 px), RGBA, 136 populated cells
 *   units.json   — atlas contract (cell size, grid, type offsets/dirs/labels)
 *   preview.png  — labelled, downscaled contact sheet for human review
 *
 * Usage (from the repository root):
 *   node web/scripts/assets/pack-units.mjs [--src DIR] [--out DIR] [--quality 92]
 *
 * Defaults read the scratch renders written by render-units.py and write to
 * web/public/assets/units. Node resolves `sharp` from the repository root node_modules.
 *
 * Contract (cell = row*16 + col, row-major):
 *   mbt 0..15 · ifv 16..31 · spg 32..47 · mlrs 48..63 · sam 64..79 · truck 80..95
 *   fighter 96..103 · heli 104..111 · frigate 112..119 · carrier 120..127 · submarine 128..135
 *   cells 136..143 blank.  Heading 0 = nose/bow up (north), clockwise.
 */

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import sharp from "sharp";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, "..", "..", "..");

const CELL = 160;
const COLS = 16;
const ROWS = 9;
const MAX_WEBP_BYTES = 1.2 * 1024 * 1024;

const TYPES = [
  { key: "mbt",       offset: 0,   dirs: 16, label: "Main Battle Tank" },
  { key: "ifv",       offset: 16,  dirs: 16, label: "Infantry Fighting Vehicle" },
  { key: "spg",       offset: 32,  dirs: 16, label: "Self-Propelled Howitzer" },
  { key: "mlrs",      offset: 48,  dirs: 16, label: "Rocket Artillery Truck" },
  { key: "sam",       offset: 64,  dirs: 16, label: "Mobile Air-Defence System" },
  { key: "truck",     offset: 80,  dirs: 16, label: "Military Logistics Truck" },
  { key: "fighter",   offset: 96,  dirs: 8,  label: "Multirole Fighter" },
  { key: "heli",      offset: 104, dirs: 8,  label: "Attack Helicopter" },
  { key: "frigate",   offset: 112, dirs: 8,  label: "Guided-Missile Frigate" },
  { key: "carrier",   offset: 120, dirs: 8,  label: "Aircraft Carrier" },
  { key: "submarine", offset: 128, dirs: 8,  label: "Attack Submarine" },
];
const POPULATED = TYPES.reduce((n, t) => n + t.dirs, 0); // 136

function parseArgs(argv) {
  const out = {
    src: process.env.REDLINE_UNITS_SRC ||
      "/private/var/folders/ht/5mw6qmvn7xl0m5w82hhyz7_40000gn/T/opencode/redline-units/renders_all",
    out: path.join(ROOT, "web", "public", "assets", "units"),
    quality: 92,
  };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--src") out.src = path.resolve(argv[++i]);
    else if (a === "--out") out.out = path.resolve(argv[++i]);
    else if (a === "--quality") out.quality = Number(argv[++i]);
    else if (a === "--help" || a === "-h") {
      console.log("usage: node web/scripts/assets/pack-units.mjs [--src DIR] [--out DIR] [--quality 92]");
      process.exit(0);
    } else {
      throw new Error(`Unknown argument: ${a}`);
    }
  }
  return out;
}

const args = parseArgs(process.argv.slice(2));
const srcDir = args.src;
const outDir = args.out;
fs.mkdirSync(outDir, { recursive: true });

// ---------------------------------------------------------------------------
// 1. Load + validate every expected render
// ---------------------------------------------------------------------------
const tiles = new Map(); // cell index -> { buffer, key, dir, meta }
const problems = [];

function sourceName(key, dir) {
  return `${key}_${String(dir).padStart(2, "0")}.png`;
}

for (const t of TYPES) {
  for (let d = 0; d < t.dirs; d++) {
    const idx = t.offset + d;
    const file = path.join(srcDir, sourceName(t.key, d));
    if (!fs.existsSync(file)) {
      problems.push(`missing render ${file}`);
      continue;
    }
    const img = sharp(file);
    const meta = await img.metadata();
    if (meta.width !== CELL || meta.height !== CELL) {
      problems.push(`${sourceName(t.key, d)} is ${meta.width}x${meta.height}, expected ${CELL}x${CELL}`);
      continue;
    }
    if (!meta.hasAlpha) {
      problems.push(`${sourceName(t.key, d)} has no alpha channel`);
      continue;
    }
    // Check that the sprite is populated and not touching the cell edge (cropping guard)
    const { data, info } = await sharp(file).ensureAlpha().raw().toBuffer({ resolveWithObject: true });
    let opaquePixels = 0;
    let edgePixels = 0;
    let minX = CELL, maxX = -1, minY = CELL, maxY = -1;
    for (let y = 0; y < CELL; y++) {
      for (let x = 0; x < CELL; x++) {
        const a = data[(y * info.width + x) * info.channels + 3];
        if (a > 12) {
          opaquePixels++;
          if (x < minX) minX = x;
          if (x > maxX) maxX = x;
          if (y < minY) minY = y;
          if (y > maxY) maxY = y;
          if (x === 0 || y === 0 || x === CELL - 1 || y === CELL - 1) edgePixels++;
        }
      }
    }
    if (opaquePixels < 180) problems.push(`${sourceName(t.key, d)} looks empty (${opaquePixels} visible pixels)`);
    if (edgePixels > 8) problems.push(`${sourceName(t.key, d)} touches the cell border (${edgePixels} px) — possible crop`);
    tiles.set(idx, { buffer: await sharp(file).png().toBuffer(), key: t.key, dir: d, bbox: [minX, minY, maxX, maxY] });
  }
}
if (problems.length) {
  console.error("Atlas validation FAILED:\n  " + problems.join("\n  "));
  process.exit(1);
}
console.log(`[pack] validated ${tiles.size}/${POPULATED} renders from ${srcDir}`);

// Report per-type combined bounds across headings (useful for spotting cropped/odd headings)
const typeStats = new Map();
for (const t of TYPES) {
  let minX = CELL, maxX = -1, minY = CELL, maxY = -1;
  for (let d = 0; d < t.dirs; d++) {
    const b = tiles.get(t.offset + d).bbox;
    minX = Math.min(minX, b[0]); minY = Math.min(minY, b[1]);
    maxX = Math.max(maxX, b[2]); maxY = Math.max(maxY, b[3]);
  }
  typeStats.set(t.key, `${maxX - minX + 1}x${maxY - minY + 1} px, margins L${minX} R${CELL - 1 - maxX} T${minY} B${CELL - 1 - maxY}`);
}
for (const [k, v] of typeStats) console.log(`  ${k.padEnd(10)} ${v}`);

// ---------------------------------------------------------------------------
// 2. Compose atlas (transparent 2560x1440 RGBA, 16 cols x 9 rows)
// ---------------------------------------------------------------------------
const atlasW = COLS * CELL;
const atlasH = ROWS * CELL;
const composites = [];
for (let idx = 0; idx < COLS * ROWS; idx++) {
  const tile = tiles.get(idx);
  if (!tile) continue;
  composites.push({
    input: tile.buffer,
    left: (idx % COLS) * CELL,
    top: Math.floor(idx / COLS) * CELL,
  });
}
const atlasBase = sharp({
  create: { width: atlasW, height: atlasH, channels: 4, background: { r: 0, g: 0, b: 0, alpha: 0 } },
});
const atlasPng = await atlasBase.composite(composites).png({ compressionLevel: 9 }).toBuffer();

// ---------------------------------------------------------------------------
// 3. Write WebP + JSON
// ---------------------------------------------------------------------------
const webpPath = path.join(outDir, "units.webp");
const jsonPath = path.join(outDir, "units.json");
const webpInfo = await sharp(atlasPng)
  .webp({ quality: args.quality, alphaQuality: 100, effort: 6, smartSubsample: true })
  .toFile(webpPath);

const atlasContract = {
  cell: CELL,
  cols: COLS,
  rows: ROWS,
  image: "units.webp",
  types: Object.fromEntries(TYPES.map((t) => [t.key, { offset: t.offset, dirs: t.dirs, label: t.label }])),
};
fs.writeFileSync(jsonPath, JSON.stringify(atlasContract, null, 2) + "\n");

const statWebp = fs.statSync(webpPath);
const statJson = fs.statSync(jsonPath);
console.log(`[pack] wrote ${path.relative(ROOT, webpPath)} — ${webpInfo.width}x${webpInfo.height}, ${(statWebp.size / 1024).toFixed(1)} KiB`);
console.log(`[pack] wrote ${path.relative(ROOT, jsonPath)} — ${statJson.size} bytes`);
if (statWebp.size > MAX_WEBP_BYTES) {
  console.error(`[pack] WARNING: units.webp is ${statWebp.size} bytes (> 1.2 MB budget). Lower --quality or re-pack.`);
  process.exitCode = 2;
}

// ---------------------------------------------------------------------------
// 4. Labeled contact sheet preview.png (11 unit rows x 16 direction columns)
// ---------------------------------------------------------------------------
const P = {
  W: 1408,
  margin: 20,
  labelW: 154,
  cellW: 76,
  cellH: 74,
  rowH: 78,
  headerH: 92,
  footerH: 46,
  img: 66,
  bg: "#0f1518",
  panel: "#1a2327",
  panelEmpty: "#131a1e",
  cellA: "#3d4c3f",
  cellB: "#435344",
  text: "#e9e6da",
  dim: "#8e9b98",
  accent: "#e0a03a",
  line: "#2a363c",
};
const previewH = P.headerH + TYPES.length * P.rowH + P.footerH;
const esc = (s) => String(s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

let svg = [];
svg.push(`<svg xmlns="http://www.w3.org/2000/svg" width="${P.W}" height="${previewH}" viewBox="0 0 ${P.W} ${previewH}">`);
svg.push(`<rect width="${P.W}" height="${previewH}" fill="${P.bg}"/>`);
// Header
svg.push(`<rect x="${P.margin}" y="18" width="6" height="42" fill="${P.accent}"/>`);
svg.push(`<text x="${P.margin + 18}" y="40" font-family="Helvetica, Arial, sans-serif" font-size="25" font-weight="700" letter-spacing="2.5" fill="${P.text}">REDLINE · UNIT MINIATURE ATLAS</text>`);
svg.push(`<text x="${P.margin + 18}" y="62" font-family="Helvetica, Arial, sans-serif" font-size="12.5" letter-spacing="0.4" fill="${P.dim}">16 × 9 cells · 160 px cells · 136 populated · heading 0 = north / up, clockwise · oblique 52° · preview tiles downscaled to ${P.img} px</text>`);
// Column headers
for (let c = 0; c < COLS; c++) {
  const x = P.margin + P.labelW + c * P.cellW + P.cellW / 2;
  svg.push(`<text x="${x}" y="84" text-anchor="middle" font-family="Helvetica, Arial, sans-serif" font-size="12" font-weight="700" fill="${P.accent}">${c.toString().padStart(2, "0")}</text>`);
}
svg.push(`<text x="${P.margin + 2}" y="84" font-family="Helvetica, Arial, sans-serif" font-size="11" font-weight="700" letter-spacing="1.2" fill="${P.dim}">TYPE · DIRS · ATLAS CELLS</text>`);
// Rows (labels + cell backgrounds)
for (let r = 0; r < TYPES.length; r++) {
  const t = TYPES[r];
  const y0 = P.headerH + r * P.rowH;
  svg.push(`<rect x="${P.margin}" y="${y0 + 2}" width="${P.W - 2 * P.margin}" height="${P.rowH - 4}" rx="6" fill="${P.panel}"/>`);
  svg.push(`<rect x="${P.margin}" y="${y0 + 2}" width="4" height="${P.rowH - 4}" fill="${P.accent}" opacity="0.85"/>`);
  svg.push(`<text x="${P.margin + 14}" y="${y0 + 25}" font-family="Helvetica, Arial, sans-serif" font-size="15.5" font-weight="700" fill="${P.text}">${esc(t.key)}</text>`);
  svg.push(`<text x="${P.margin + 14}" y="${y0 + 42}" font-family="Helvetica, Arial, sans-serif" font-size="11.5" fill="${P.dim}">${esc(t.label)}</text>`);
  svg.push(`<text x="${P.margin + 14}" y="${y0 + 59}" font-family="Helvetica, Arial, sans-serif" font-size="10.5" letter-spacing="0.3" fill="${P.dim}">${t.dirs} dirs · cells ${t.offset}–${t.offset + t.dirs - 1}</text>`);
  for (let c = 0; c < COLS; c++) {
    const populated = c < t.dirs;
    const x = P.margin + P.labelW + c * P.cellW;
    const y = y0 + 4;
    const fill = populated ? (((r + c) % 2 === 0) ? P.cellA : P.cellB) : P.panelEmpty;
    svg.push(`<rect x="${x + 2}" y="${y + 1}" width="${P.cellW - 4}" height="${P.rowH - 10}" rx="5" fill="${fill}"/>`);
    if (!populated) {
      svg.push(`<text x="${x + P.cellW / 2}" y="${y + P.rowH / 2 - 4}" text-anchor="middle" font-family="Helvetica, Arial, sans-serif" font-size="11" fill="#334047">—</text>`);
    }
  }
}
// Footer
const totalKb = (statWebp.size / 1024).toFixed(1);
svg.push(`<text x="${P.margin}" y="${previewH - 20}" font-family="Helvetica, Arial, sans-serif" font-size="11.5" fill="${P.dim}">Atlas: ${atlasW} × ${atlasH} px · units.webp ${totalKb} KiB (quality ${args.quality}, alphaQuality 100) · index = row × 16 + col · cells 136–143 intentionally blank · original procedural miniatures (project-owned / CC0)</text>`);
svg.push(`<text x="${P.W - P.margin}" y="${previewH - 20}" text-anchor="end" font-family="Helvetica, Arial, sans-serif" font-size="11.5" fill="${P.dim}">render-units.py → pack-units.mjs</text>`);
svg.push(`</svg>`);
const previewBg = Buffer.from(svg.join(""));

// Preview tiles are decoded from the final units.webp (not from the source PNGs), so this
// contact sheet is also a visual check of the packed, compressed atlas.
const atlasDecoded = await sharp(fs.readFileSync(webpPath)).ensureAlpha()
  .raw().toBuffer({ resolveWithObject: true });
const atlasRaw = atlasDecoded.data;

const previewComps = [];
for (let r = 0; r < TYPES.length; r++) {
  const t = TYPES[r];
  const y0 = P.headerH + r * P.rowH;
  for (let d = 0; d < t.dirs; d++) {
    const idx = t.offset + d;
    const c = d; // one preview column per heading
    const x = P.margin + P.labelW + c * P.cellW + Math.round((P.cellW - P.img) / 2);
    const y = y0 + Math.round((P.rowH - P.img) / 2) - 1;
    const buf = await sharp(atlasRaw, {
        raw: { width: atlasW, height: atlasH, channels: atlasDecoded.info.channels },
      })
      .extract({ left: (idx % COLS) * CELL, top: Math.floor(idx / COLS) * CELL, width: CELL, height: CELL })
      .resize(P.img, P.img, { kernel: "lanczos3" })
      .png().toBuffer();
    previewComps.push({ input: buf, left: x, top: y });
  }
}
const previewPath = path.join(outDir, "preview.png");
await sharp(previewBg).composite(previewComps).png({ compressionLevel: 9 }).toFile(previewPath);
const statPreview = fs.statSync(previewPath);
console.log(`[pack] wrote ${path.relative(ROOT, previewPath)} — ${P.W}x${previewH}, ${(statPreview.size / 1024).toFixed(1)} KiB`);

// ---------------------------------------------------------------------------
// 5. Final re-read verification of the WebP
// ---------------------------------------------------------------------------
const check = await sharp(webpPath).metadata();
if (check.width !== atlasW || check.height !== atlasH) {
  console.error(`[pack] ERROR: units.webp is ${check.width}x${check.height}, expected ${atlasW}x${atlasH}`);
  process.exit(1);
}
const { data: wdata, info: winfo } = await sharp(webpPath).ensureAlpha().raw().toBuffer({ resolveWithObject: true });
let transparent = 0, blankPopulated = 0;
for (let idx = 0; idx < COLS * ROWS; idx++) {
  const left = (idx % COLS) * CELL, top = Math.floor(idx / COLS) * CELL;
  let visible = 0;
  for (let y = 0; y < CELL; y += 2) {
    for (let x = 0; x < CELL; x += 2) {
      const a = wdata[((top + y) * winfo.width + (left + x)) * winfo.channels + 3];
      if (a > 12) visible++;
    }
  }
  const populated = tiles.has(idx);
  if (!populated && visible > 0) transparent++;
  if (populated && visible < 20) blankPopulated++;
}
console.log(`[pack] verified units.webp: ${check.width}x${check.height}, format=${check.format}, hasAlpha=${check.hasAlpha}, blank cells dirty=${transparent}, populated cells unexpectedly empty=${blankPopulated}`);
if (check.format !== "webp" || !check.hasAlpha || transparent > 0 || blankPopulated > 0) {
  console.error("[pack] ERROR: final atlas verification failed");
  process.exit(1);
}
