#!/usr/bin/env node
// Static audit of the map terrain shader: uniform/sampler inventory, quality-gate branches and
// texture-call sites. Used by the GPU profile report so shader-cost changes are visible in review.
import { readFile } from 'node:fs/promises';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const shaderPath = resolve(here, '..', 'src', 'map', 'shader.ts');

export async function auditShader(path = shaderPath) {
  const source = await readFile(path, 'utf8');
  const match = source.match(/const FRAGMENT = `([\s\S]*?)`;/);
  if (!match) throw new Error('shader audit: FRAGMENT template not found');
  const fragment = match[1];
  const uniforms = [];
  for (const m of fragment.matchAll(/^\s*uniform\s+(?:(?:highp|mediump|lowp)\s+)?(\w+)\s+(\w+)\s*;/gm)) {
    uniforms.push({ type: m[1], name: m[2], sampler: m[1] === 'sampler2D' });
  }
  const samplers = uniforms.filter((u) => u.sampler).map((u) => u.name);
  const scalars = uniforms.filter((u) => !u.sampler).map((u) => `${u.type} ${u.name}`);
  const gates = fragment
    .split('\n')
    .map((line) => line.trim())
    .filter((line) => line.includes('uQuality'));
  const textureCalls = [...fragment.matchAll(/texture\s*\(/g)].length;
  const idTaps = [...fragment.matchAll(/idPx\s*\(/g)].length - 1; // minus declaration
  const elevTaps = [...fragment.matchAll(/elevPx\s*\(/g)].length - 1;
  const steps = /nSteps\s*=\s*uQuality\s*>=\s*2\.5\s*\?\s*(\d+)\s*:\s*(\d+)/.exec(fragment);
  const shadowSteps = steps ? { high: Number(steps[2]), ultra: Number(steps[1]) } : null;
  return {
    source: 'web/src/map/shader.ts',
    fragmentLines: fragment.split('\n').length,
    uniformCount: uniforms.length,
    scalarUniforms: scalars,
    samplerCount: samplers.length,
    samplers,
    textureCallsInSource: textureCalls,
    elevPxCallsInSource: elevTaps,
    idPxCallsInSource: idTaps,
    shadowLoopSteps: shadowSteps,
    qualityGates: gates,
    tiers: {
      softwareLite: { uniform: 0, path: 'early-return fast path (albedo + political tint + coast ocean)', textureTaps: 'low single-digit' },
      integrated: { uniform: 1, path: 'full shader, AA + 2-step shadow (no macro shadow loop)' },
      desktop: { uniform: 2, path: 'full shader, AA + 4-step shadow + macro relief' },
      ultra: { uniform: 3, path: 'full shader, AA + 6-step shadow + macro relief' },
    },
  };
}

const isMain = process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isMain) {
  console.log(JSON.stringify(await auditShader(), null, 2));
}
