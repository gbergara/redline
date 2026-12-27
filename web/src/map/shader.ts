// PixiJS 8 full-viewport terrain shader: bathymetry + ocean surface, shaded relief with
// hillshade/valley shadow/snow line, terrain-aware political tint from a polity LUT, cloud shadows
// and day/dusk/night lighting. All sampling is anchored to world map coordinates (design px) so
// every layer stays registered while panning and zooming.

import { GlProgram, Mesh, MeshGeometry, Shader, UniformGroup, type Texture } from 'pixi.js';

const VERTEX = `#version 300 es
precision highp float;
in vec2 aPosition;
out vec2 vScreen;
uniform vec2 uViewport;
uniform mat3 uProjectionMatrix;
uniform mat3 uWorldTransformMatrix;
uniform mat3 uTransformMatrix;

void main() {
  vec2 p = aPosition * uViewport;
  vScreen = p;
  mat3 mvp = uProjectionMatrix * uWorldTransformMatrix * uTransformMatrix;
  gl_Position = vec4((mvp * vec3(p, 1.0)).xy, 0.0, 1.0);
}
`;

const FRAGMENT = `#version 300 es
precision highp float;

in vec2 vScreen;
out vec4 finalColor;

uniform vec2 uViewport;
uniform vec2 uCam;
uniform float uScale;      // screen px per design px
uniform float uZoomRel;    // zoom relative to fit (1 = world)
uniform float uTime;
uniform float uQuality;    // 0 low, 1 medium, 2 high, 3 ultra
uniform float uTint;       // political tint strength 0..1
uniform float uLutMix;     // 0 -> LUT A, 1 -> LUT B
uniform float uNight;      // 0..1
uniform float uDusk;       // 0..1
uniform float uClouds;     // cloud shadow strength
uniform float uSelected;   // selected polity id (0 none)
uniform float uHover;      // hovered polity id (0 none)
uniform float uHaze;       // atmospheric perspective at low zoom

uniform sampler2D uHeight;
uniform sampler2D uAlbedo;
uniform sampler2D uPolity;
uniform sampler2D uCoast;
uniform sampler2D uLights;
uniform sampler2D uNoise;
uniform sampler2D uLat;
uniform sampler2D uLutA;
uniform sampler2D uLutB;

const vec2 MAP = vec2(2048.0, 1024.0);
const vec3 SUN = normalize(vec3(-0.54, -0.60, 0.59));

float elevAt(vec2 uv) {
  float v = texture(uHeight, uv).r * 255.0;
  if (v >= 128.0) {
    float t = (v - 128.0) / 127.0;
    return 6500.0 * t * t;
  }
  float t = 1.0 - v / 127.0;
  return -9000.0 * t * t;
}

float elevPx(vec2 p) {
  return elevAt(clamp(p / MAP, vec2(0.0005), vec2(0.9995)));
}

float idPx(vec2 p) {
  return floor(texture(uPolity, clamp(p / MAP, vec2(0.0002), vec2(0.9998))).r * 255.0 + 0.5);
}

float lum(vec3 c) {
  return dot(c, vec3(0.2126, 0.7152, 0.0722));
}

vec3 politicalTint(float id) {
  float u = (id + 0.5) / 256.0;
  vec3 a = texture(uLutA, vec2(u, 0.5)).rgb;
  vec3 b = texture(uLutB, vec2(u, 0.5)).rgb;
  return mix(a, b, uLutMix);
}

void main() {
  vec2 mapPx = (vScreen - 0.5 * uViewport) / uScale + uCam;
  vec2 uv = mapPx / MAP;

  // Software-rasteriser fast path (uQuality 0): albedo + political tint + coast-distance ocean
  // with a handful of texture taps. Keeps SwiftShader/llvmpipe browsers responsive; hardware GPUs
  // and explicit quality selections always take the full shader below.
  if (uQuality < 0.25) {
    float idL = idPx(mapPx);
    float coastL = texture(uCoast, uv).r * 255.0;
    float cs = (coastL - 128.0) * (24.0 / 127.0);
    vec3 albL = texture(uAlbedo, uv).rgb;
    vec3 pcL = politicalTint(idL);
    vec3 landCol = pow(max(albL * 1.54, 0.0), vec3(0.92));
    float blL = lum(landCol);
    vec3 tintL = clamp(landCol * (0.50 + 1.00 * pcL) * 1.16, 0.0, 1.6);
    landCol = mix(landCol, mix(tintL, pcL * (0.42 + 0.95 * blL), 0.34), uTint * 0.92);
    float dSea = clamp(-cs / 42.0, 0.0, 1.0);
    vec3 oc = mix(vec3(0.150, 0.318, 0.300), vec3(0.040, 0.116, 0.150), smoothstep(0.0, 0.34, dSea));
    oc = mix(oc, vec3(0.020, 0.058, 0.094), smoothstep(0.28, 0.68, dSea));
    oc = mix(oc, vec3(0.012, 0.028, 0.052), smoothstep(0.62, 1.0, dSea));
    oc = mix(oc, vec3(0.62, 0.78, 0.80), (1.0 - smoothstep(0.0, 1.3, max(0.0, -cs))) * 0.16);
    oc = mix(oc, oc * vec3(1.0, 0.84, 0.76) + vec3(0.025, 0.012, 0.020), uDusk * 0.55);
    landCol = mix(landCol, landCol * vec3(1.03, 0.86, 0.72) + vec3(0.028, 0.011, 0.016), uDusk * 0.62);
    if (uNight > 0.001) {
      vec3 nl = landCol * vec3(0.14, 0.22, 0.37) + vec3(0.003, 0.006, 0.014);
      nl += vec3(1.0, 0.62, 0.30) * texture(uLights, uv).r * 1.25;
      landCol = mix(landCol, nl, uNight);
      vec3 no = oc * vec3(0.16, 0.22, 0.35) + vec3(0.002, 0.005, 0.012);
      oc = mix(oc, no, uNight);
    }
    vec3 liteCol = mix(oc, landCol, smoothstep(-1.2, 1.2, cs));
    liteCol = mix(liteCol, vec3(0.105, 0.145, 0.170), uHaze);
    finalColor = vec4(clamp(liteCol, 0.0, 1.0), 1.0);
    return;
  }

  // --- Base samples --------------------------------------------------------------------
  float hC = texture(uHeight, uv).r;
  float elev = elevAt(uv);
  float id = idPx(mapPx);

  // Anti-aliased land coverage from four extra polity taps in screen space.
  float aa = 0.55 / uScale;
  float landFrac = step(0.5, id);
  if (uQuality >= 0.5) {
    float l2 = step(0.5, idPx(mapPx + vec2(aa, aa * 0.4)));
    float l3 = step(0.5, idPx(mapPx + vec2(-aa, aa * 0.4)));
    float l4 = step(0.5, idPx(mapPx + vec2(aa * 0.4, -aa)));
    float l5 = step(0.5, idPx(mapPx + vec2(aa * 0.4, aa)));
    landFrac = (landFrac + l2 + l3 + l4 + l5) * 0.2;
  }

  float coastV = texture(uCoast, uv).r * 255.0;
  float coastSigned = (coastV - 128.0) * (24.0 / 127.0); // design px: + inland, - ocean

  vec4 nA = texture(uNoise, mapPx * (1.0 / 512.0));
  vec4 nB = texture(uNoise, mapPx * (1.0 / 113.0));
  vec4 nC = texture(uNoise, mapPx * (1.0 / 29.0));
  float detailVis = smoothstep(1.15, 4.2, uZoomRel);
  float farVis = smoothstep(1.0, 2.2, uZoomRel);

  // =================================== OCEAN ==========================================
  float depth = max(0.0, -elev);
  float dNorm = clamp(depth / 6200.0, 0.0, 1.0);
  vec3 cAbyss = vec3(0.012, 0.028, 0.052);
  vec3 cBasin = vec3(0.020, 0.058, 0.094);
  vec3 cSlope = vec3(0.040, 0.116, 0.150);
  vec3 cShelf = vec3(0.074, 0.196, 0.208);
  vec3 cShallow = vec3(0.158, 0.330, 0.310);
  vec3 ocean = mix(cShelf, cSlope, smoothstep(0.012, 0.095, dNorm));
  ocean = mix(ocean, cBasin, smoothstep(0.075, 0.24, dNorm));
  ocean = mix(ocean, cAbyss, smoothstep(0.20, 0.62, dNorm));
  float shelf = smoothstep(-24.0, -1.0, coastSigned);
  ocean = mix(ocean, mix(cShelf, cShallow, shelf * 0.8), shelf * 0.72);

  // Blue Marble ocean chroma adds mid-ocean ridges and basin variation (clamped against sparkle).
  vec3 alb = texture(uAlbedo, uv).rgb;
  vec3 oceanAlb = clamp(alb, vec3(0.0, 0.018, 0.032), vec3(0.060, 0.112, 0.142));
  ocean = mix(ocean, ocean * 0.62 + oceanAlb * vec3(0.62, 0.98, 1.18), 0.34 * (1.0 - 0.35 * dNorm));

  // Animated surface normals from finite-difference noise taps (smooth, no derivative sparkle).
  float waveVis = smoothstep(1.2, 5.5, uZoomRel);
  float t = uTime;
  vec2 wuv1 = mapPx / 215.0 + vec2(t * 0.0030, -t * 0.0020);
  vec2 wuv2 = mapPx / 82.0 + vec2(-t * 0.0046, t * 0.0031);
  float we = 1.0 / 256.0;
  float w0 = texture(uNoise, wuv1).r * 0.64 + texture(uNoise, wuv2).g * 0.36;
  float wx = texture(uNoise, wuv1 + vec2(we, 0.0)).r * 0.64 + texture(uNoise, wuv2 + vec2(we, 0.0)).g * 0.36;
  float wy = texture(uNoise, wuv1 + vec2(0.0, we)).r * 0.64 + texture(uNoise, wuv2 + vec2(0.0, we)).g * 0.36;
  vec2 wg = vec2(wx - w0, wy - w0) * (13.0 + 34.0 * waveVis);
  vec3 waveN = normalize(vec3(-wg.x, -wg.y, 1.0));
  vec3 halfV = normalize(SUN + vec3(0.0, 0.0, 1.0));
  float specNdH = max(dot(waveN, halfV), 0.0);
  float glint = pow(specNdH, 80.0) * (0.05 + 0.22 * waveVis) * (1.0 - 0.55 * shelf);
  float sheen = pow(specNdH, 6.0) * 0.045;
  ocean += vec3(0.80, 0.91, 1.0) * (glint + sheen);
  ocean *= 0.975 + 0.055 * texture(uNoise, mapPx / 260.0 + vec2(t * 0.0014, t * 0.0010)).r;

  // Coastal foam: broken, restrained bands hugging the shoreline.
  float distSea = max(0.0, -coastSigned);
  float foamW = 0.45 + 1.35 / max(uScale, 0.25);
  float foamNoise = texture(uNoise, mapPx / 19.0 + vec2(t * 0.006, -t * 0.003)).b * 0.62
                  + texture(uNoise, mapPx / 67.0).a * 0.38;
  float foam = 1.0 - smoothstep(0.0, foamW, distSea);
  foam *= 0.25 + 0.75 * smoothstep(0.30, 0.72, foamNoise * 0.68 + 0.44 * (1.0 - distSea / foamW));
  foam *= smoothstep(-0.25, 0.55, distSea);
  ocean = mix(ocean, vec3(0.62, 0.78, 0.80), clamp(foam * 0.46, 0.0, 0.68));

  // ==================================== LAND ==========================================
  vec3 base = alb * 1.54;
  float bl = lum(base);
  base = mix(vec3(bl), base, 1.07);
  base = pow(max(base, 0.0), vec3(0.92));

  // Multi-scale gradient (micro / meso / macro) for relief lighting.
  float d1 = 2.2, d2 = 6.5, d3 = 16.0;
  float eL = elevPx(mapPx - vec2(d1, 0.0));
  float eR = elevPx(mapPx + vec2(d1, 0.0));
  float eU = elevPx(mapPx - vec2(0.0, d1));
  float eD = elevPx(mapPx + vec2(0.0, d1));
  vec2 g1 = vec2(eR - eL, eD - eU) / (2.0 * d1);
  float mL = elevPx(mapPx - vec2(d2, 0.0));
  float mR = elevPx(mapPx + vec2(d2, 0.0));
  float mU = elevPx(mapPx - vec2(0.0, d2));
  float mD = elevPx(mapPx + vec2(0.0, d2));
  vec2 g2 = vec2(mR - mL, mD - mU) / (2.0 * d2);
  vec2 g3 = g2;
  float avgN = (mL + mR + mU + mD) * 0.25;
  if (uQuality >= 1.5) {
    float bL = elevPx(mapPx - vec2(d3, 0.0));
    float bR = elevPx(mapPx + vec2(d3, 0.0));
    float bU = elevPx(mapPx - vec2(0.0, d3));
    float bD = elevPx(mapPx + vec2(0.0, d3));
    g3 = vec2(bR - bL, bD - bU) / (2.0 * d3);
    avgN = (avgN + (bL + bR + bU + bD) * 0.25) * 0.5;
  }
  vec2 slope2 = g1 * 0.00110 * (0.30 + 0.70 * detailVis) + g2 * 0.00260 + g3 * 0.00185;
  float highMask = smoothstep(250.0, 1500.0, elev);
  slope2 += vec2(nC.b - 0.5, nC.a - 0.5) * (0.15 + 0.20 * highMask) * detailVis;
  vec3 normal = normalize(vec3(-slope2.x, -slope2.y, 1.0));
  float slopeLen = length(slope2);

  // Directional terrain shadow: march toward the sun with an exaggerated ray slope.
  float shadow = 1.0;
  if (uQuality >= 1.5) {
    vec2 sun2 = normalize(SUN.xy);
    float rise = 250.0;
    float steps[6];
    steps[0] = 2.0; steps[1] = 4.5; steps[2] = 8.0; steps[3] = 12.5; steps[4] = 18.5; steps[5] = 26.0;
    int nSteps = uQuality >= 2.5 ? 6 : 4;
    for (int i = 0; i < 6; i++) {
      if (i >= nSteps) break;
      float tt = steps[i];
      float hAt = elevPx(mapPx + sun2 * tt);
      float ray = elev + tt * rise;
      float occ = clamp((hAt - ray) / 480.0, 0.0, 1.0);
      shadow = min(shadow, 1.0 - occ);
    }
  } else if (uQuality >= 0.5) {
    vec2 sun2 = normalize(SUN.xy);
    float h1 = elevPx(mapPx + sun2 * 7.0);
    float h2 = elevPx(mapPx + sun2 * 16.0);
    shadow = min(1.0, 1.0 - clamp((h1 - (elev + 7.0 * 250.0)) / 600.0, 0.0, 0.7)
                          - clamp((h2 - (elev + 16.0 * 250.0)) / 800.0, 0.0, 0.5));
  }
  shadow = clamp(shadow, 0.0, 1.0);

  // Snow line follows latitude and elevation; noise breaks the contour.
  float lat = texture(uLat, vec2(0.5, clamp(uv.y, 0.0, 1.0))).r * 180.0 - 90.0;
  float latAbs = abs(lat);
  float snowJit = (nA.g - 0.5) * 420.0 + (nC.b - 0.5) * 220.0;
  float snowline = 4950.0 - 74.0 * latAbs + snowJit;
  float snow = smoothstep(snowline, snowline + 600.0, elev);
  snow *= mix(0.62, 1.0, smoothstep(0.28, 0.72, nB.a * 0.58 + nC.b * 0.42));
  float polar = smoothstep(63.0, 76.0, latAbs) * smoothstep(0.42, 0.72, bl);
  snow = clamp(max(snow, polar * 0.88), 0.0, 1.0);

  // Rock on steep high ground, sandy coast, cropland field pattern, dune ripples in arid land.
  float rockMask = smoothstep(0.24, 0.86, slopeLen) * smoothstep(220.0, 1700.0, elev) * (1.0 - snow * 0.72);
  base = mix(base, vec3(0.42, 0.40, 0.37) * (0.72 + 0.65 * bl), rockMask * 0.58);
  float beach = smoothstep(1.9, 0.15, coastSigned) * (1.0 - smoothstep(35.0, 150.0, elev));
  base = mix(base, vec3(0.72, 0.67, 0.53), beach * 0.48);
  float green = clamp((alb.g - alb.r) * 3.0 + 0.32, 0.0, 1.0);
  float cropland = green * (1.0 - smoothstep(350.0, 1100.0, elev)) * smoothstep(1.5, 5.0, uZoomRel);
  float field = texture(uNoise, mapPx * vec2(0.055, 0.145)).b * 0.6 + texture(uNoise, mapPx * vec2(0.021, 0.037)).g * 0.4;
  base *= 1.0 + (field - 0.5) * 0.16 * cropland;
  float arid = smoothstep(0.045, 0.20, alb.r - alb.b) * (1.0 - snow) * detailVis;
  base *= 1.0 + 0.035 * sin(mapPx.x * 0.62 + nB.g * 8.0) * arid;

  // Terrain material variation (macro + mid frequencies, no visible tiling).
  base *= 0.92 + 0.16 * nB.g;
  base += vec3(0.022, 0.018, 0.006) * (nA.r - 0.5);
  base *= 1.0 + (nC.b - 0.5) * 0.08 * detailVis;
  base = mix(base, vec3(0.92, 0.95, 0.97), snow * 0.86);

  // Political tint (LUT, smoothly crossfaded between modes) with terrain luminance preserved.
  float tintAmt = uTint * mix(1.0, 0.66, smoothstep(2.0, 8.5, uZoomRel));
  vec3 pc = politicalTint(id);
  vec3 terrainHue = clamp(base * (0.50 + 1.00 * pc) * 1.16, 0.0, 1.6);
  vec3 flatTint = pc * (0.36 + 0.92 * bl);
  vec3 tinted = mix(terrainHue, flatTint, 0.34);
  vec3 surface = mix(base, tinted, tintAmt * step(0.5, id));
  surface *= 1.0 + 0.05 * step(0.5, abs(id - uSelected)) * step(0.5, uSelected) + 0.028 * step(0.5, abs(id - uHover)) * step(0.5, uHover);

  // Lighting: warm key, cool ambient fill, ambient occlusion from local relief.
  float ndl = clamp(dot(normal, SUN), 0.0, 1.0);
  float diff = 0.34 + 0.86 * ndl;
  float ao = clamp(1.0 + (elev - avgN) * 0.00020, 0.70, 1.07);
  float lit = diff * mix(0.36, 1.0, shadow) * ao;
  vec3 lightCol = vec3(1.08, 1.02, 0.93);
  vec3 col = surface * lightCol * lit;
  float shadeAmt = clamp(1.0 - ndl * 1.35, 0.0, 1.0);
  col += surface * vec3(0.055, 0.085, 0.125) * shadeAmt * 0.6;
  col += vec3(0.10, 0.085, 0.060) * pow(ndl, 4.0) * smoothstep(700.0, 3200.0, elev) * (1.0 - snow * 0.45) * 0.45;
  col = mix(col, col * vec3(0.68, 0.78, 0.92), (1.0 - shadow) * 0.42);

  // Cloud shadows drifting slowly across the map.
  float cloudA = texture(uNoise, mapPx * (1.0 / 760.0) + vec2(t * 0.0016, t * 0.0006)).r;
  float cloudB = texture(uNoise, mapPx * (1.0 / 290.0) - vec2(t * 0.0022, 0.0)).g;
  float cloud = smoothstep(0.50, 0.76, cloudA * 0.62 + cloudB * 0.38) * uClouds;
  col *= 1.0 - 0.20 * cloud;
  ocean *= 1.0 - 0.09 * cloud;

  // Atmospheric haze toward the horizon at strategic zoom.
  col = mix(col, vec3(0.105, 0.145, 0.170), uHaze);
  ocean = mix(ocean, vec3(0.070, 0.110, 0.135), uHaze * 0.7);

  // Dusk warm grade and night transform with city lights.
  vec3 duskCol = col * vec3(1.03, 0.86, 0.72) + vec3(0.028, 0.011, 0.016);
  col = mix(col, duskCol, uDusk * 0.62);
  ocean = mix(ocean, ocean * vec3(1.0, 0.84, 0.76) + vec3(0.025, 0.012, 0.020), uDusk * 0.55);

  if (uNight > 0.001) {
    vec3 nightLand = col * vec3(0.14, 0.22, 0.37) + vec3(0.003, 0.006, 0.014);
    float lights = texture(uLights, uv).r;
    float lightsSoft = texture(uLights, uv + vec2(0.002, 0.002)).r * 0.5;
    nightLand += vec3(1.0, 0.62, 0.30) * (lights + lightsSoft * 0.35) * 1.25;
    nightLand += surface * vec3(0.045, 0.075, 0.125) * ndl * 0.55;
    col = mix(col, nightLand, uNight);
    vec3 nightOcean = ocean * vec3(0.16, 0.22, 0.35) + vec3(0.002, 0.005, 0.012);
    nightOcean += vec3(0.26, 0.36, 0.48) * glint * 0.7;
    ocean = mix(ocean, nightOcean, uNight);
  }

  // Assemble land + ocean with anti-aliased coastline blend.
  vec3 color = mix(ocean, col, landFrac);

  finalColor = vec4(clamp(color, 0.0, 1.0), 1.0);
}
`;

