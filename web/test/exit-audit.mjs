#!/usr/bin/env node
// Phase 1 exit-audit harness: bundle budgets, cold start, 10-year deterministic soak through
// the built worker in Chromium/Firefox/WebKit, and the ~4 ticks/s auto-run loop.
//
// Usage: node web/test/exit-audit.mjs   (expects web/dist from `npm run build --workspace web`)

import { createServer } from 'node:http';
import { readFile, readdir, stat } from 'node:fs/promises';
import { gzipSync } from 'node:zlib';
import { extname, join, normalize, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium, firefox, webkit } from 'playwright';

const webRoot = resolve(fileURLToPath(new URL('..', import.meta.url)));
const distRoot = join(webRoot, 'dist');
const SUBPATH = '/redline/latest/';

const BUDGETS = {
  shellGz: 300 * 1024,
  wasmGz: 1.5 * 1024 * 1024,
  firstLoadGz: 5 * 1024 * 1024,
  coldStartMs: 1500,
  tickP95Ms: 12,
};

const MIME = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.wasm': 'application/wasm',
  '.json': 'application/json; charset=utf-8',
  '.svg': 'image/svg+xml',
};

function startServer() {
  const server = createServer(async (req, res) => {
    try {
      const url = new URL(req.url, 'http://127.0.0.1');
      if (!url.pathname.startsWith(SUBPATH)) {
        res.writeHead(404, { 'content-type': 'text/plain' }).end('not found');
        return;
      }
      let rel = normalize(decodeURIComponent(url.pathname.slice(SUBPATH.length))).replace(/^([/\\])+/, '');
      if (rel === '' || rel === '.' || rel.endsWith('/')) rel = join(rel, 'index.html');
      if (rel.startsWith('.')) rel = 'index.html';
      const file = resolve(distRoot, rel);
      if (!file.startsWith(distRoot)) {
        res.writeHead(403).end();
        return;
      }
      const info = await stat(file);
      if (info.isDirectory()) {
        res.writeHead(404, { 'content-type': 'text/plain' }).end('not found');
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
      resolvePromise({ server, url: `http://127.0.0.1:${server.address().port}` });
    });
  });
}

async function walk(dir) {
  const out = [];
  for (const entry of await readdir(dir, { withFileTypes: true })) {
    const full = join(dir, entry.name);
    if (entry.isDirectory()) out.push(...(await walk(full)));
    else out.push(full);
  }
  return out;
}

async function checkBudgets() {
  const files = await walk(distRoot);
  const entries = [];
  let totalGz = 0;
  for (const file of files) {
    const rel = file.slice(distRoot.length + 1);
    const raw = await readFile(file);
    const gz = gzipSync(raw, { level: 9 }).byteLength;
    entries.push({ rel, raw: raw.byteLength, gz });
    totalGz += gz;
  }
  const indexHtml = await readFile(join(distRoot, 'index.html'), 'utf8');
  const mainJsMatch = /src="\.\/(assets\/[^"]+\.js)"/.exec(indexHtml);
  const mainCssMatch = /href="\.\/(assets\/[^"]+\.css)"/.exec(indexHtml);
  const mainJs = mainJsMatch ? entries.find((e) => e.rel === mainJsMatch[1]) : undefined;
  const mainCss = mainCssMatch ? entries.find((e) => e.rel === mainCssMatch[1]) : undefined;
  const worker = entries.find((e) => /sim\.worker-.*\.js$/.test(e.rel));
  const html = entries.find((e) => e.rel === 'index.html');
  const wasm = entries.find((e) => e.rel.endsWith('.wasm'));
  const shellGz = (html?.gz ?? 0) + (mainCss?.gz ?? 0) + (mainJs?.gz ?? 0) + (worker?.gz ?? 0);
  const pixiChunks = entries.filter((e) => /PixiMap|pixi|Renderer|Filter|webworkerAll|browserAll|getTexel/.test(e.rel));
  const problems = [];
  if (!mainJs || !mainCss || !worker || !html || !wasm) problems.push('dist missing an expected asset');
  if (shellGz > BUDGETS.shellGz) problems.push(`shell gz ${shellGz} > ${BUDGETS.shellGz}`);
  if ((wasm?.gz ?? 0) > BUDGETS.wasmGz) problems.push(`wasm gz ${wasm?.gz} > ${BUDGETS.wasmGz}`);
  if (totalGz > BUDGETS.firstLoadGz) problems.push(`total dist gz ${totalGz} > ${BUDGETS.firstLoadGz}`);
  console.log(
    `budgets: shell=${(shellGz / 1024).toFixed(1)} KB gz (≤300), wasm=${((wasm?.gz ?? 0) / 1024).toFixed(1)} KB gz (≤1536), ` +
      `lazy-pixi=${(pixiChunks.reduce((s, e) => s + e.gz, 0) / 1024).toFixed(1)} KB gz, total=${(totalGz / 1024).toFixed(1)} KB gz (≤5120)`,
  );
  if (problems.length) {
    for (const p of problems) console.error(`✗ budget: ${p}`);
    return false;
  }
  return true;
}

