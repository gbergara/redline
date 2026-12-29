#!/usr/bin/env node
// Generate the PWA icon set from the original Redline brand mark (BrandMark reticle + red line).
// Outputs committed static assets under web/public/icons so the Vite build copies them and the
// post-build service worker precaches them. Run with `npm run pwa:icons --workspace web`.
import { mkdir, writeFile } from 'node:fs/promises';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import sharp from 'sharp';

const here = dirname(fileURLToPath(import.meta.url));
const outDir = resolve(here, '..', 'public', 'icons');

const BG = '#070b0f';
const PAPER = '#eae4d6';
const BRASS = '#f0cd85';
const RED = '#e5484d';

function mark(scale = 1, offset = 0) {
  const t = `translate(${16 * (1 - scale) + offset} ${16 * (1 - scale) + offset}) scale(${scale})`;
  return `<g transform="${t}" fill="none" stroke-linecap="round" stroke-linejoin="round">
    <g stroke="${BRASS}" stroke-width="2.4">
      <path d="M17.75 4.94 A11.2 11.2 0 0 1 27.06 14.25"/>
      <path d="M27.06 17.75 A11.2 11.2 0 0 1 17.75 27.06"/>
      <path d="M14.25 27.06 A11.2 11.2 0 0 1 4.94 17.75"/>
      <path d="M4.94 14.25 A11.2 11.2 0 0 1 14.25 4.94"/>
      <path d="M7.6 16 H12.2 M19.8 16 H24.4"/>
    </g>
    <path d="M16 2.4 V29.6" stroke="${RED}" stroke-width="2.8"/>
    <circle cx="16" cy="16" r="3.2" fill="${PAPER}"/>
  </g>`;
}

function iconSvg(size, maskable = false) {
  // 64×64 canvas: standard icon uses a 36/64 mark; maskable keeps a 20% safe margin (28/64 mark).
  const scale = maskable ? 28 / 32 : 36 / 32;
  const offset = maskable ? 18 : 14;
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 64 64">
    <rect width="64" height="64" fill="${BG}"/>
    <rect x="1" y="1" width="62" height="62" rx="10" fill="none" stroke="rgba(215,178,108,0.24)" stroke-width="1"/>
    <g transform="translate(${offset} ${offset})">${mark(scale)}</g>
  </svg>`;
}

function faviconSvg() {
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32">
    <rect width="32" height="32" rx="5" fill="${BG}"/>
    ${mark(0.9, 0)}
  </svg>\n`;
}

async function main() {
  await mkdir(outDir, { recursive: true });
  await writeFile(join(outDir, 'favicon.svg'), faviconSvg());
  for (const [name, size, maskable] of [
    ['icon-192.png', 192, false],
    ['icon-512.png', 512, false],
    ['maskable-512.png', 512, true],
    ['apple-touch-icon.png', 180, false],
  ]) {
    const svg = Buffer.from(iconSvg(size, maskable));
    await sharp(svg).png().toFile(join(outDir, name));
  }
  console.log(`pwa icons: wrote ${outDir} (192/512/maskable-512/apple-touch/favicon.svg)`);
}

await main();
