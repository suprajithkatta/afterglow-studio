// Faithful modular WebGL2 GLSL ES 3.00 port of all 10 MetalShaderMode cases
// from Sources/Afterglow/MetalShaderStage.swift.

export interface ShaderModeDescriptor {
  id: number;
  key: string;
  name: string;
  motionSystemId: string;
  fragmentBody: string;
}

export const FULLSCREEN_VERT_SRC = `#version 300 es
precision highp float;
out vec2 vUv;
void main() {
  vec2 positions[3] = vec2[3](
    vec2(-1.0, -1.0),
    vec2(3.0, -1.0),
    vec2(-1.0, 3.0)
  );
  gl_Position = vec4(positions[gl_VertexID], 0.0, 1.0);
  vUv = positions[gl_VertexID] * 0.5 + 0.5;
}
`;

// Shared MSL -> GLSL ES 3.00 helper math matching MetalShaderStage.swift line-for-line.
const SHARED_GLSL_HEADER = `#version 300 es
precision highp float;
in vec2 vUv;
out vec4 fragColor;

uniform float uTime;
uniform vec2 uRes;
uniform float uRms;
uniform float uBass;
uniform float uMid;
uniform float uHigh;
uniform float uBeat;
uniform float uTransient;
uniform float uSpectrum[16];
uniform float uIntensity;
uniform float uComplexity;
uniform float uLineProgress;
uniform vec3 uAccent;
uniform vec3 uSecondary;
uniform vec3 uBg;

// Exact C/Metal fmod semantics (preserves sign for negative dividends).
float msFmod(float x, float y) {
  return x - y * trunc(x / y);
}

float hash21(vec2 p) {
  p = fract(p * vec2(123.34, 456.21));
  p += dot(p, p + 45.32);
  return fract(p.x * p.y);
}

vec2 hash22(vec2 p) {
  vec3 p3 = fract(vec3(p.xyx) * vec3(0.1031, 0.1030, 0.0973));
  p3 += dot(p3, p3.yzx + 33.33);
  return fract((p3.xx + p3.yz) * p3.zy);
}

float vnoise(vec2 p) {
  vec2 i = floor(p);
  vec2 f = fract(p);
  vec2 u = f * f * (3.0 - 2.0 * f);
  float a = hash21(i);
  float b = hash21(i + vec2(1.0, 0.0));
  float c = hash21(i + vec2(0.0, 1.0));
  float d = hash21(i + vec2(1.0, 1.0));
  return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

float fbm(vec2 p, int octaves) {
  float sum = 0.0;
  float amp = 0.5;
  mat2 rot = mat2(0.80, -0.60, 0.60, 0.80);
  for (int i = 0; i < 6; i++) {
    if (i >= octaves) break;
    sum += amp * vnoise(p);
    p = rot * p * 2.03 + vec2(1.7, 9.2);
    amp *= 0.5;
  }
  return sum;
}

float voronoiEdge(vec2 x, float t) {
  vec2 n = floor(x);
  vec2 f = fract(x);
  float md = 8.0;
  vec2 mr = vec2(0.0);
  vec2 mg = vec2(0.0);
  for (int j = -1; j <= 1; j++) {
    for (int i = -1; i <= 1; i++) {
      vec2 g = vec2(float(i), float(j));
      vec2 o = hash22(n + g);
      o = 0.5 + 0.42 * sin(t * 0.45 + 6.2831 * o);
      vec2 r = g + o - f;
      float d = dot(r, r);
      if (d < md) {
        md = d;
        mr = r;
        mg = g;
      }
    }
  }
  float edge = 8.0;
  for (int j = -1; j <= 1; j++) {
    for (int i = -1; i <= 1; i++) {
      vec2 g = mg + vec2(float(i), float(j));
      vec2 o = hash22(n + g);
      o = 0.5 + 0.42 * sin(t * 0.45 + 6.2831 * o);
      vec2 r = g + o - f;
      if (dot(mr - r, mr - r) > 0.0001) {
        edge = min(edge, dot(0.5 * (mr + r), normalize(r - mr)));
      }
    }
  }
  return edge;
}

vec3 chromeEnv(vec3 n, vec3 accent, vec3 secondary, float t) {
  vec3 refl = reflect(vec3(0.0, 0.0, -1.0), n);
  float horizon = smoothstep(-0.25, 0.25, refl.y);
  float band = pow(max(0.0, 1.0 - abs(refl.y - 0.18 * sin(t * 0.35 + refl.x * 2.5))), 6.0);
  vec3 sky = mix(vec3(0.05, 0.055, 0.068), vec3(0.84, 0.87, 0.92), horizon);
  sky += accent * band * 0.72;
  sky += secondary * pow(max(0.0, refl.x * 0.5 + 0.5), 3.0) * 0.28;
  vec3 ldir = normalize(vec3(0.55, 0.75, 0.45));
  float spec = pow(max(dot(refl, ldir), 0.0), 28.0);
  sky += vec3(1.0) * spec * 1.1;
  return sky;
}
`;