async function waitReady(page) {
  await page.waitForFunction(
    () => document.querySelector('[data-testid="hud"]')?.getAttribute('data-status') === 'ready',
    null,
    { timeout: 30000 },
  );
}

async function measureColdStart(engine, url) {
  const browser = await engine.launch({ headless: true });
  const samples = [];
  try {
    for (let i = 0; i < 3; i += 1) {
      const context = await browser.newContext();
      await context.addInitScript(() => {
        window.__auditStart = performance.now();
      });
      const page = await context.newPage();
      await page.goto(`${url}${SUBPATH}`);
      await waitReady(page);
      const elapsed = await page.evaluate(() => performance.now() - window.__auditStart);
      samples.push(elapsed);
      await context.close();
    }
  } finally {
    await browser.close();
  }
  const sorted = [...samples].sort((a, b) => a - b);
  return { samples, median: sorted[1] };
}

async function soak(engine, url, workerPath, sliceSize, seed = 42) {
  const browser = await engine.launch({ headless: true });
  try {
    const context = await browser.newContext();
    const page = await context.newPage();
    const errors = [];
    page.on('pageerror', (e) => errors.push(String(e)));
    page.on('console', (msg) => {
      if (msg.type() === 'error') errors.push(msg.text());
    });
    await page.goto(`${url}${SUBPATH}`);
    await waitReady(page);
    const result = await page.evaluate(
      async ({ workerUrl, slice, seedValue, days }) => {
        const worker = new Worker(new URL(workerUrl, location.href), { type: 'module' });
        const pending = new Map();
        let readyResolve;
        let readyReject;
        const ready = new Promise((resolve, reject) => {
          readyResolve = resolve;
          readyReject = reject;
        });
        let nextRequest = 1;
        worker.onerror = (event) => readyReject(new Error(event.message || 'worker error'));
        worker.onmessage = (event) => {
          const msg = event.data;
          if (msg.t === 'ready') {
            readyResolve(msg.header);
          } else if (msg.t === 'tick') {
            const waiter = pending.get(msg.requestId);
            if (waiter) {
              pending.delete(msg.requestId);
              waiter.resolve(msg);
            }
          } else if (msg.t === 'failed') {
            readyReject(new Error(msg.code));
            for (const waiter of pending.values()) waiter.reject(new Error(msg.code));
            pending.clear();
          }
        };
        worker.postMessage({ t: 'init', seed: seedValue });
        const header = await ready;
        const durations = [];
        let simulated = 0;
        let lastReport = null;
        let lastProjection = null;
        while (simulated < days) {
          const ticks = Math.min(slice, days - simulated);
          const requestId = nextRequest++;
          const started = performance.now();
          const msg = await new Promise((resolve, reject) => {
            pending.set(requestId, { resolve, reject });
            worker.postMessage({ t: 'advance', ticks, requestId });
          });
          durations.push(performance.now() - started);
          simulated += ticks;
          lastReport = typeof msg.report === 'string' ? JSON.parse(msg.report) : msg.report;
          lastProjection = typeof msg.projection === 'string' ? JSON.parse(msg.projection) : msg.projection;
        }
        worker.terminate();
        const total = durations.reduce((s, v) => s + v, 0);
        const sorted = [...durations].sort((a, b) => a - b);
        const p95 = sorted[Math.min(sorted.length - 1, Math.ceil(sorted.length * 0.95) - 1)];
        return {
          header,
          slices: durations.length,
          totalMs: total,
          meanTickMs: total / days,
          p95SliceMs: p95,
          p95TickMs: p95 / slice,
          maxSliceMs: sorted[sorted.length - 1],
          hash: lastReport?.hash ?? '',
          tick: lastProjection?.tick ?? -1,
          rev: lastReport?.revAfter ?? -1,
        };
      },
      { workerUrl: workerPath, slice: sliceSize, seedValue: seed, days: 3650 },
    );
    if (errors.length) throw new Error(`console errors during soak: ${errors.join(' | ')}`);
    return result;
  } finally {
    await browser.close();
  }
}

