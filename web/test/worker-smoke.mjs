#!/usr/bin/env node
// Headless browser smoke for the WASM worker (paper Phase 0 exit): the eight-phase skeleton runs
// in a module Web Worker under Chromium, Firefox and WebKit, and the single-thread WASM hash
// equals the native hash recorded by redline-bench.
//
// Usage:
//   REDLINE_EXPECTED_HASH_10Y=<hex> REDLINE_EXPECTED_HASH_365=<hex> node web/test/worker-smoke.mjs
// (both env vars optional; without them the script still checks WASM-internal consistency).

import { createServer } from 'node:http';
import { readFile } from 'node:fs/promises';
import { extname, join, normalize, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium, firefox, webkit } from 'playwright';

const webRoot = resolve(fileURLToPath(new URL('..', import.meta.url)));
const MIME = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.wasm': 'application/wasm',
  '.json': 'application/json; charset=utf-8',
};

function startServer() {
  const server = createServer(async (req, res) => {
    try {
      const url = new URL(req.url, 'http://127.0.0.1');
      let rel = normalize(decodeURIComponent(url.pathname)).replace(/^([/\\])+/, '');
      if (rel === '' || rel.endsWith('/')) rel = join(rel, 'index.html');
      const file = resolve(webRoot, rel);
      if (!file.startsWith(webRoot)) {
        res.writeHead(403).end();
        return;
      }
      const body = await readFile(file);
      res.writeHead(200, {
        'content-type': MIME[extname(file)] ?? 'application/octet-stream',
        'cache-control': 'no-store',
      });
      res.end(body);
    } catch {
      res.writeHead(404, { 'content-type': 'text/plain' }).end('not found');
    }
  });
  return new Promise((resolvePromise) => {
    server.listen(0, '127.0.0.1', () => {
      const { port } = server.address();
      resolvePromise({ server, url: `http://127.0.0.1:${port}` });
    });
  });
}

const expected10y = process.env.REDLINE_EXPECTED_HASH_10Y ?? null;
const expected365 = process.env.REDLINE_EXPECTED_HASH_365 ?? null;

const engines = { chromium, firefox, webkit };
let failed = false;

const { server, url } = await startServer();
try {
  for (const [name, engine] of Object.entries(engines)) {
    const browser = await engine.launch({ headless: true });
    try {
      const page = await browser.newPage();
      const consoleErrors = [];
      page.on('pageerror', (e) => consoleErrors.push(String(e)));
      page.on('console', (msg) => {
        if (msg.type() === 'error') consoleErrors.push(msg.text());
      });
      await page.goto(`${url}/test/worker-smoke.html`);
      await page.waitForFunction(() => window.__smoke !== null, null, { timeout: 60_000 });
      const smoke = await page.evaluate(() => window.__smoke);
      const problems = [];
      if (!smoke.ok) problems.push(`worker error: ${smoke.error}`);
      if (consoleErrors.length) problems.push(`console errors: ${consoleErrors.join(' | ')}`);
      if (smoke.ok) {
        if (smoke.rulesVersion !== 10) problems.push(`rulesVersion ${smoke.rulesVersion}`);
        if (smoke.phaseCount !== 8) problems.push(`phaseCount ${smoke.phaseCount}`);
        if (smoke.replay365 !== smoke.solo365) problems.push('replay_hash(365) != SoloSession(365)');
        if (smoke.soloHash !== smoke.solo365) problems.push('SoloSession.hash() != last advance');
        if (smoke.restoredHashBefore !== smoke.solo365) problems.push('restored snapshot hash differs');
        if (!smoke.continuedEqual) problems.push('continued session diverged after restore');
        if (smoke.deltaBytes <= 0 || smoke.deltaBytes !== smoke.deltaLen) problems.push('delta frame missing');
        if (!smoke.corruptRejected) problems.push('corrupt snapshot was not rejected');
        if (expected10y && smoke.replay10y !== expected10y) {
          problems.push(`10-year WASM hash ${smoke.replay10y} != native ${expected10y}`);
        }
        if (expected365 && smoke.replay365 !== expected365) {
          problems.push(`365-day WASM hash ${smoke.replay365} != native ${expected365}`);
        }
      }
      if (problems.length) {
        failed = true;
        console.error(`✗ ${name}: ${problems.join('; ')}`);
      } else {
        console.log(
          `✓ ${name}: 10y=${smoke.replay10y} 365d=${smoke.replay365} snapshot=${smoke.snapshotBytes}B delta=${smoke.deltaBytes}B`,
        );
      }
    } finally {
      await browser.close();
    }
  }
} finally {
  server.close();
}

if (failed) process.exit(1);
