#!/usr/bin/env node
// Builds the cartographic vector assets consumed by the Redline map renderer.
//
// Inputs (pinned in sources.lock.json, cached by fetch-sources.mjs):
//   Natural Earth 1:50m Admin-0 countries, Admin-1 states/provinces, populated places,
//   urban areas, rivers/lakes, airports, ports, marine labels (all public domain).
// Outputs:
//   web/public/assets/map/world.json   — 193 polities + microstates, Equal Earth, compact decipixels
//   web/public/assets/map/detail.json  — admin-1, hydrography, cities, infrastructure, routes, labels
//
// Reproducible: run `node web/scripts/assets/fetch-sources.mjs` then this script.

import { readFile, writeFile, mkdir } from 'node:fs/promises';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import sharp from 'sharp';

const here = dirname(fileURLToPath(import.meta.url));
const cache = join(here, '.cache');
const outDir = join(here, '..', '..', 'public', 'assets', 'map');

export const MAP_W = 2048;
export const MAP_H = 1024;
const MARGIN = 20;

const PLAYABLE = ['USA', 'CHN', 'RUS', 'DEU', 'JPN', 'GBR', 'FRA', 'IND', 'BRA', 'TUR', 'POL', 'ZAF'];
const TAG_ALIASES = { SDS: 'SSD' };

// --- Equal Earth projection (Savric, Patterson & Jenny 2018) -------------------------------
const A1 = 1.340264, A2 = -0.081106, A3 = 0.000893, A4 = 0.003796;
const SQRT3_2 = Math.sqrt(3) / 2;
function projectRaw(lonDeg, latDeg) {
  const lambda = (lonDeg * Math.PI) / 180;
  const phi = (latDeg * Math.PI) / 180;
  const theta = Math.asin(SQRT3_2 * Math.sin(phi));
  const t2 = theta * theta;
  const t6 = t2 * t2 * t2;
  const denom = A1 + 3 * A2 * t2 + 7 * A3 * t2 * t2 + 9 * A4 * t6;
  const x = (2 * Math.sqrt(3) * lambda * Math.cos(theta)) / (3 * denom);
  const y = theta * (A1 + A2 * t2 + A3 * t2 * t2 + A4 * t6);
  return [x, y];
}

const json = async (name) => JSON.parse(await readFile(join(cache, name), 'utf8'));

function ringArea(pts) {
  let a = 0;
  for (let i = 0, j = pts.length - 1; i < pts.length; j = i, i += 1) {
    a += pts[j][0] * pts[i][1] - pts[i][0] * pts[j][1];
  }
  return Math.abs(a) / 2;
}

function perpDist(p, a, b) {
  const dx = b[0] - a[0], dy = b[1] - a[1];
  const l2 = dx * dx + dy * dy;
  if (l2 === 0) return Math.hypot(p[0] - a[0], p[1] - a[1]);
  const t = Math.max(0, Math.min(1, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2));
  return Math.hypot(p[0] - (a[0] + t * dx), p[1] - (a[1] + t * dy));
}

function simplify(points, tolerance) {
  if (points.length <= 4) return points;
  // Iterative Douglas-Peucker to stay safe on huge rings.
  const keep = new Uint8Array(points.length);
  keep[0] = 1; keep[points.length - 1] = 1;
  const stack = [[0, points.length - 1]];
  while (stack.length) {
    const [first, last] = stack.pop();
    let maxD = 0, idx = -1;
    const a = points[first], b = points[last];
    for (let i = first + 1; i < last; i += 1) {
      const d = perpDist(points[i], a, b);
      if (d > maxD) { maxD = d; idx = i; }
    }
    if (maxD > tolerance && idx > first) {
      keep[idx] = 1;
      stack.push([first, idx], [idx, last]);
    }
  }
  const out = [];
  for (let i = 0; i < points.length; i += 1) if (keep[i]) out.push(points[i]);
  return out;
}

function closeRing(ring) {
  if (ring.length < 2) return ring;
  const a = ring[0], b = ring[ring.length - 1];
  if (Math.abs(a[0] - b[0]) < 1e-9 && Math.abs(a[1] - b[1]) < 1e-9) return ring.slice(0, -1);
  return ring.slice();
}

