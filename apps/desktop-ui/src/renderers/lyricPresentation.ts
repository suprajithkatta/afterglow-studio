import type { LiveLyricsState, LivePlaybackState, LyricDocument, LyricLine } from "../types";

export type PresentationMode = "sample" | "timed" | "plain" | "unavailable";

export interface LyricPresentation {
  mode: PresentationMode;
  document: LyricDocument;
  message: string;
}

const EMPTY_DOCUMENT: LyricDocument = {
  title: "", artist: "", sourceName: "", timing: "plain", lines: [],
};

/** Keep sample and live presentation separate, including during asynchronous track changes. */
export function selectLyricPresentation(
  playback: LivePlaybackState, lyrics: LiveLyricsState, sample: LyricDocument,
): LyricPresentation {
  if (!playback.hasSession || !playback.snapshot) {
    return { mode: "sample", document: sample, message: "" };
  }
  const identity = playback.activeIdentity ?? playback.snapshot.sessionIdentity;
  if (!identity || lyrics.trackIdentity !== identity) {
    return { mode: "unavailable", document: EMPTY_DOCUMENT, message: "Searching lyrics providers…" };
  }
  if (lyrics.status === "found" && lyrics.document?.lines.length) {
    const plain = lyrics.document.timing === "plain";
    return {
      mode: plain ? "plain" : "timed",
      document: lyrics.document,
      message: plain ? "Unsynchronized lyrics · No timestamps" : "",
    };
  }
  const message =
    lyrics.status === "loading" ? "Searching lyrics providers…" :
    lyrics.status === "instrumental" || lyrics.instrumental ? "Instrumental track" :
    lyrics.status === "error" ? "Lyrics lookup failed" :
    "Lyrics unavailable for this track";
  return { mode: "unavailable", document: EMPTY_DOCUMENT, message };
}

/** Matches Swift LyricDocument.line(at:): before the first timestamp there is no active line. */
export function timedLineIndex(lines: readonly Pick<LyricLine, "start">[], position: number): number | null {
  let low = 0;
  let high = lines.length;
  while (low < high) {
    const mid = (low + high) >>> 1;
    if (lines[mid].start <= position) low = mid + 1;
    else high = mid;
  }
  return low === 0 ? null : low - 1;
}