export interface TerrainUniforms {
  uViewport: Float32Array;
  uCam: Float32Array;
  uScale: number;
  uZoomRel: number;
  uTime: number;
  uQuality: number;
  uTint: number;
  uLutMix: number;
  uNight: number;
  uDusk: number;
  uClouds: number;
  uSelected: number;
  uHover: number;
  uHaze: number;
}

export interface TerrainTextures {
  height: Texture;
  albedo: Texture;
  polity: Texture;
  coast: Texture;
  lights: Texture;
  noise: Texture;
  lat: Texture;
  lutA: Texture;
  lutB: Texture;
}

export interface TerrainLayer {
  mesh: Mesh<MeshGeometry, Shader>;
  shader: Shader;
  uniforms: TerrainUniforms;
  setLut(which: 'A' | 'B', texture: Texture): void;
  destroy(): void;
}

export function createTerrainLayer(textures: TerrainTextures): TerrainLayer {
  const uniforms: TerrainUniforms = {
    uViewport: new Float32Array([1, 1]),
    uCam: new Float32Array([1024, 512]),
    uScale: 0.5,
    uZoomRel: 1,
    uTime: 0,
    uQuality: 2,
    uTint: 0.55,
    uLutMix: 0,
    uNight: 0,
    uDusk: 0,
    uClouds: 0.6,
    uSelected: 0,
    uHover: 0,
    uHaze: 0.05,
  };
  // The resource keys are sampler uniform names; Pixi binds each alongside the uniform group.
  const resources: Record<string, unknown> = {
    uHeight: textures.height.source,
    uAlbedo: textures.albedo.source,
    uPolity: textures.polity.source,
    uCoast: textures.coast.source,
    uLights: textures.lights.source,
    uNoise: textures.noise.source,
    uLat: textures.lat.source,
    uLutA: textures.lutA.source,
    uLutB: textures.lutB.source,
  };
  const group = new UniformGroup({
    uViewport: { value: uniforms.uViewport, type: 'vec2<f32>' },
    uCam: { value: uniforms.uCam, type: 'vec2<f32>' },
    uScale: { value: uniforms.uScale, type: 'f32' },
    uZoomRel: { value: uniforms.uZoomRel, type: 'f32' },
    uTime: { value: uniforms.uTime, type: 'f32' },
    uQuality: { value: uniforms.uQuality, type: 'f32' },
    uTint: { value: uniforms.uTint, type: 'f32' },
    uLutMix: { value: uniforms.uLutMix, type: 'f32' },
    uNight: { value: uniforms.uNight, type: 'f32' },
    uDusk: { value: uniforms.uDusk, type: 'f32' },
    uClouds: { value: uniforms.uClouds, type: 'f32' },
    uSelected: { value: uniforms.uSelected, type: 'f32' },
    uHover: { value: uniforms.uHover, type: 'f32' },
    uHaze: { value: uniforms.uHaze, type: 'f32' },
  });
  const shader = new Shader({
    glProgram: GlProgram.from({ vertex: VERTEX, fragment: FRAGMENT, name: 'redline-terrain' }),
    resources: { ...resources, uUniforms: group } as never,
  });
  const geometry = new MeshGeometry({
    positions: new Float32Array([0, 0, 1, 0, 1, 1, 0, 1]),
    uvs: new Float32Array([0, 0, 1, 0, 1, 1, 0, 1]),
    indices: new Uint32Array([0, 1, 2, 0, 2, 3]),
  });
  const mesh = new Mesh<MeshGeometry, Shader>({ geometry, shader });
  mesh.eventMode = 'none';
  mesh.cullable = false;

  // Keep the exported mutable struct and the GPU uniform group in sync.
  const sync = () => {
    const u = group.uniforms;
    u.uScale = uniforms.uScale;
    u.uZoomRel = uniforms.uZoomRel;
    u.uTime = uniforms.uTime;
    u.uQuality = uniforms.uQuality;
    u.uTint = uniforms.uTint;
    u.uLutMix = uniforms.uLutMix;
    u.uNight = uniforms.uNight;
    u.uDusk = uniforms.uDusk;
    u.uClouds = uniforms.uClouds;
    u.uSelected = uniforms.uSelected;
    u.uHover = uniforms.uHover;
    u.uHaze = uniforms.uHaze;
  };
  // Patch group to sync scalar uniforms whenever they are read by the renderer: simplest is to
  // expose a proxy object whose properties write both. We instead make `uniforms` the live
  // group objects where possible and sync via a small accessor wrapper in the controller.
  const layer: TerrainLayer = {
    mesh,
    shader,
    uniforms,
    setLut(which, texture) {
      if (which === 'A') shader.resources.uLutA = texture.source;
      else shader.resources.uLutB = texture.source;
    },
    destroy() {
      mesh.destroy({ children: true, texture: false, textureSource: false });
      geometry.destroy();
      shader.destroy(true);
    },
  };
  // Store the sync hook on the object (used by the controller after mutating scalar uniforms).
  (layer as TerrainLayer & { sync: () => void }).sync = sync;
  return layer;
}

export function syncTerrain(layer: TerrainLayer): void {
  (layer as TerrainLayer & { sync: () => void }).sync?.();
}
