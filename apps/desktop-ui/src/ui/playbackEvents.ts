import type { LivePlaybackState, LivePlaybackTick } from "../types";

/**
 * Apply a small native playback clock event only to its exact metadata version.
 * A tick from a new track, seek, pause or offset state must never be paired
 * with old artwork, lyric identity or transport controls. Keep the entire
 * snapshot by reference: the native clock payload intentionally omits it.
 */
export function mergePlaybackTick(
  current: LivePlaybackState,
  tick: LivePlaybackTick,
): LivePlaybackState | null {
  if (!current.hasSession || !current.isPlaying ||
      current.metadataSeq === undefined ||
      tick.metadataSeq !== current.metadataSeq ||
      !Number.isSafeInteger(tick.seq) || tick.seq <= current.seq ||
      !Number.isFinite(tick.positionSecs) || !Number.isFinite(tick.durationSecs)) {
    return null;
  }
  return {
    ...current,
    seq: tick.seq,
    positionSecs: tick.positionSecs,
    durationSecs: tick.durationSecs,
  };
}
