/** Artwork-driven shell and renderer colours. All returned strings are opaque
 * sRGB hex colours, so text contrast is measurable and CSS needs no parser.
 * Sampling happens only when the embedded artwork changes, never in a frame. */
export interface ArtworkPalette {
  dominant: string;
  canvas: string;
  ambient: string;
  surface: string;
  border: string;
  ink: string;
  muted: string;
  accent: string;
  secondary: string;
  buttonInk: string;
  stageText: string;
  stageAccent: string;
  stageSecondary: string;
}

type RGB = readonly [number, number, number];
type Lab = readonly [number, number, number];
interface Swatch { lightness: number; chroma: number; hue: number; dominant: string }
const TWO_PI = 2 * Math.PI;
const BIN_COUNT = 24;
const MAX_SAMPLES = 4096;
const clamp = (x: number, min = 0, max = 1): number => Math.max(min, Math.min(max, x));

function linear(c: number): number {
  const x = c / 255;
  return x <= .04045 ? x / 12.92 : Math.pow((x + .055) / 1.055, 2.4);
}
function gamma(x: number): number {
  return 255 * (x <= .0031308 ? 12.92 * x : 1.055 * Math.pow(x, 1 / 2.4) - .055);
}
function rgbToLab(rgb: RGB): Lab {
  const [r, g, b] = rgb.map(linear);
  const l = Math.cbrt(.4122214708 * r + .5363325363 * g + .0514459929 * b);
  const m = Math.cbrt(.2119034982 * r + .6806995451 * g + .1073969566 * b);
  const s = Math.cbrt(.0883024619 * r + .2817188376 * g + .6299787005 * b);
  return [
    .2104542553 * l + .7936177850 * m - .0040720468 * s,
    1.9779984951 * l - 2.4285922050 * m + .4505937099 * s,
    .0259040371 * l + .7827717662 * m - .8086757660 * s,
  ];
}
function labToLinear(lightness: number, a: number, b: number): RGB {
  const l = Math.pow(lightness + .3963377774 * a + .2158037573 * b, 3);
  const m = Math.pow(lightness - .1055613458 * a - .0638541728 * b, 3);
  const s = Math.pow(lightness - .0894841775 * a - 1.2914855480 * b, 3);
  return [
    4.0767416621 * l - 3.3077115913 * m + .2309699292 * s,
    -1.2684380046 * l + 2.6097574011 * m - .3413193965 * s,
    -.0041960863 * l - .7034186147 * m + 1.7076147010 * s,
  ];
}
function rgbHex(rgb: RGB): string {
  return "#" + rgb.map(x => Math.round(clamp(x, 0, 255)).toString(16).padStart(2, "0")).join("");
}
function hexRgb(value: string): RGB {
  return [parseInt(value.slice(1, 3), 16), parseInt(value.slice(3, 5), 16), parseInt(value.slice(5, 7), 16)];
}

/** Keep the chosen hue and perceived lightness, reducing chroma rather than
 * clipping saturated RGB channels (which can shift hue and contrast). */
function oklchHex(lightness: number, chroma: number, hue: number): string {
  const L = clamp(lightness);
  const channels = (c: number) => labToLinear(L, c * Math.cos(hue), c * Math.sin(hue));
  const inGamut = (rgb: RGB) => rgb.every(v => v >= -1e-6 && v <= 1 + 1e-6);
  let out = channels(chroma);
  if (!inGamut(out)) {
    let low = 0, high = chroma;
    for (let i = 0; i < 12; i++) {
      const mid = (low + high) / 2;
      if (inGamut(channels(mid))) low = mid;
      else high = mid;
    }
    out = channels(low);
  }
  return rgbHex(out.map(x => gamma(clamp(x))) as unknown as RGB);
}
export function paletteContrast(a: string, b: string): number {
  const luminance = (value: string) => {
    const [r, g, bl] = hexRgb(value).map(linear);
    return .2126 * r + .7152 * g + .0722 * bl;
  };
  const l1 = luminance(a), l2 = luminance(b);
  return (Math.max(l1, l2) + .05) / (Math.min(l1, l2) + .05);
}
function readable(lightness: number, chroma: number, hue: number,
  backgrounds: readonly string[], darkBackground: boolean, minimum = 4.6): string {
  // Pick a deterministic accessible tone in perceptual lightness order.
  // A small headroom avoids 8-bit rounding narrowly missing 4.5:1.
  for (let n = 0; n < 80; n++) {
    const L = clamp(lightness + n * .0125 * (darkBackground ? 1 : -1));
    const hex = oklchHex(L, chroma, hue);
    if (backgrounds.every(bg => paletteContrast(hex, bg) >= minimum)) return hex;
  }
  return darkBackground ? "#ffffff" : "#09090b";
}

/** Population-weighted hue clustering in OKLab. Neutral and transparent cover
 * areas do not overwhelm a meaningful chromatic region, but tiny isolated
 * saturated pixels never dictate the whole room. Hue-neighbour smoothing
 * makes a red/orange boundary deterministic and avoids a brittle bin split. */