/** Projected polygons of a GeoJSON Polygon/MultiPolygon feature: [{outer, holes}] in lon/lat. */
function geoPolygons(geometry) {
  if (!geometry) return [];
  const polys = geometry.type === 'Polygon' ? [geometry.coordinates] : geometry.type === 'MultiPolygon' ? geometry.coordinates : [];
  return polys.map((rings) => ({ outer: rings[0], holes: rings.slice(1) }));
}

function haversineGreatCircle(lon1, lat1, lon2, lat2, steps) {
  const toRad = Math.PI / 180;
  const p1 = lat1 * toRad, l1 = lon1 * toRad, p2 = lat2 * toRad, l2 = lon2 * toRad;
  const d = 2 * Math.asin(Math.sqrt(Math.sin((p2 - p1) / 2) ** 2 + Math.cos(p1) * Math.cos(p2) * Math.sin((l2 - l1) / 2) ** 2));
  const out = [];
  if (d < 1e-6) return [[lon1, lat1], [lon2, lat2]];
  for (let i = 0; i <= steps; i += 1) {
    const f = i / steps;
    const A = Math.sin((1 - f) * d) / Math.sin(d), B = Math.sin(f * d) / Math.sin(d);
    const x = A * Math.cos(p1) * Math.cos(l1) + B * Math.cos(p2) * Math.cos(l2);
    const y = A * Math.cos(p1) * Math.sin(l1) + B * Math.cos(p2) * Math.sin(l2);
    const z = A * Math.sin(p1) + B * Math.sin(p2);
    out.push([Math.atan2(y, x) / toRad, Math.atan2(z, Math.hypot(x, y)) / toRad]);
  }
  return out;
}

