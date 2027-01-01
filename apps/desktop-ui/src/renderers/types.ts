import type {
  AudioFrame,
  LyricDocument,
  LyricLine,
  LyricWord,
  PersistedState,
} from "../types";

export interface RenderLine {
  index: number;
  start: number;
  end: number;
  text: string;
  words: LyricWord[];
  isWordSynced: boolean;
  averageWordDuration: number;
}

export interface RenderMoment {
  index: number;
  line: RenderLine;
  start: number;
  end: number;
  fadeOut: number;
  averageLength: number;
}

export interface AnalyzedLineMeta {
  index: number;
  section: string;
  intensity: number;
  hasExplicitTag: boolean;
  wordDensity: number;
  isRepeated: boolean;
}

export interface RenderStageData {
  lines: RenderLine[];
  currentLineIndex: number | null;
  currentLine: RenderLine | null;
  activeMoment: RenderMoment | null;
  position: number;
  clock: number;
  size: { width: number; height: number };
  fontSize: number;
  textScale: number;
  fontName: string;
  textColor: string;
  accentColor: string;
  secondaryColor: string;
  backgroundColor: string;
  isSample: boolean;
  isPlain: boolean;
  sourceLabel: string;
  trackTitle: string;
  trackArtist: string;
  trackKey?: string;
  trackGenre?: string;
  pointer?: {x:number;y:number} | null;
  artworkDataUrl: string | null;
  progress: number;
  isPlaying: boolean;
  audio: AudioFrame;
  beatPulse: number;
  fullscreen: boolean;
  compact: boolean;
  transparentBackground: boolean;
  settings: PersistedState;
  meta: AnalyzedLineMeta;
  hasConfidentSections: boolean;
  motionDirectorIntensity?: number;
}

export interface StyleRenderResult {
  html: string;
  drawCanvas?: (ctx: CanvasRenderingContext2D, width: number, height: number) => void;
  transitionKey: string;
  shaderModeId?: number | null;
  overlayOpacity?: number;
}

export function buildRenderLines(doc: LyricDocument, _fallbackDuration = 36): RenderLine[] {
  const lines = doc.lines ?? [];
  const isWordDoc = doc.timing === "word";
  return lines.map((line: LyricLine, index: number) => {
    const lineStart = Number.isFinite(line.start) ? line.start : index * 4;
    const nextStart = index + 1 < lines.length && Number.isFinite(lines[index + 1].start)
      ? lines[index + 1].start
      : lineStart + 4.5;
    const fallbackEnd = doc.timing === "plain"
      ? lineStart + 4
      : Math.max(lineStart + 0.8, Math.min(nextStart, lineStart + 7.5));
    const hasExactWords = isWordDoc && Array.isArray(line.words) && line.words.length > 0;
    const words: LyricWord[] = hasExactWords
      ? line.words.map((w, wi) => {
          const ws = Number.isFinite(w.start) ? w.start : lineStart;
          const next = wi + 1 < line.words.length ? line.words[wi + 1].start : fallbackEnd;
          const defaultEnd = Number.isFinite(next) ? next : fallbackEnd;
          const end = Number.isFinite(w.end) ? w.end : defaultEnd;
          return { text: w.text, start: ws, end: Math.max(ws + 0.06, end) };
        })
      : splitPlainWords(line.text, lineStart, fallbackEnd);

    const start = hasExactWords ? words[0]?.start ?? lineStart : lineStart;
    const end = Math.max(start + (hasExactWords ? 0.1 : 0.2), words.at(-1)?.end ?? fallbackEnd);
    const durations = words.map(w => Math.max(0.08, w.end - w.start));
    const averageWordDuration = durations.length
      ? Math.max(0.08, durations.reduce((a, b) => a + b, 0) / durations.length)
      : 0.35;
    return { index, start, end, text: line.text, words, isWordSynced: hasExactWords, averageWordDuration };
  });
}

function splitPlainWords(text: string, start: number, end: number): LyricWord[] {
  const parts = text.trim().split(/\s+/).filter(Boolean);
  if (parts.length === 0) return [];
  // Swift Character.count is grapheme-based, so multi-codepoint Indic letters remain intact.
  const segmenter = typeof Intl.Segmenter === "function" ? new Intl.Segmenter(undefined, { granularity: "grapheme" }) : null;
  const weights = parts.map(word => Math.max(1, segmenter ? Array.from(segmenter.segment(word)).length : Array.from(word).length));
  const total = weights.reduce((a, b) => a + b, 0);
  const span = Math.max(0.4, end - start);
  let cursor = start;
  return parts.map((word, idx) => {
    const wordStart = cursor;
    cursor += span * weights[idx] / total;
    return { text: word, start: wordStart, end: cursor };
  });
}

export function findActiveLineIndex(lines: RenderLine[], position: number, isPlain: boolean): number | null {
  if (lines.length === 0) return null;
  if (isPlain) return 0;
  let found: number | null = null;
  for (let i = 0; i < lines.length; i++) {
    if (lines[i].start <= position + 0.05) found = i;
  }
  return found;
}

export function findActiveMoment(
  lines: RenderLine[],
  _index: number | null,
  position: number,
  isPlain: boolean,
): RenderMoment | null {
  if (isPlain) return null;
  let found: number | null = null;
  for (let i = 0; i < lines.length; i++) {
    if ((lines[i].words[0]?.start ?? lines[i].start) <= position) found = i;
  }
  if (found === null) return null;
  const line = lines[found];
  const first = line.words[0];
  const last = line.words.at(-1);
  if (!first || !last) return null;
  const end = last.end;
  const t = Math.min(1, Math.max(0, (position - end) / 0.85));
  return { index: found, line, start: first.start, end, fadeOut: t * t * (3 - 2 * t), averageLength: line.averageWordDuration };
}

export function inferSectionMeta(lines: RenderLine[], index: number): AnalyzedLineMeta {
  const line = lines[index];
  if (!line) {
    return {
      index,
      section: "Verse",
      intensity: 0.55,
      hasExplicitTag: false,
      wordDensity: 1.5,
      isRepeated: false,
    };
  }
  const normalized = line.text.trim().toLowerCase();
  const repeats = lines.filter((l) => l.text.trim().toLowerCase() === normalized).length;
  const isRepeated = repeats >= 2;
  const span = Math.max(0.6, line.end - line.start);
  const density = line.words.length / span;

  let section = "Verse";
  let intensity = 0.55;
  if (index === 0 && lines.length >= 6) {
    section = "Intro";
    intensity = 0.35;
  } else if (index === lines.length - 1 && lines.length >= 6) {
    section = "Outro";
    intensity = 0.35;
  } else if (isRepeated) {
    section = "Chorus";
    intensity = 0.88;
  } else if (density > 2.8) {
    section = "Pre-Chorus";
    intensity = 0.72;
  } else if (index >= Math.floor(lines.length * 0.65) && index < lines.length - 1) {
    section = "Bridge";
    intensity = 0.62;
  }

  return {
    index,
    section,
    intensity,
    hasExplicitTag: false,
    wordDensity: density,
    isRepeated,
  };
}

export function escapeHtml(text: string): string {
  return text
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

export function formatMmSs(secs: number): string {
  const s = Math.max(0, Math.floor(secs));
  const m = Math.floor(s / 60);
  const r = s % 60;
  return `${m.toString().padStart(2, "0")}:${r.toString().padStart(2, "0")}`;
}
