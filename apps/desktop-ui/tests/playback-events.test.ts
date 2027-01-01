import assert from "node:assert/strict";
import test from "node:test";
import type { LivePlaybackState, LivePlaybackTick } from "../src/types";
import { PlaybackFrameClock } from "../src/renderers/playbackFrameClock";
import { mergePlaybackTick } from "../src/ui/playbackEvents";

const art = "data:image/png;base64,synthetic-artwork";
function full(seq: number, patch: Partial<LivePlaybackState> = {}): LivePlaybackState {
  return {
    seq, metadataSeq: seq, positionSecs: 10, durationSecs: 60, hasSession: true,
    monitoringEnabled: true, activeIdentity: "a", isPlaying: true, offsetSecs: 0,
    error: null, availableSessions: [],
    snapshot: {
      sourceAppId: "fixture", playerKind: "other", playerLabel: "Fixture",
      title: "Synthetic", artist: "Fixture", album: "", albumArtist: "", trackNumber: 0,
      genres: [], playbackStatus: "Playing", isPlaying: true, playbackRate: 1,
      positionSecs: 10, durationSecs: 60, timelineLastUpdatedUnixSecs: null,
      timelineStale: false, canPlay: true, canPause: true, canSeek: true,
      canNext: true, canPrevious: true, artworkDataUrl: art, sessionIdentity: "a",
    },
    ...patch,
  };
}
function tick(seq: number, metadataSeq: number, positionSecs = 10.1): LivePlaybackTick {
  return { seq, metadataSeq, positionSecs, durationSecs: 60 };
}

test("tiny clock packets keep artwork, session and control metadata by reference", () => {
  const start = full(10);
  let current = start;
  for (let n = 1; n <= 120; n++) {
    const next = mergePlaybackTick(current, tick(10 + n, 10, 10 + n * .033))!;
    assert(next);
    assert.equal(next.snapshot, start.snapshot);
    assert.equal(next.availableSessions, start.availableSessions);
    assert.equal(next.snapshot?.artworkDataUrl, art);
    assert.equal(next.activeIdentity, "a");
    assert.equal(next.snapshot?.canSeek, true);
    assert.equal(next.metadataSeq, 10);
    assert.equal(next.positionSecs, 10 + n * .033);
    current = next;
  }
  assert.equal(current.seq, 130);
  assert.equal(start.seq, 10);
});

test("tick from newer metadata before full state is ignored; older full/ticks cannot roll back", () => {
  let current = full(10);
  const clock = new PlaybackFrameClock(current, 0);
  const applyFull = (next: LivePlaybackState, ms: number) => {
    if (next.seq <= current.seq) return false;
    assert(clock.set(next, ms));
    current = next;
    return true;
  };
  const applyTick = (packet: LivePlaybackTick, ms: number) => {
    const next = mergePlaybackTick(current, packet);
    if (!next) return false;
    assert(clock.set(next, ms));
    current = next;
    return true;
  };
  const first = current;
  assert.equal(applyTick(tick(13, 12, 3.1), 33), false);
  assert.equal(current, first);
  assert.equal(applyTick(tick(11, 10), 40), true);
  assert.equal(applyTick(tick(11, 10), 41), false);
  const trackB = full(12, {
    positionSecs: 3, activeIdentity: "b", snapshot: { ...first.snapshot!,
      sessionIdentity: "b", artworkDataUrl: "data:image/png;base64,second", canSeek: false },
  });
  assert.equal(applyFull(trackB, 50), true);
  assert.equal(clock.position(50), 3);
  assert.equal(applyTick(tick(14, 10, 22), 51), false);
  assert.equal(applyTick(tick(15, 12, 3.1), 150), true);
  assert.equal(current.snapshot, trackB.snapshot);
  assert.equal(current.snapshot?.canSeek, false);
  assert.equal(current.positionSecs, 3.1);
  assert.equal(applyFull(first, 151), false);
  assert.equal(applyTick(tick(15, 12, 99), 152), false);
});

test("seek, offset, pause and metadata changes invalidate old-version ticks", () => {
  let current = full(20);
  const clock = new PlaybackFrameClock(current, 0);
  const fullChange = (next: LivePlaybackState, at: number) => {
    assert(clock.set(next, at));
    current = next;
  };
  clock.markDiscontinuity();
  // The older-generation ticker may continue until native acknowledges
  // the seek. It must not unfreeze the rendered clock prematurely.
  const inFlight = mergePlaybackTick(current, tick(21, 20, 10.033))!;
  assert(inFlight);
  assert(clock.set(inFlight, 33));
  current = inFlight;
  assert.equal(clock.position(50), 10);
  fullChange(full(22, { positionSecs: 25 }), 66);
  assert.equal(clock.position(66), 25);
  assert.equal(mergePlaybackTick(current, tick(23, 20, 10)), null);
  fullChange(full(24, { positionSecs: 25.2, offsetSecs: .2 }), 90);
  assert.equal(clock.position(90), 25.2);
  assert.equal(mergePlaybackTick(current, tick(25, 22, 25.01)), null);
  fullChange(full(26, { positionSecs: 25.3, isPlaying: false }), 100);
  assert.equal(clock.position(2000), 25.3);
  assert.equal(mergePlaybackTick(current, tick(27, 24, 30)), null);
  assert.equal(mergePlaybackTick(current, tick(28, 26, 30)), null);
  fullChange(full(29, { positionSecs: 25.3 }), 2000);
  const resumed = mergePlaybackTick(current, tick(30, 29, 25.333))!;
  assert(resumed);
  assert(clock.set(resumed, 2033));
  assert(Math.abs(clock.position(2033) - 25.333) < 1e-9);
});

test("missing metadata version, idle state or invalid clock fields fail closed", () => {
  const start = full(10);
  assert.equal(mergePlaybackTick(full(10, { metadataSeq: undefined }), tick(11, 10)), null);
  assert.equal(mergePlaybackTick(full(10, { hasSession: false }), tick(11, 10)), null);
  assert.equal(mergePlaybackTick(start, tick(11, 10, Number.NaN)), null);
  assert.equal(mergePlaybackTick(start, { ...tick(11, 10), durationSecs: Infinity }), null);
  assert.equal(mergePlaybackTick(start, tick(10.2, 10)), null);
});
