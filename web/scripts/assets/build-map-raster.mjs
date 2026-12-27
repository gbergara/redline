#!/usr/bin/env node
// Raster asset pipeline: terrain height + bathymetry, NASA Blue Marble albedo, polity ID map,
// coastal distance field — all reprojected into Redline's Equal Earth map frame (2048x1024).
//
// Sources (pinned in sources.lock.json):
//   Mapzen/AWS terrarium z3 terrain tiles (SRTM / ETOPO1 / GMTED2010) — elevation + bathymetry
//   NASA Blue Marble (via three.js examples) — land cover / ocean colour chroma
//   Natural Earth 1:50m Admin-0 (built by build-map-data.mjs → world.json) — polity ids
//
// Run after build-map-data.mjs: node web/scripts/assets/build-map-raster.mjs

import { readFile, writeFile, mkdir } from 'node:fs/promises';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import sharp from 'sharp';

const here = dirname(fileURLToPath(import.meta.url));
const cache = join(here, '.cache');
const outDir = join(here, '..', '..', 'public', 'assets', 'map');

const W = 2048, H = 1024;
const A1 = 1.340264, A2 = -0.081106, A3 = 0.000893, A4 = 0.003796;
const RAD = Math.PI / 180;

function clamp(v, a, b) { return v < a ? a : v > b ? b : v; }
function lerp(a, b, t) { return a + (b - a) * t; }

function bilinearRGB(raw, w, h, u, v, wrapX = true) {
  // u,v in pixel coordinates (texel centres at 0..w-1)
  let x0 = Math.floor(u), y0 = Math.floor(v);
  const fx = u - x0, fy = v - y0;
  let x1 = x0 + 1, y1 = y0 + 1;
  if (wrapX) { x0 = ((x0 % w) + w) % w; x1 = ((x1 % w) + w) % w; } else { x0 = clamp(x0, 0, w - 1); x1 = clamp(x1, 0, w - 1); }
  y0 = clamp(y0, 0, h - 1); y1 = clamp(y1, 0, h - 1);
  const i00 = (y0 * w + x0) * 3, i10 = (y0 * w + x1) * 3, i01 = (y1 * w + x0) * 3, i11 = (y1 * w + x1) * 3;
  const out = [0, 0, 0];
  for (let c = 0; c < 3; c += 1) {
    out[c] = lerp(lerp(raw[i00 + c], raw[i10 + c], fx), lerp(raw[i01 + c], raw[i11 + c], fx), fy);
  }
  return out;
}

function bilinear1(raw, w, h, u, v, wrapX = true) {
  let x0 = Math.floor(u), y0 = Math.floor(v);
  const fx = u - x0, fy = v - y0;
  let x1 = x0 + 1, y1 = y0 + 1;
  if (wrapX) { x0 = ((x0 % w) + w) % w; x1 = ((x1 % w) + w) % w; } else { x0 = clamp(x0, 0, w - 1); x1 = clamp(x1, 0, w - 1); }
  y0 = clamp(y0, 0, h - 1); y1 = clamp(y1, 0, h - 1);
  return lerp(lerp(raw[y0 * w + x0], raw[y0 * w + x1], fx), lerp(raw[y1 * w + x0], raw[y1 * w + x1], fx), fy);
}