export function buildFragmentSource(body: string): string {
  return `${SHARED_GLSL_HEADER}
void main() {
  vec2 res = max(uRes, vec2(1.0));
  vec2 uv = vUv;
  float aspect = res.x / res.y;
  vec2 p = (uv - 0.5) * vec2(aspect, 1.0);
  float t = uTime;
  vec3 accent = uAccent;
  vec3 secondary = uSecondary;
  vec3 bg = uBg;
  int oct = clamp(int(round(3.0 + uComplexity * 1.8)), 3, 5);
  float energy = (0.45 + uBass * 0.85 + uBeat * 0.55) * uIntensity;
  vec3 col = bg;
  ${body}
  float vig = 1.0 - smoothstep(0.46, 1.32, length(p));
  col *= (0.72 + 0.28 * vig);
  fragColor = vec4(clamp(col, 0.0, 1.0), 1.0);
}
`;
}

export const METAL_SHADER_MODES: ShaderModeDescriptor[] = [
  {
    id: 0,
    key: "fluidSimulation",
    name: "Fluid Simulation",
    motionSystemId: "Fluid Simulation",
    fragmentBody: `
      vec2 q = vec2(
        fbm(p * 1.65 + vec2(t * 0.13, -t * 0.07), oct),
        fbm(p * 1.65 + vec2(5.2, 1.3 + t * 0.09), oct)
      );
      vec2 r = vec2(
        fbm(p * 2.1 + (2.0 + uMid * 0.8) * q + vec2(1.7, 9.2 + t * 0.08), oct),
        fbm(p * 2.1 + (2.0 + uMid * 0.8) * q + vec2(8.3, 2.8 - t * 0.06), oct)
      );
      float f = fbm(p * 1.5 + r * (1.25 + uBass * 0.45), oct);
      float e = 0.015;
      float fx = fbm((p + vec2(e, 0.0)) * 1.5 + r * 1.25, 3);
      float fy = fbm((p + vec2(0.0, e)) * 1.5 + r * 1.25, 3);
      vec3 n = normalize(vec3((f - fx) * 14.0, (f - fy) * 14.0, 1.0));
      float spec = pow(max(dot(n, normalize(vec3(0.4, 0.65, 0.65))), 0.0), 18.0);
      col = mix(bg, secondary * 0.42, smoothstep(0.22, 0.68, f));
      col = mix(col, accent * 0.55, smoothstep(0.52, 0.88, f) * (0.65 + uBass * 0.35));
      col += vec3(0.96, 0.94, 0.90) * spec * (0.28 + uHigh * 0.25) * uIntensity;
    `,
  },
  {
    id: 1,
    key: "liquidChrome",
    name: "Liquid Chrome",
    motionSystemId: "Liquid Chrome",
    fragmentBody: `
      float eps = 0.012;
      float h0 = fbm(p * 2.1 + vec2(t * 0.14, -t * 0.11), oct);
      h0 = sin(h0 * 9.0 + length(p) * 3.8 - t * 0.95) * 0.5 + 0.5;
      float hx = sin(fbm((p + vec2(eps, 0.0)) * 2.1 + vec2(t * 0.14, -t * 0.11), oct) * 9.0 + length(p + vec2(eps, 0.0)) * 3.8 - t * 0.95) * 0.5 + 0.5;
      float hy = sin(fbm((p + vec2(0.0, eps)) * 2.1 + vec2(t * 0.14, -t * 0.11), oct) * 9.0 + length(p + vec2(0.0, eps)) * 3.8 - t * 0.95) * 0.5 + 0.5;
      vec3 n = normalize(vec3((h0 - hx) * (16.0 + uBass * 8.0), (h0 - hy) * (16.0 + uBass * 8.0), 1.0));
      vec3 env = chromeEnv(n, accent, secondary, t);
      float fresnel = pow(1.0 - max(n.z, 0.0), 3.0);
      col = mix(bg, env * 0.72, 0.48 + 0.32 * fresnel);
      col += vec3(0.98) * pow(max(0.0, h0), 8.0) * (0.16 + uHigh * 0.20);
    `,
  },
  {
    id: 2,
    key: "volumetricLightSweep",
    name: "Volumetric Light Sweep",
    motionSystemId: "Volumetric Light Sweep",
    fragmentBody: `
      float sweep = -0.85 + msFmod(t * 0.22, 1.7);
      vec2 src = vec2(sweep, 0.72);
      vec2 d = p - src;
      float ang = atan(d.y, d.x);
      float cone = exp(-pow((p.x + (p.y - 0.5) * 0.58 - sweep * 0.85) * 3.6, 2.0));
      float rays = pow(max(0.0, sin(ang * 14.0 + fbm(p * 3.2 + vec2(t * 0.1, 0.0), 3) * 3.0)), 4.0);
      float dust = fbm(p * 8.5 + vec2(t * 0.06, -t * 0.12), 4);
      float core = exp(-pow((p.x + (p.y - 0.5) * 0.58 - sweep * 0.85) * 16.0, 2.0));
      col = bg;
      col += accent * cone * (0.28 + 0.22 * rays) * (0.55 + 0.65 * dust) * energy;
      col += vec3(0.98, 0.95, 0.88) * core * (0.20 + uBeat * 0.22);
      col += secondary * smoothstep(0.62, 0.92, dust) * cone * 0.25;
    `,
  },
  {
    id: 3,
    key: "proceduralGeometryTunnel",
    name: "Geometry Tunnel",
    motionSystemId: "Procedural Geometry Tunnel",
    fragmentBody: `
      float ang = atan(p.y, p.x);
      float rad = max(0.04, length(p));
      float speed = t * (0.55 + uBass * 0.75);
      float sides = 6.0;
      float sector = msFmod(ang + 3.14159, 6.28318 / sides) - 3.14159 / sides;
      float polyR = rad / max(0.35, cos(sector));
      float pz = 0.72 / max(0.04, polyR) + speed;
      float rings = smoothstep(0.90, 0.985, abs(sin(pz * 3.14159)));
      float ribs = smoothstep(0.95, 0.996, abs(sin(ang * sides + t * 0.12)));
      float depthFade = smoothstep(0.05, 0.85, rad) * (1.0 - smoothstep(0.85, 1.45, rad) * 0.35);
      float glowCore = exp(-rad * 5.2) * (0.45 + uBeat * 0.45);
      col = bg + accent * (rings * 0.42 + ribs * 0.24) * depthFade * energy;
      col += secondary * glowCore * 0.65;
      col += vec3(0.96, 0.94, 0.90) * rings * depthFade * (0.12 + uHigh * 0.12);
    `,
  },
  {
    id: 4,
    key: "holographic",
    name: "Holographic",
    motionSystemId: "Holographic Typography",
    fragmentBody: `
      float n = fbm(p * 2.4 + vec2(t * 0.08, -t * 0.06), oct);
      float grate = sin((p.x * 9.0 + p.y * 5.5) + n * 5.2 - t * 0.65);
      float fine = sin((p.x * 46.0 - p.y * 28.0) + t * 0.4) * 0.5 + 0.5;
      vec3 irid = 0.52 + 0.48 * cos(grate * 2.4 + vec3(0.0, 2.094, 4.188) + t * 0.22);
      float mask = smoothstep(-0.35, 0.85, sin(p.y * 2.2 + p.x * 1.1 + t * 0.32));
      col = bg + irid * (0.16 + uMid * 0.14) * mask * (0.8 + 0.2 * fine) * uIntensity;
      col += accent * 0.06 * mask;
    `,
  },
  {
    id: 5,
    key: "slitScan",
    name: "Slit-Scan",
    motionSystemId: "Slit-Scan Typography",
    fragmentBody: `
      float sliceCount = 28.0 + uHigh * 22.0;
      float slice = floor(uv.y * sliceCount);
      float phase = slice * 0.31 + t * 1.8;
      float shift = sin(phase) * (0.04 + uMid * 0.09) * uIntensity;
      float wave = sin((uv.x + shift) * 14.0 + slice * 0.18 + t * 0.8);
      float band = smoothstep(0.55, 0.98, wave);
      float edgeR = smoothstep(0.55, 0.98, sin((uv.x + shift + 0.012) * 14.0 + slice * 0.18 + t * 0.8));
      float edgeB = smoothstep(0.55, 0.98, sin((uv.x + shift - 0.012) * 14.0 + slice * 0.18 + t * 0.8));
      col = bg + vec3(edgeR, band, edgeB) * accent * (0.20 + uBeat * 0.18);
      col += secondary * band * 0.08;
    `,
  },
  {
    id: 6,
    key: "pixelSorting",
    name: "Pixel Sorting",
    motionSystemId: "Pixel Sorting",
    fragmentBody: `
      float cols = 84.0 + uComplexity * 24.0;
      float ci = floor(uv.x * cols);
      float seed = hash21(vec2(ci, floor(t * 1.5)));
      float threshold = 0.18 + 0.64 * seed;
      float stretch = smoothstep(threshold - 0.18, threshold + 0.32, 1.0 - uv.y + sin(t * 0.9 + ci * 0.13) * 0.18);
      float cap = exp(-pow((1.0 - uv.y - threshold) * 28.0, 2.0));
      col = bg + mix(secondary * 0.34, accent * 0.56, seed) * stretch * (0.32 + uHigh * 0.25) * uIntensity;
      col += vec3(0.95) * cap * seed * 0.22;
    `,
  },
  {
    id: 7,
    key: "digitalGlitch",
    name: "Digital Glitch",
    motionSystemId: "Digital Glitch",
    fragmentBody: `
      float bandIdx = floor(uv.y * 34.0);
      float burst = step(0.84, hash21(vec2(bandIdx, floor(t * 11.0))));
      float shift = (hash21(vec2(bandIdx, floor(t * 7.0))) - 0.5) * 0.18 * burst;
      float tear = step(0.93, hash21(vec2(floor(uv.y * 120.0), floor(t * 18.0))));
      float scan = 0.5 + 0.5 * sin(uv.y * res.y * 1.35);
      col = bg;
      col += vec3(0.95, 0.22, 0.26) * burst * smoothstep(0.3, 0.8, uv.x + shift) * 0.22;
      col += vec3(0.16, 0.82, 0.94) * burst * smoothstep(0.3, 0.8, 1.0 - uv.x - shift) * 0.22;
      col += vec3(0.95) * tear * 0.24 * (0.6 + uBeat);
      col += accent * scan * 0.045;
    `,
  },
  {
    id: 8,
    key: "shatterCaustics",
    name: "Shatter Caustics",
    motionSystemId: "Shatter Typography",
    fragmentBody: `
      float e = voronoiEdge(p * (3.2 + uComplexity * 1.1), t);
      float crack = exp(-e * 24.0);
      float facet = smoothstep(0.0, 0.25, e);
      col = bg + secondary * (0.12 * facet) + accent * crack * (0.48 + uBeat * 0.35) * uIntensity;
      col += vec3(0.96) * pow(max(0.0, crack), 3.0) * 0.24;
    `,
  },
  {
    id: 9,
    key: "frostedIridescent",
    name: "Frosted Iridescent",
    motionSystemId: "Liquid Typography",
    fragmentBody: `
      float n1 = fbm(p * 1.8 + vec2(t * 0.07, -t * 0.05), oct);
      float n2 = fbm(p * 2.6 - vec2(t * 0.05, t * 0.08), oct);
      float caustic = pow(max(0.0, sin((n1 + n2) * 8.0 - t * 0.45) * 0.5 + 0.5), 3.0);
      col = bg + mix(secondary * 0.22, accent * 0.30, n1) + vec3(0.95, 0.94, 0.92) * caustic * 0.14;
    `,
  },
];

export function shaderModeForMotionSystem(motionSystemId: string): number | null {
  const hit = METAL_SHADER_MODES.find((m) => m.motionSystemId === motionSystemId);
  return hit ? hit.id : null;
}
