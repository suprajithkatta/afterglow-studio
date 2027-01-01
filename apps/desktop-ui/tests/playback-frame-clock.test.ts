import assert from "node:assert/strict";
import test from "node:test";
import type { LivePlaybackState } from "../src/types";
import { PlaybackFrameClock } from "../src/renderers/playbackFrameClock";

function state(seq: number, positionSecs: number, patch: Partial<LivePlaybackState> = {}): LivePlaybackState {
  return {
    seq, positionSecs, durationSecs: 100, hasSession: true, monitoringEnabled: true,
    activeIdentity: "track-a", isPlaying: true, offsetSecs: 0, error: null,
    availableSessions: [], snapshot: {
      title: "Synthetic", artist: "Fixture", sourceAppId: "fixture", playerKind: "other",
      playerLabel: "Fixture", album: "", albumArtist: "", trackNumber: 0, genres: [],
      playbackStatus: "Playing", isPlaying: true, playbackRate: 1, positionSecs,
      durationSecs: 100, timelineLastUpdatedUnixSecs: 0, timelineStale: false,
      canPlay: true, canPause: true, canSeek: true, canNext: true, canPrevious: true,
      artworkDataUrl: null, sessionIdentity: "track-a",
    }, ...patch,
  };
}

for (const hz of [60, 120, 240]) {
  test("native 33ms ticker yields continuous display time at " + hz + "Hz", () => {
    const clock = new PlaybackFrameClock(state(1, 20), 0);
    let seq = 1, nextPacket = 33, prev = 20;
    let minStep = Infinity, maxStep = 0, maxError = 0;
    for (let frame = 1; frame <= hz * 3; frame++) {
      const now = frame * 1000 / hz;
      while (nextPacket <= now) {
        clock.set(state(++seq, 20 + nextPacket / 1000), nextPacket);
        nextPacket += 33;
      }
      const pos = clock.position(now);
      const step = pos - prev;
      minStep = Math.min(minStep, step); maxStep = Math.max(maxStep, step);
      maxError = Math.max(maxError, Math.abs(pos - (20 + now / 1000)));
      assert(step > 0 && step < (2 / hz), "no duplicate/frozen/backward display frame");
      prev = pos;
    }
    assert(maxError < .001);
    console.log({ hz, minStep, maxStep, maxError });
  });
}

for (const hz of [120, 240]) {
  test("packet jitter slews correction without visible backward motion at " + hz + "Hz", () => {
    const c = new PlaybackFrameClock(state(1, 10), 0);
    const arrivals = [33, 71, 103, 163, 176, 215, 245, 296, 331, 368, 402, 433];
    let index = 0, prev = 10;
    let minStep = Infinity, maxStep = 0;
    for (let f = 1; f <= hz / 2; f++) {
      const ms = f * 1000 / hz;
      while (index < arrivals.length && arrivals[index] <= ms) {
        c.set(state(index + 2, 10 + (index + 1) * .033), arrivals[index]); index++;
      }
      const pos = c.position(ms);
      const step = pos - prev;
      minStep = Math.min(minStep, step); maxStep = Math.max(maxStep, step);
      assert(step > 0 && step < (2 / hz), "jitter must not freeze, reverse or skip display frames");
      prev = pos;
    }
    console.log({ hz, jitterMinStep: minStep, jitterMaxStep: maxStep });
  });
}

test("duplicate native positions and missing packets don't renew the 165ms bound", () => {
  const c = new PlaybackFrameClock(state(1, 20), 0);
  c.set(state(2, 20), 33);
  c.set(state(3, 20), 99);
  c.set(state(4, 20), 200);
  assert(Math.abs(c.position(10000) - 20.165) < 1e-9);
});

test("a 240Hz display reaches the stale bound exactly, then freezes without extra prediction", () => {
  const c = new PlaybackFrameClock(state(1, 20), 0);
  let previous = 20;
  for (let frame = 1; frame <= 240; frame++) {
    const now = frame * 1000 / 240;
    const pos = c.position(now);
    assert(Math.abs(pos - (20 + Math.min(now, 165) / 1000)) < 1e-9);
    assert(pos >= previous);
    if (now >= 165 + 1000 / 240) assert.equal(pos, previous);
    previous = pos;
  }
});

test("pause, resume, seek, track change, stale packet, offset and end clamp", () => {
  const c = new PlaybackFrameClock(state(1, 12), 0);
  assert.equal(c.position(50), 12.05);
  assert(c.set(state(2, 12.05, { isPlaying: false }), 50));
  assert.equal(c.position(1000), 12.05);
  c.set(state(3, 12.05), 1000);
  assert(Math.abs(c.position(1050) - 12.1) < 1e-9);
  c.markDiscontinuity();
  assert.equal(c.position(1075), 12.05);
  c.set(state(4, 62), 1100);
  assert.equal(c.position(1100), 62);
  assert.equal(c.set(state(3, 25), 1130), false);
  assert(Math.abs(c.position(1130) - 62.03) < 1e-9);
  c.set(state(5, 62.17, { offsetSecs: .14 }), 1135);
  assert.equal(c.position(1135), 62.17);
  c.set(state(6, 2, { activeIdentity: "track-b" }), 1200);
  assert.equal(c.position(1200), 2);
  c.set(state(7, 99.98), 1250);
  assert.equal(c.position(1450), 100);
  c.set(state(8, 0, { hasSession: false }), 1460);
  assert.equal(c.position(3000), 0);
});

test("fresh native ticker remains smooth despite stale raw GSMTC anchor/rate", () => {
  const initial = state(1, 11);
  initial.snapshot = { ...initial.snapshot!, playbackRate: 1.5, timelineStale: true };
  const c = new PlaybackFrameClock(initial, 0);
  assert.equal(c.position(10), 11.01);
  assert.equal(c.position(1000), 11.165);
  c.set(state(2, 20, { error: "lost connection" }), 1000);
  assert.equal(c.position(2000), 20);
});