function sampleSwatch(rgba: ArrayLike<number>): Swatch | null {
  const count = Math.floor(rgba.length / 4);
  if (!count) return null;
  const stride = Math.max(1, Math.ceil(count / MAX_SAMPLES));
  const bins = Array.from({ length: BIN_COUNT }, () => ({ mass: 0, score: 0, X: 0, Y: 0, L: 0, C: 0, r: 0, g: 0, b: 0 }));
  let total = 0, meanL = 0;
  for (let p = 0; p < count; p += stride) {
    const i = p * 4;
    const alpha = clamp(Number(rgba[i + 3]) / 255);
    const rgb: RGB = [Number(rgba[i]), Number(rgba[i + 1]), Number(rgba[i + 2])];
    if (alpha < .35 || !Number.isFinite(alpha) || !rgb.every(Number.isFinite)) continue;
    const [L, a, b] = rgbToLab(rgb);
    if (!Number.isFinite(L)) continue;
    total += alpha; meanL += L * alpha;
    const C = Math.hypot(a, b);
    // Exclude nearly achromatic pixels and unreliable black/white fringes.
    if (L < .13 || L > .95 || C < .025) continue;
    const hue = (Math.atan2(b, a) + TWO_PI) % TWO_PI;
    const bin = bins[Math.floor(hue / TWO_PI * BIN_COUNT) % BIN_COUNT];
    const exposure = clamp(1 - Math.abs(L - .60) * 1.25, .38, 1);
    // Chroma improves a swatch's relevance without allowing a few neon
    // pixels to overpower a broad pastel field.
    const weight = alpha * exposure * (.45 + Math.min(1.55, C / .10));
    bin.mass += alpha;
    bin.score += weight;
    bin.X += Math.cos(hue) * weight;
    bin.Y += Math.sin(hue) * weight;
    bin.L += L * weight;
    bin.C += C * weight;
    bin.r += rgb[0] * weight;
    bin.g += rgb[1] * weight;
    bin.b += rgb[2] * weight;
  }
  if (total <= 0) return null;
  let best = -1, bestScore = 0;
  for (let i = 0; i < BIN_COUNT; i++) {
    const prev = bins[(i - 1 + BIN_COUNT) % BIN_COUNT], cur = bins[i], next = bins[(i + 1) % BIN_COUNT];
    const mass = prev.mass + cur.mass + next.mass;
    const score = cur.score + (prev.score + next.score) * .65;
    // At least 3.5% of an opaque sample must share a hue neighbourhood;
    // tiny rainbow specks on greyscale album art should stay greyscale.
    if (mass >= Math.max(Math.min(2, total * .25), total * .035) && score > bestScore) { best = i; bestScore = score; }
  }
  if (best < 0) {
    const L = meanL / total;
    return { lightness: L, chroma: 0, hue: 0, dominant: oklchHex(L, 0, 0) };
  }
  const selected = [bins[(best - 1 + BIN_COUNT) % BIN_COUNT], bins[best], bins[(best + 1) % BIN_COUNT]];
  const score = selected.reduce((sum, v) => sum + v.score, 0);
  const hue = (Math.atan2(selected.reduce((sum, v) => sum + v.Y, 0), selected.reduce((sum, v) => sum + v.X, 0)) + TWO_PI) % TWO_PI;
  const L = selected.reduce((sum, v) => sum + v.L, 0) / score;
  const C = selected.reduce((sum, v) => sum + v.C, 0) / score;
  const dominant = rgbHex([
    selected.reduce((sum, v) => sum + v.r, 0) / score,
    selected.reduce((sum, v) => sum + v.g, 0) / score,
    selected.reduce((sum, v) => sum + v.b, 0) / score,
  ]);
  return { lightness: L, chroma: C, hue, dominant };
}