async function main() {
  await mkdir(outDir, { recursive: true });
  const [countriesSrc, admin1Src, placesSrc, urbanSrc, riversSrc, lakesSrc, portsSrc, airportsSrc, marineSrc] = await Promise.all([
    json('ne_50m_admin_0_countries.geojson'),
    json('ne_50m_admin_1_states_provinces.geojson'),
    json('ne_50m_populated_places_simple.geojson'),
    json('ne_50m_urban_areas.geojson'),
    json('ne_50m_rivers_lake_centerlines.geojson'),
    json('ne_50m_lakes.geojson'),
    json('ne_10m_ports.geojson'),
    json('ne_10m_airports.geojson'),
    json('ne_50m_geography_marine_polys.geojson'),
  ]);

  // Pack tags (the 193 polities known to the simulation) — read from the authored world pack.
  const worldToml = await readFile(join(here, '..', '..', '..', 'content', 'world', 'core.world.toml'), 'utf8');
  const packTags = new Set();
  for (const block of worldToml.split('[[countries]]').slice(1)) {
    const tag = block.match(/^\s*tag\s*=\s*"([A-Z0-9]{3})"/m);
    if (tag && block.includes('rank')) packTags.add(tag[1]);
  }

  // --- Fit the projection to all non-Antarctic land --------------------------------------
  let minX = Infinity, maxX = -Infinity, minY = Infinity, maxY = -Infinity;
  const features = countriesSrc.features.filter((f) => f.properties.ADM0_A3 !== 'ATA' && !/Antarctica/i.test(f.properties.NAME || ''));
  for (const f of features) {
    for (const poly of geoPolygons(f.geometry)) {
      for (const [lon, lat] of poly.outer) {
        const [px, py] = projectRaw(lon, lat);
        if (px < minX) minX = px; if (px > maxX) maxX = px;
        if (py < minY) minY = py; if (py > maxY) maxY = py;
      }
    }
  }
  const spanX = maxX - minX, spanY = maxY - minY;
  const scale = Math.min((MAP_W - 2 * MARGIN) / spanX, (MAP_H - 2 * MARGIN) / spanY);
  const offsetX = (MAP_W - spanX * scale) / 2 - minX * scale;
  const offsetY = (MAP_H - spanY * scale) / 2 - minY * scale;
  const proj = { lon0: 0, scale, offsetX, offsetY, minX, maxX, minY, maxY };
  const toMap = (lon, lat) => {
    const [px, py] = projectRaw(lon, lat);
    return [px * scale + offsetX, MAP_H - (py * scale + offsetY)];
  };
  const q = (v) => Math.round(v * 10);

  // --- Countries --------------------------------------------------------------------------
  const records = [];
  for (const f of features) {
    const p = f.properties;
    const rawTag = p.ADM0_A3 || p.SOV_A3;
    const tag = TAG_ALIASES[rawTag] || rawTag;
    const slot = PLAYABLE.indexOf(tag);
    const tol = slot >= 0 ? 0.32 : 0.85;
    const minArea = slot >= 0 ? 0.25 : 0.9;
    const rings = [];
    let totalArea = 0;
    for (const poly of geoPolygons(f.geometry)) {
      const outerLL = closeRing(poly.outer);
      const outerMap = outerLL.map(([lon, lat]) => toMap(lon, lat));
      const area = ringArea(outerMap);
      if (area < minArea) continue;
      const simp = simplify(outerMap, tol);
      if (simp.length < 3) continue;
      const ring = [];
      for (const [x, y] of simp) ring.push(Math.max(0, Math.min(MAP_W * 10, q(x))), Math.max(0, Math.min(MAP_H * 10, q(y))));
      rings.push(ring);
      totalArea += area;
      for (const hole of poly.holes) {
        const holeLL = closeRing(hole);
        const holeMap = holeLL.map(([lon, lat]) => toMap(lon, lat));
        if (ringArea(holeMap) < 1.2) continue;
        const hs = simplify(holeMap, tol * 1.2);
        if (hs.length < 3) continue;
        const hr = [];
        for (const [x, y] of hs) hr.push(q(x), q(y));
        rings.push(hr);
      }
    }
    // Tiny island nations can vanish at the coarse tolerance: retry with fine settings.
    if (rings.length === 0) {
      for (const poly of geoPolygons(f.geometry)) {
        const outerMap = closeRing(poly.outer).map(([lon, lat]) => toMap(lon, lat));
        const simp = simplify(outerMap, 0.08);
        if (simp.length < 3) continue;
        const ring = [];
        for (const [x, y] of simp) ring.push(q(x), q(y));
        rings.push(ring);
        totalArea += ringArea(outerMap);
      }
    }
    if (rings.length === 0) continue;
    const label = p.LABEL_X && p.LABEL_Y ? toMap(p.LABEL_X, p.LABEL_Y) : null;
    records.push({
      rawTag, tag, slot: slot >= 0 ? slot : -1,
      name: p.NAME_LONG || p.NAME, nameEs: p.NAME_ES || p.NAME_LONG || p.NAME, formal: p.FORMAL_EN || p.NAME,
      label: label ? [q(label[0]), q(label[1])] : null,
      area: totalArea,
      pop: p.POP_EST || 0, gdp: p.GDP_MD || 0,
      continent: p.CONTINENT || '', subregion: p.SUBREGION || '',
      economy: p.ECONOMY || '', income: p.INCOME_GRP || '',
      m7: p.MAPCOLOR7 || 1, m9: p.MAPCOLOR9 || 1, m13: p.MAPCOLOR13 || 1,
      rings,
    });
  }
  // Deterministic ids sorted by tag; large countries first for rasterization (enclaves last).
  records.sort((a, b) => (a.tag < b.tag ? -1 : a.tag > b.tag ? 1 : 0));
  records.forEach((r, i) => { r.id = i + 1; });
  const byTag = new Map(records.map((r) => [r.tag, r]));
  for (const r of records) {
    let minx = Infinity, miny = Infinity, maxx = -Infinity, maxy = -Infinity, n = 0;
    let sx = 0, sy = 0;
    for (const ring of r.rings) {
      for (let i = 0; i < ring.length; i += 2) {
        const x = ring[i] / 10, y = ring[i + 1] / 10;
        if (x < minx) minx = x; if (x > maxx) maxx = x;
        if (y < miny) miny = y; if (y > maxy) maxy = y;
      }
    }
    // Fallback label: centroid of the largest ring.
    if (!r.label) {
      let best = null, bestA = 0;
      for (const ring of r.rings) {
        const pts = [];
        for (let i = 0; i < ring.length; i += 2) pts.push([ring[i] / 10, ring[i + 1] / 10]);
        const a = ringArea(pts);
        if (a > bestA) { bestA = a; best = pts; }
      }
      if (best) {
        for (const [x, y] of best) { sx += x; sy += y; n += 1; }
        r.label = [q(sx / n), q(sy / n)];
      } else r.label = [q(minx), q(miny)];
    }
    r.bbox = [q(minx), q(miny), q(maxx), q(maxy)];
  }

  const world = {
    width: MAP_W, height: MAP_H, projection: 'equal-earth', margin: MARGIN,
    proj: { scale, offsetX, offsetY, minX, maxX, minY, maxY },
    playable: PLAYABLE,
    tagsInPack: records.filter((r) => packTags.has(r.tag)).length,
    countries: records.map((r) => ({
      i: r.id, t: r.tag, s: r.slot, n: r.name, es: r.nameEs,
      l: r.label, b: r.bbox, a: Math.round(r.area * 10) / 10,
      p: r.pop, g: r.gdp, c: r.continent, u: r.subregion, e: r.economy, y: r.income,
      m: [r.m7, r.m9, r.m13], poly: r.rings,
    })),
  };

  // --- Rasterize a small land mask for route validation ------------------------------------
  const maskW = 512, maskH = 256;
  const order = [...records].sort((a, b) => b.area - a.area);
  const paths = order.map((r) => r.rings.map((ring) => {
    let d = '';
    for (let i = 0; i < ring.length; i += 2) d += `${i === 0 ? 'M' : 'L'}${((ring[i] / 10) * maskW / MAP_W).toFixed(2)} ${((ring[i + 1] / 10) * maskH / MAP_H).toFixed(2)} `;
    return d + 'Z';
  }).join(' '));
  const svgMask = `<svg xmlns="http://www.w3.org/2000/svg" width="${maskW}" height="${maskH}" viewBox="0 0 ${maskW} ${maskH}"><rect width="100%" height="100%" fill="black"/>${paths.map((d) => `<path d="${d}" fill="white" fill-rule="evenodd"/>`).join('')}</svg>`;
  const maskRaw = await sharp(Buffer.from(svgMask)).greyscale().raw().toBuffer();
  const isLandAt = (x, y) => {
    const xi = Math.max(0, Math.min(maskW - 1, Math.floor((x * maskW) / MAP_W)));
    const yi = Math.max(0, Math.min(maskH - 1, Math.floor((y * maskH) / MAP_H)));
    return maskRaw[yi * maskW + xi] > 127;
  };

  // --- Admin-1 boundaries (all 294 available provinces: RUS, USA, IND, IDN, CHN, BRA, CAN, AUS, ZAF)
  const admin1ByTag = new Map();
  for (const f of admin1Src.features) {
    const p = f.properties;
    const tag = TAG_ALIASES[p.adm0_a3] || p.adm0_a3;
    if (!admin1ByTag.has(tag)) admin1ByTag.set(tag, []);
    const list = admin1ByTag.get(tag);
    for (const poly of geoPolygons(f.geometry)) {
      const outerMap = closeRing(poly.outer).map(([lon, lat]) => toMap(lon, lat));
      if (ringArea(outerMap) < 0.6) continue;
      const simp = simplify(outerMap, 0.7);
      if (simp.length < 3) continue;
      const ring = [];
      for (const [x, y] of simp) ring.push(q(x), q(y));
      list.push(ring);
    }
  }
  const admin1 = [...admin1ByTag.entries()].map(([tag, rings]) => ({ t: tag, r: rings }));

  // --- Hydrography -------------------------------------------------------------------------
  const rivers = [];
  for (const f of riversSrc.features) {
    const p = f.properties;
    if (p.scalerank > 5) continue;
    const lines = [];
    for (const line of f.geometry.type === 'LineString' ? [f.geometry.coordinates] : f.geometry.coordinates) {
      if (line.length < 2) continue;
      const pts = line.map(([lon, lat]) => toMap(lon, lat));
      const simp = simplify(pts, 0.45);
      if (simp.length < 2) continue;
      const flat = [];
      for (const [x, y] of simp) flat.push(q(x), q(y));
      lines.push(flat);
    }
    if (lines.length) rivers.push({ n: p.name || '', r: p.scalerank, l: lines });
  }
  const lakes = [];
  for (const f of lakesSrc.features) {
    const p = f.properties;
    if (p.scalerank > 5) continue;
    const polys = [];
    for (const poly of geoPolygons(f.geometry)) {
      const outer = closeRing(poly.outer).map(([lon, lat]) => toMap(lon, lat));
      const area = ringArea(outer);
      // Keep small lakes only when famous/scale-rank 1-3 (Caspian, Great Lakes, Victoria...).
      if (area < (p.scalerank <= 2 ? 0.6 : 4.0)) continue;
      const simp = simplify(outer, 0.5);
      if (simp.length < 3) continue;
      const ring = [];
      for (const [x, y] of simp) ring.push(q(x), q(y));
      polys.push(ring);
    }
    if (polys.length) lakes.push({ n: p.name || '', r: p.scalerank, p: polys });
  }

  // --- Urban footprints --------------------------------------------------------------------
  const urban = [];
  const urbanFeatures = urbanSrc.features.filter((f) => (f.properties.area_sqkm || 0) >= 280).sort((a, b) => b.properties.area_sqkm - a.properties.area_sqkm).slice(0, 420);
  for (const f of urbanFeatures) {
    const p = f.properties;
    const outerMap = closeRing(f.geometry.coordinates[0]).map(([lon, lat]) => toMap(lon, lat));
    const area = ringArea(outerMap);
    if (area < 0.8) continue;
    const simp = simplify(outerMap, 0.45);
    if (simp.length < 3) continue;
    const ring = [];
    for (const [x, y] of simp) ring.push(q(x), q(y));
    let cx = 0, cy = 0;
    for (const [x, y] of simp) { cx += x; cy += y; }
    urban.push({ a: Math.round(p.area_sqkm), c: [q(cx / simp.length), q(cy / simp.length)], p: ring });
  }

  // --- Cities ------------------------------------------------------------------------------
  const cities = [];
  for (const f of placesSrc.features) {
    const p = f.properties;
    const [lon, lat] = f.geometry.coordinates;
    const [x, y] = toMap(lon, lat);
    if (x < 0 || x > MAP_W || y < 0 || y > MAP_H) continue;
    cities.push({
      n: p.name, x: q(x), y: q(y), p: p.pop_max || 0, cap: p.adm0cap ? 1 : 0,
      wc: p.worldcity ? 1 : 0, meg: p.megacity ? 1 : 0, cc: p.iso_a2 || p.adm0_a3 || '',
      r: p.rank_max || 10, lr: p.labelrank || 8, lon, lat,
    });
  }
  cities.sort((a, b) => b.p - a.p || (a.n < b.n ? -1 : 1));

  // --- Airports, ports, marine labels ------------------------------------------------------
  const airports = [];
  for (const f of airportsSrc.features) {
    const p = f.properties;
    if (p.scalerank > 5) continue;
    const [lon, lat] = f.geometry.coordinates;
    const [x, y] = toMap(lon, lat);
    airports.push({ n: p.name || p.iata_code || '', x: q(x), y: q(y), i: p.iata_code || '', m: /major/.test(p.type || '') ? 1 : 0, r: p.scalerank || 5 });
  }
  const ports = [];
  for (const f of portsSrc.features) {
    const p = f.properties;
    if (p.scalerank > 5) continue;
    const [lon, lat] = f.geometry.coordinates;
    const [x, y] = toMap(lon, lat);
    ports.push({ n: p.name || '', x: q(x), y: q(y), r: p.scalerank || 5 });
  }
  const seas = [];
  for (const f of marineSrc.features) {
    const p = f.properties;
    let best = null, bestA = 0;
    for (const poly of geoPolygons(f.geometry)) {
      const pts = closeRing(poly.outer).map(([lon, lat]) => toMap(lon, lat));
      const a = ringArea(pts);
      if (a > bestA) { bestA = a; best = pts; }
    }
    if (!best || bestA < 180) continue;
    let cx = 0, cy = 0;
    for (const [x, y] of best) { cx += x; cy += y; }
    seas.push({ n: (p.name_en || p.name || '').replace(/\bOCEAN\b/g, 'Ocean').replace(/\bSea\b/gi, 'Sea'), x: q(cx / best.length), y: q(cy / best.length), a: Math.round(bestA), r: p.scalerank || 1 });
  }
  seas.sort((a, b) => b.a - a.a);

  // --- Decorative long-distance routes derived from real city pairs -----------------------
  // Purely cartographic (hidden below operational zoom, documented as decorative in docs/assets.md).
  const roadCities = cities.filter((c) => c.p >= 650000 || (c.cap && c.p >= 120000));
  const links = new Map();
  const railLinks = new Map();
  const consider = (list, k, maxPx, target) => {
    for (let i = 0; i < list.length; i += 1) {
      const a = list[i];
      const dists = [];
      for (let j = 0; j < list.length; j += 1) {
        if (i === j) continue;
        const b = list[j];
        const d = Math.hypot(a.x - b.x, a.y - b.y) / 10;
        if (d > 4 && d < maxPx) dists.push([d, j]);
      }
      dists.sort((p, q2) => p[0] - q2[0]);
      for (let n = 0; n < Math.min(k, dists.length); n += 1) {
        const j = dists[n][1];
        const key = i < j ? `${i}:${j}` : `${j}:${i}`;
        if (target.has(key)) continue;
        const b = list[j];
        const pts = haversineGreatCircle(a.lon, a.lat, b.lon, b.lat, 14).map(([lon, lat]) => toMap(lon, lat));
        let land = 0;
        for (const [x, y] of pts) if (isLandAt(x, y)) land += 1;
        if (land / pts.length < 0.93) continue;
        // Skip routes that wrap the antimeridian across the map seam.
        let jump = false;
        for (let t = 1; t < pts.length; t += 1) if (Math.abs(pts[t][0] - pts[t - 1][0]) > 600) jump = true;
        if (jump) continue;
        const flat = [];
        for (const [x, y] of pts) flat.push(q(x), q(y));
        target.set(key, { p: flat, a: a.p + b.p });
      }
    }
  };
  consider(roadCities.slice(0, 300), 3, 620, links);
  const railCities = cities.filter((c) => c.p >= 2500000).slice(0, 140);
  consider(railCities, 2, 520, railLinks);
  const roads = [
    ...[...links.values()].map((v) => ({ r: 0, p: v.p })),
    ...[...railLinks.values()].map((v) => ({ r: 1, p: v.p })),
  ];

  const detail = {
    admin1, rivers, lakes, urban,
    cities: cities.map(({ lon, lat, ...rest }) => rest),
    airports, ports, seas, roads,
  };

  await writeFile(join(outDir, 'world.json'), JSON.stringify(world));
  await writeFile(join(outDir, 'detail.json'), JSON.stringify(detail));
  const summary = {
    countries: records.length,
    inPack: world.tagsInPack,
    worldPt: records.reduce((s, r) => s + r.rings.reduce((t, ring) => t + ring.length / 2, 0), 0),
    admin1: admin1.reduce((s, a) => s + a.r.length, 0),
    rivers: rivers.length, lakes: lakes.length, urban: urban.length, cities: cities.length,
    airports: airports.length, ports: ports.length, seas: seas.length, roads: roads.length,
    worldBytes: JSON.stringify(world).length, detailBytes: JSON.stringify(detail).length,
  };
  console.log('map data built:', JSON.stringify(summary, null, 2));
}

await main();
