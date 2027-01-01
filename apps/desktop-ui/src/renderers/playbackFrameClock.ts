import type { LivePlaybackState } from "../types";

/**
 * Interpolate sparse native timeline packets against a monotonic clock.
 * This clock is for rendering only: native transport state stays authoritative.
 * Small packet phase errors are slewed away; seeks, track switches, offset
 * changes and pauses are snapped. Never predict beyond the short freshness cap.
 */
export class PlaybackFrameClock {
  private state: LivePlaybackState;
  private anchorMs: number;
  private lastChangedMs: number;
  private correction = 0;
  private waitingForPacket = false;
  // Native publishes its reconciled clock every 33ms while playing. Five
  // missed ticks are enough to bridge ordinary UI scheduling jitter, while
  // a genuinely disconnected stream stops moving promptly.
  private static readonly MAX_PREDICTION_MS = 165;
  private static readonly SETTLE_MS = 350;
  private static readonly MAX_CORRECTION_SECS = .22;

  constructor(initial: LivePlaybackState, now = performance.now()) {
    this.state = initial;
    this.anchorMs = this.lastChangedMs = now;
  }

  private rate(state = this.state): number {
    // positionSecs is the native Rust PlaybackClock output, which advances
    // at 1x and already applies GSMTC reconciliation and the lyric offset.
    // The nested raw timeline can be stale while the native ticker is healthy;
    // use the sequenced packet freshness, not the raw anchor age or rate.
    return state.hasSession && state.isPlaying && !state.error && state.snapshot ? 1 : 0;
  }

  private raw(state = this.state): number {
    return Number.isFinite(state.positionSecs) ? state.positionSecs : 0;
  }

  private clamp(position: number): number {
    const duration = this.state.durationSecs;
    return Math.max(0, Number.isFinite(duration) && duration > 0 ? Math.min(position, duration) : position);
  }

  /** Hold the last authoritative position until fresh metadata after a seek. */
  markDiscontinuity(): void {
    this.waitingForPacket = true;
    this.correction = 0;
  }

  set(next: LivePlaybackState, now = performance.now()): boolean {
    // The views also reject stale seq for their ordinary state and controls.
    if (next.seq <= this.state.seq) return false;
    const previous = this.state;
    // A clock-only packet can arrive while a seek/offset command is in
    // flight. Its generation is still the old full state, so do not let
    // it acknowledge the pending discontinuity or restart interpolation.
    if (this.waitingForPacket && next.metadataSeq !== undefined &&
        next.metadataSeq === previous.metadataSeq) {
      this.state = { ...previous, seq: next.seq };
      return true;
    }
    const predicted = this.position(now);
    const nextRaw = this.raw(next);
    const sameTrack = previous.hasSession && next.hasSession &&
      previous.activeIdentity === next.activeIdentity &&
      previous.snapshot?.sessionIdentity === next.snapshot?.sessionIdentity &&
      previous.offsetSecs === next.offsetSecs &&
      previous.durationSecs === next.durationSecs;
    const sameRate = this.rate(previous) > 0 && this.rate(previous) === this.rate(next);
    const hardAnchor = this.waitingForPacket || !sameTrack || !sameRate;
    this.waitingForPacket = false;
    this.state = next;
    // Native can emit status-only packets with the same timestamp. They're
    // not fresh progress and must not repeatedly renew the prediction budget.
    if (!hardAnchor && nextRaw === this.raw(previous)) return true;
    this.anchorMs = this.lastChangedMs = now;
    const error = predicted - nextRaw;
    this.correction = !hardAnchor && Math.abs(error) <= Math.min(PlaybackFrameClock.MAX_CORRECTION_SECS, this.rate(next) * PlaybackFrameClock.SETTLE_MS / 1000 * .8)
      ? error : 0;
    return true;
  }

  position(now = performance.now()): number {
    const raw = this.raw();
    const rate = this.waitingForPacket ? 0 : this.rate();
    if (!rate) return this.clamp(raw);
    const elapsed = Math.max(0, Math.min(now - this.anchorMs,
      this.lastChangedMs + PlaybackFrameClock.MAX_PREDICTION_MS - this.anchorMs));
    const remainingCorrection = this.correction * Math.max(0, 1 - elapsed / PlaybackFrameClock.SETTLE_MS);
    return this.clamp(raw + elapsed / 1000 * rate + remainingCorrection);
  }
}