async function main() {
  await mkdir(outDir, { recursive: true });
  const world = JSON.parse(await readFile(join(outDir, 'world.json'), 'utf8'));
  const { scale, offsetX, offsetY } = world.proj;

  // --- Assemble terrarium elevation grid (16x16 tiles at z4 = 4096x4096 Mercator) --------
  console.log('assembling terrarium tiles ...');
  const TW = 4096, TH = 4096;
  const elev = new Float32Array(TW * TH);
  const tileBuffers = {};
  for (let ty = 0; ty < 16; ty += 1) {
    for (let tx = 0; tx < 16; tx += 1) {
      const name = `terrarium-4-${tx}-${ty}.png`;
      if (!tileBuffers[name]) {
        const raw = await sharp(join(cache, name)).removeAlpha().raw().toBuffer();
        tileBuffers[name] = raw;
      }
      const raw = tileBuffers[name];
      for (let y = 0; y < 256; y += 1) {
        for (let x = 0; x < 256; x += 1) {
          const i = (y * 256 + x) * 3;
          const value = raw[i] * 256 + raw[i + 1] + raw[i + 2] / 256 - 32768;
          elev[(ty * 256 + y) * TW + tx * 256 + x] = value;
        }
      }
    }
  }

  // --- Blue Marble albedo source -----------------------------------------------------------
  const bm = await sharp(join(cache, 'earth_atmos_2048.jpg')).removeAlpha().raw().toBuffer();
  const BM_W = 2048, BM_H = 1024;

  // --- Reproject to the Equal Earth map frame ---------------------------------------------
  console.log('reprojecting height + albedo ...');
  const height = Buffer.alloc(W * H);
  const coarse = new Float32Array(256 * 128); // mean elevation for shader spills/cheap LOD
  const albedo = Buffer.alloc(W * H * 3);
  const latLut = Buffer.alloc(256);

  for (let py = 0; py < H; py += 1) {
    const mapY = py + 0.5;
    const rawY = ((H - mapY) - offsetY) / scale;
    // Solve y = theta*(A1 + A2 t2 + A3 t4 + A4 t6) for theta by Newton iteration.
    let theta = rawY;
    for (let it = 0; it < 12; it += 1) {
      const t2 = theta * theta;
      const f = theta * (A1 + A2 * t2 + A3 * t2 * t2 + A4 * t2 * t2 * t2) - rawY;
      const fp = A1 + 3 * A2 * t2 + 7 * A3 * t2 * t2 + 9 * A4 * t2 * t2 * t2;
      theta -= f / fp;
      if (Math.abs(f) < 1e-13) break;
    }
    const t2 = theta * theta;
    const denom = A1 + 3 * A2 * t2 + 7 * A3 * t2 * t2 + 9 * A4 * t2 * t2 * t2;
    const sinPhi = clamp((Math.sin(theta) * 2) / Math.sqrt(3), -1, 1);
    const lat = Math.asin(sinPhi) / RAD;
    // Mercator v for the terrain tiles, computed once per row (ignoring the tiny theta-lon coupling).
    const mercV = (1 - Math.log(Math.tan(clamp(lat, -85, 85) * RAD) + 1 / Math.cos(clamp(lat, -85, 85) * RAD)) / Math.PI) / 2 * TH - 0.5;
    const eqV = ((90 - lat) / 180) * BM_H - 0.5;
    const cosT = Math.cos(theta);
    const outRow = py * W;
    for (let px = 0; px < W; px += 1) {
      const rawX = ((px + 0.5) - offsetX) / scale;
      const lambda = rawX * 3 * denom / (2 * Math.sqrt(3) * cosT);
      const lon = clamp(lambda / RAD, -180, 180);
      // Height / bathymetry (outside the Equal Earth silhouette: deep ocean)
      const xMax = (2 * Math.sqrt(3) * Math.PI * cosT) / (3 * denom);
      let e = -9000;
      if (Math.abs(rawX) <= xMax * 1.002 && lat >= -85 && lat <= 85) {
        const tx = ((lon + 180) / 360) * TW - 0.5;
        e = bilinear1(elev, TW, TH, tx, mercV, true);
      }
      let v;
      if (e >= 0) {
        v = 128 + Math.round(127 * Math.sqrt(Math.min(1, e / 6500)));
      } else {
        const depth = Math.min(9000, -e);
        v = Math.round(127 * (1 - Math.sqrt(depth / 9000)));
      }
      height[outRow + px] = clamp(v, 0, 255);
      // Albedo
      const bx = ((lon + 180) / 360) * BM_W - 0.5;
      const rgb = bilinearRGB(bm, BM_W, BM_H, bx, eqV, true);
      const o = (outRow + px) * 3;
      albedo[o] = rgb[0]; albedo[o + 1] = rgb[1]; albedo[o + 2] = rgb[2];
    }
  }
  // Latitude lookup (Equal Earth y depends only on latitude): 256x1 greyscale 0..255 = -90..90°.
  for (let i = 0; i < 256; i += 1) {
    const mapY = ((i + 0.5) / 256) * H;
    const rawY = ((H - mapY) - offsetY) / scale;
    let th = rawY;
    for (let it = 0; it < 12; it += 1) {
      const t2 = th * th;
      const f = th * (A1 + A2 * t2 + A3 * t2 * t2 + A4 * t2 * t2 * t2) - rawY;
      const fp = A1 + 3 * A2 * t2 + 7 * A3 * t2 * t2 + 9 * A4 * t2 * t2 * t2;
      th -= f / fp;
    }
    const lat = Math.asin(clamp((Math.sin(th) * 2) / Math.sqrt(3), -1, 1)) / RAD;
    latLut[i] = Math.round(clamp((lat + 90) / 180, 0, 1) * 255);
  }
  await writeFile(join(outDir, 'lat.png'), await sharp(latLut, { raw: { width: 256, height: 1, channels: 1 } }).png({ compressionLevel: 9 }).toBuffer());

  // Coarse elevation summary (for wide-scale shading / labels).
  for (let cy = 0; cy < 128; cy += 1) {
    for (let cx = 0; cx < 256; cx += 1) {
      let s = 0, n = 0;
      for (let dy = 0; dy < 8; dy += 1) for (let dx = 0; dx < 8; dx += 1) {
        const v = height[(cy * 8 + dy) * W + cx * 8 + dx];
        const e = v >= 128 ? 6500 * ((v - 128) / 127) ** 2 : -9000 * (1 - v / 127) ** 2;
        s += e; n += 1;
      }
      coarse[cy * 256 + cx] = s / n;
    }
  }

  // --- Polity ID map (4096x2048) + coast distance field (1024x512) -------------------------
  console.log('rasterising polity ids ...');
  const order = [...world.countries].sort((a, b) => b.a - a.a);
  const svgPaths = (sx, sy, scaleFn) => order.map((c) => {
    let d = '';
    for (const ring of c.poly) {
      for (let i = 0; i < ring.length; i += 2) {
        d += `${i === 0 ? 'M' : 'L'}${scaleFn(ring[i] / 10, sx)} ${scaleFn(ring[i + 1] / 10, sy)} `;
      }
      d += 'Z ';
    }
    return `<path d="${d}" fill="rgb(${c.i},${c.i},${c.i})" fill-rule="evenodd"/>`;
  }).join('');
  const PW = 4096, PH = 2048;
  const svgPolity = `<svg xmlns="http://www.w3.org/2000/svg" width="${PW}" height="${PH}" viewBox="0 0 ${W} ${H}"><rect width="100%" height="100%" fill="rgb(0,0,0)"/>${svgPaths(PW, PH, (v) => v.toFixed(2))}</svg>`;
  const polityPng = await sharp(Buffer.from(svgPolity)).extractChannel(0).png({ compressionLevel: 9, palette: false }).toBuffer();
  await writeFile(join(outDir, 'polity.png'), polityPng);

  // Coast distance field: 1024x512 signed chamfer distance (128 = coast).
  const CW = 1024, CH = 512;
  const svgCoast = `<svg xmlns="http://www.w3.org/2000/svg" width="${CW}" height="${CH}" viewBox="0 0 ${W} ${H}"><rect width="100%" height="100%" fill="black"/>${order.map((c) => {
    let d = '';
    for (const ring of c.poly) {
      for (let i = 0; i < ring.length; i += 2) d += `${i === 0 ? 'M' : 'L'}${(ring[i] / 10).toFixed(2)} ${(ring[i + 1] / 10).toFixed(2)} `;
      d += 'Z ';
    }
    return `<path d="${d}" fill="white" fill-rule="evenodd"/>`;
  }).join('')}</svg>`;
  const landRaw = await sharp(Buffer.from(svgCoast)).extractChannel(0).raw().toBuffer();
  const dist = (targetLand) => {
    const INF = 1e6;
    const d = new Float32Array(CW * CH);
    for (let i = 0; i < CW * CH; i += 1) {
      const land = landRaw[i] > 127;
      d[i] = land === targetLand ? 0 : INF;
    }
    // two-pass 3-4 chamfer
    for (let y = 0; y < CH; y += 1) for (let x = 0; x < CW; x += 1) {
      const i = y * CW + x;
      if (x > 0) d[i] = Math.min(d[i], d[i - 1] + 1);
      if (y > 0) {
        d[i] = Math.min(d[i], d[i - CW] + 1);
        if (x > 0) d[i] = Math.min(d[i], d[i - CW - 1] + 1.414);
        if (x < CW - 1) d[i] = Math.min(d[i], d[i - CW + 1] + 1.414);
      }
    }
    for (let y = CH - 1; y >= 0; y -= 1) for (let x = CW - 1; x >= 0; x -= 1) {
      const i = y * CW + x;
      if (x < CW - 1) d[i] = Math.min(d[i], d[i + 1] + 1);
      if (y < CH - 1) {
        d[i] = Math.min(d[i], d[i + CW] + 1);
        if (x < CW - 1) d[i] = Math.min(d[i], d[i + CW + 1] + 1.414);
        if (x > 0) d[i] = Math.min(d[i], d[i + CW - 1] + 1.414);
      }
    }
    return d;
  };
  // dist(true) = distance from any cell to the nearest land cell; dist(false) to the nearest sea cell.
  const dToLand = dist(true), dToSea = dist(false);
  const coast = Buffer.alloc(CW * CH);
  for (let i = 0; i < CW * CH; i += 1) {
    const land = landRaw[i] > 127;
    const signed = land ? dToSea[i] : -dToLand[i];
    coast[i] = clamp(Math.round(128 + signed * (127 / 12)), 0, 255);
  }
  await writeFile(join(outDir, 'coast.png'), await sharp(coast, { raw: { width: CW, height: CH, channels: 1 } }).png({ compressionLevel: 9 }).toBuffer());

  // --- City-lights emission map (1024x512): gaussian glows from real populated places -------
  const detail = JSON.parse(await readFile(join(outDir, 'detail.json'), 'utf8'));
  const LW = 1024, LH = 512;
  const lights = new Float32Array(LW * LH);
  for (const c of detail.cities) {
    const cx = (c.x / 10) * (LW / W), cy = (c.y / 10) * (LH / H);
    const pop = Math.max(10000, c.p || 0);
    const sigma = Math.min(4.0, 0.38 + Math.log10(pop / 50000) * 0.72);
    const amp = Math.min(0.72, 0.10 + Math.log10(pop / 50000) * 0.13);
    const r = Math.ceil(sigma * 3);
    for (let dy = -r; dy <= r; dy += 1) {
      const y = Math.round(cy) + dy;
      if (y < 0 || y >= LH) continue;
      for (let dx = -r; dx <= r; dx += 1) {
        const x = Math.round(cx) + dx;
        if (x < 0 || x >= LW) continue;
        const d2 = dx * dx + dy * dy;
        lights[y * LW + x] += amp * Math.exp(-d2 / (2 * sigma * sigma));
      }
    }
  }
  const lightBytes = Buffer.alloc(LW * LH);
  for (let i = 0; i < LW * LH; i += 1) lightBytes[i] = clamp(Math.round(255 * (1 - Math.exp(-lights[i] * 1.35))), 0, 255);
  await writeFile(join(outDir, 'lights.webp'), await sharp(lightBytes, { raw: { width: LW, height: LH, channels: 1 } }).webp({ quality: 90, effort: 5 }).toBuffer());

  // --- Write compressed terrain textures ---------------------------------------------------
  await writeFile(join(outDir, 'height.webp'), await sharp(height, { raw: { width: W, height: H, channels: 1 } }).webp({ lossless: false, quality: 92, effort: 5 }).toBuffer());
  const albedoImg = sharp(albedo, { raw: { width: W, height: H, channels: 3 } });
  await writeFile(join(outDir, 'albedo.webp'), await albedoImg.webp({ quality: 84, effort: 5 }).toBuffer());
  const fs = await import('node:fs/promises');
  for (const f of ['height.webp', 'albedo.webp', 'polity.png', 'coast.png', 'lights.webp', 'lat.png']) {
    console.log(f, ((await fs.stat(join(outDir, f))).size / 1024).toFixed(0), 'KB');
  }
  console.log('raster assets built');
}

await main();
