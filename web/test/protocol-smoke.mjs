#!/usr/bin/env node
// Headless browser smoke for the revision-fenced worker protocol (paper §05):
// init → cmd/ack → advance(1) → advance(8) → projection → save → advance → restore → advance.
// Runs in Chromium, Firefox and WebKit, exactly like the wasm worker smoke.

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
      if (!file.startsWith(webRoot)) return res.writeHead(403).end();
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
      resolvePromise({ server, url: `http://127.0.0.1:${server.address().port}` });
    });
  });
}

const { server, url } = await startServer();
let failed = false;
try {
  for (const [name, engine] of Object.entries({ chromium, firefox, webkit })) {
    const browser = await engine.launch({ headless: true });
    try {
      const page = await browser.newPage();
      const errors = [];
      page.on('pageerror', (e) => errors.push(String(e)));
      page.on('console', (m) => {
        if (m.type() === 'error') errors.push(m.text());
      });
      await page.goto(`${url}/test/protocol-smoke.html`);
      await page.waitForFunction(() => window.__protocol !== null, null, { timeout: 60_000 });
      const r = await page.evaluate(() => window.__protocol);
      const problems = [];
      if (!r.ok) problems.push(`protocol error: ${r.error}`);
      if (errors.length) problems.push(`console: ${errors.join(' | ')}`);
      if (r.ok) {
        if (r.initialCountries !== 12) problems.push('expected 12 countries');
        if (r.header.ruleVersion !== 10) problems.push(`ruleVersion ${r.header.ruleVersion}`);
        if (r.tick1.tick !== 0 || r.tick1.revAfter !== 1) problems.push('tick1 rev fence');
        if (r.tick1.deltaBytes <= 0) problems.push('missing delta for tick1');
        if (r.tick1.rejected.length !== 0) problems.push(`unexpected rejections ${r.tick1.rejected}`);
        if (r.tick2.tick !== 8 || r.tick2.revAfter !== 9) problems.push('tick2 rev fence');
        if (r.projectionTick !== 9) problems.push('projection tick mismatch');
        if (r.policyActive !== 1) problems.push('policy did not surface in projection');
        if (r.snapshotBytes <= 0) problems.push('empty snapshot');
        if (r.restored.tick !== 9 || r.restored.rev !== 9) problems.push('restore position mismatch');
        if (r.afterSaveHash !== r.afterRestoreHash) {
          problems.push(`restore diverged: ${r.afterSaveHash} vs ${r.afterRestoreHash}`);
        }
        if (r.badTicksCode !== 'sim.ticksOutOfRange') problems.push(`bad ticks code ${r.badTicksCode}`);
      }
      if (problems.length) {
        failed = true;
        console.error(`✗ ${name}: ${problems.join('; ')}`);
      } else {
        console.log(
          `✓ ${name}: tick1=${r.tick1.hash.slice(0, 8)}… snapshot=${r.snapshotBytes}B restored hash=${r.afterRestoreHash.slice(0, 8)}…`,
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