async function measureAutoRate(url) {
  const browser = await chromium.launch({ headless: true });
  try {
    const context = await browser.newContext();
    const page = await context.newPage();
    await page.goto(`${url}${SUBPATH}`);
    await waitReady(page);
    // Dismiss the landing screen the same way a returning player does (Continue).
    await page.waitForSelector('[data-testid="landing-continue"]', { timeout: 10000 }).catch(() => {});
    await page.waitForFunction(() => {
      const b = document.querySelector('[data-testid="landing-continue"]');
      return !b || !b.disabled;
    }, null, { timeout: 10000 }).catch(() => {});
    if (await page.locator('[data-testid="landing-continue"]').count()) {
      await page.click('[data-testid="landing-continue"]').catch(() => {});
      await page.waitForSelector('[data-testid="landing"]', { state: 'detached', timeout: 5000 }).catch(() => {});
    }
    const before = Number(await page.getAttribute('[data-testid="hud"]', 'data-tick'));
    const started = Date.now();
    await page.click('[data-testid="auto-run"]');
    await page.waitForTimeout(3000);
    await page.click('[data-testid="pause"]');
    const elapsed = (Date.now() - started) / 1000;
    const after = Number(await page.getAttribute('[data-testid="hud"]', 'data-tick'));
    await context.close();
    return { ticks: after - before, seconds: elapsed, rate: (after - before) / elapsed };
  } finally {
    await browser.close();
  }
}

async function main() {
  let failed = false;
  if (!(await checkBudgets())) failed = true;
  const { server, url } = await startServer();
  try {
    const engines = { chromium, firefox, webkit };
    const workerFile = (await readdir(join(distRoot, 'assets'))).find((f) => /^sim\.worker-.*\.js$/.test(f));
    if (!workerFile) throw new Error('sim.worker asset not found');
    const workerPath = `${SUBPATH}assets/${workerFile}`;

    const coldStarts = {};
    for (const [name, engine] of Object.entries(engines)) {
      const cold = await measureColdStart(engine, url);
      coldStarts[name] = cold;
      const pass = cold.median <= BUDGETS.coldStartMs;
      if (!pass) failed = true;
      console.log(
        `${pass ? '✓' : '✗'} cold start ${name}: median ${cold.median.toFixed(0)} ms ` +
          `[${cold.samples.map((s) => s.toFixed(0)).join(', ')}] (≤ ${BUDGETS.coldStartMs} ms)`,
      );
    }

    const hashes = new Map();
    for (const [name, engine] of Object.entries(engines)) {
      const run = await soak(engine, url, workerPath, 8);
      hashes.set(name, run.hash);
      const pass =
        run.tick === 3650 && run.rev === 3650 && run.p95TickMs <= BUDGETS.tickP95Ms && run.hash.length === 32;
      if (!pass) failed = true;
      console.log(
        `${pass ? '✓' : '✗'} 10-year soak ${name}: tick=${run.tick} rev=${run.rev} hash=${run.hash.slice(0, 12)}… ` +
          `mean ${run.meanTickMs.toFixed(3)} ms/tick, p95 slice ${run.p95SliceMs.toFixed(2)} ms ` +
          `(~${run.p95TickMs.toFixed(3)} ms/tick, ≤ ${BUDGETS.tickP95Ms}), total ${run.totalMs.toFixed(0)} ms over ${run.slices} slices`,
      );
    }
    const distinct = new Set(hashes.values());
    if (distinct.size !== 1) {
      failed = true;
      console.error(`✗ 10-year hash differs across engines: ${[...hashes.entries()].map(([k, v]) => `${k}=${v}`).join(', ')}`);
    } else {
      console.log(`✓ 10-year hash identical in chromium, firefox, webkit: ${[...hashes.values()][0]}`);
    }

    // Slice-size independence: advancing 1 day at a time must produce the same 10-year hash.
    const oneByOne = await soak(chromium, url, workerPath, 1);
    const sliceIndependent = oneByOne.hash === hashes.get('chromium') && oneByOne.tick === 3650;
    if (!sliceIndependent) failed = true;
    console.log(
      `${sliceIndependent ? '✓' : '✗'} slice-size independence (chromium, 1-day slices): ` +
        `hash=${oneByOne.hash.slice(0, 12)}… mean ${oneByOne.meanTickMs.toFixed(3)} ms/tick`,
    );

    const auto = await measureAutoRate(url);
    const autoOk = auto.rate >= 2.5 && auto.rate <= 5.5;
    if (!autoOk) failed = true;
    console.log(
      `${autoOk ? '✓' : '✗'} auto-run chromium: ${auto.ticks} ticks in ${auto.seconds.toFixed(1)} s = ${auto.rate.toFixed(2)} ticks/s (target ~4)`,
    );

    // A user-driven cold-start auto-run path is covered by app-smoke; export for the report.
    const coldMedian = Math.max(...Object.values(coldStarts).map((c) => c.median));
    console.log(
      `summary: worst cold start ${coldMedian.toFixed(0)} ms, 10-year hash ${[...hashes.values()][0]}, ` +
        `auto-run ${auto.rate.toFixed(2)} ticks/s`,
    );
  } finally {
    server.close();
  }
  if (failed) process.exit(1);
}

await main();