function paletteFromSwatch(swatch: Swatch, dark: boolean): ArtworkPalette {
  const H = swatch.hue, C = swatch.chroma;
  // Shell remains a designed neutral-tinted surface, not raw dominant
  // pixels painted behind text. A modest ambient gradient carries the art.
  const tint = Math.min(.045, C * .28);
  const glow = Math.min(.105, C * .60);
  const canvas = oklchHex(dark ? .19 : .945, tint * (dark ? 1 : .65), H);
  const ambient = oklchHex(dark ? .29 : .865, glow * (dark ? 1 : .55), H);
  const surface = oklchHex(dark ? .235 : .975, tint * .65, H);
  const backgrounds = [canvas, ambient, surface];
  const border = readable(dark ? .49 : .64, tint, H, backgrounds, dark, 3);
  const ink = readable(dark ? .97 : .22, tint * .4, H, backgrounds, dark);
  const muted = readable(dark ? .73 : .47, tint * .8, H, backgrounds, dark);
  const accent = readable(dark ? .80 : .48, Math.min(.155, C * 1.10), H, backgrounds, dark);
  const secondary = readable(dark ? .72 : .46, Math.min(.085, C * .50), H, backgrounds, dark);
  let buttonInk = paletteContrast(accent, "#111318") >= paletteContrast(accent, "#ffffff") ? "#111318" : "#ffffff";
  if (paletteContrast(accent, buttonInk) < 4.5) buttonInk = paletteContrast(accent, "#000000") >= paletteContrast(accent, "#ffffff") ? "#000000" : "#ffffff";
  // Renderers draw over a deliberately dark stage in either app theme. Keep
  // the stage palette bright even if the chrome uses an accessible dark accent.
  const stageBackgrounds = ["#0b0d10", "#303036"];
  const stageText = readable(.98, tint * .2, H, stageBackgrounds, true);
  const stageAccent = readable(.84, Math.min(.155, C * 1.12), H, stageBackgrounds, true);
  const stageSecondary = readable(.76, Math.min(.085, C * .55), H, stageBackgrounds, true);
  return { dominant: swatch.dominant, canvas, ambient, surface, border, ink, muted, accent, secondary,
    buttonInk, stageText, stageAccent, stageSecondary };
}

/** Pure, deterministic palette derivation from RGBA pixels (max 4096 sampled). */
export function deriveArtworkPalette(rgba: ArrayLike<number>, dark = true): ArtworkPalette | null {
  const swatch = sampleSwatch(rgba);
  return swatch ? paletteFromSwatch(swatch, dark) : null;
}

export function validEmbeddedArtwork(source: string | null | undefined): source is string {
  // No file/HTTP URL, SVG or remote request. Native supplies embedded raster
  // artwork. Limit decoding of unexpectedly huge payloads.
  return typeof source === "string" && source.length <= 24 * 1024 * 1024 &&
    /^data:image\/(?:png|jpe?g|webp|gif|bmp|avif|x-icon|vnd\.microsoft\.icon);base64,/i.test(source);
}

/** Decode only the artwork the native session already supplied. Draw once
 * into a tiny canvas, rather than analyzing artwork in the render loop. */
export function sampleArtworkPixels(source: string): Promise<Uint8ClampedArray | null> {
  if (!validEmbeddedArtwork(source)) return Promise.resolve(null);
  return new Promise(resolve => {
    try {
      const image = new Image();
      image.decoding = "async";
      image.onload = () => {
        try {
          if (!image.naturalWidth || !image.naturalHeight) { resolve(null); return; }
          const canvas = document.createElement("canvas");
          canvas.width = 32; canvas.height = 32;
          const ctx = canvas.getContext("2d", { willReadFrequently: true });
          if (!ctx) { resolve(null); return; }
          ctx.drawImage(image, 0, 0, 32, 32);
          resolve(ctx.getImageData(0, 0, 32, 32).data);
        } catch { resolve(null); }
      };
      image.onerror = () => resolve(null);
      image.src = source;
    } catch { resolve(null); }
  });
}

type PixelLoader = (source: string) => Promise<ArrayLike<number> | null>;

/** Per-view loader. A generation token rejects late image decodes after track
 * changes; theme flips reuse the last analysed swatch rather than decoding it.
 * Ordinary repeated metadata/ticks do not trigger callbacks or canvas work. */
export class ArtworkPaletteController {
  private source: string | null | undefined = undefined;
  private dark = true;
  private swatch: Swatch | null = null;
  private resolved = false;
  private generation = 0;
  private callback: ((palette: ArtworkPalette | null) => void) | null = null;

  constructor(private readonly load: PixelLoader = sampleArtworkPixels) {}

  update(source: string | null, dark: boolean, callback: (palette: ArtworkPalette | null) => void): void {
    this.callback = callback;
    const next = validEmbeddedArtwork(source) ? source : null;
    if (next === this.source) {
      if (dark !== this.dark) {
        this.dark = dark;
        if (this.resolved) callback(this.swatch ? paletteFromSwatch(this.swatch, dark) : null);
      }
      return;
    }
    const generation = ++this.generation;
    this.source = next;
    this.dark = dark;
    this.swatch = null;
    this.resolved = next === null;
    callback(null); // Never leave the preceding track's colours on new art.
    if (!next) return;
    // The injected loader can reject (or throw); always return to base theme
    // on failure rather than leaving a stale or half-initialized palette.
    Promise.resolve().then(() => this.load(next)).then(pixels => {
      if (generation !== this.generation) return;
      this.swatch = pixels ? sampleSwatch(pixels) : null;
      this.resolved = true;
      this.callback?.(this.swatch ? paletteFromSwatch(this.swatch, this.dark) : null);
    }).catch(() => {
      if (generation !== this.generation) return;
      this.swatch = null; this.resolved = true;
      this.callback?.(null);
    });
  }

  dispose(): void {
    ++this.generation;
    this.source = undefined;
    this.swatch = null;
    this.resolved = false;
    this.callback = null;
  }
}
