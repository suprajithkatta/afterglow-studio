import test from "node:test";
import assert from "node:assert/strict";
import { branchAnchor, branchStemProgress, webScaffold } from "../src/renderers/styles";

const fixtures = [
  [0, .12, .18, .2, .27, .41, .48, .61],
  [2, 2, 2.02, 2.02, 2.1, 2.4, 4.5, 4.5],
  Array.from({ length: 15 }, () => 3.1),
  [1],
].map(starts => starts.map((start, index) => ({
  text: "synthetic " + index,
  start,
  end: starts[index + 1] === undefined ? start + 1.1 : Math.max(start + .04, starts[index + 1]),
})));

test("Branches main stem reaches every offshoot before the lyric starts", () => {
  for (const words of fixtures) {
    let previous = 0;
    for (let p = words[0].start - .3; p <= words.at(-1)!.end + .5; p += 1 / 240) {
      const progress = branchStemProgress(words, p);
      assert.ok(Number.isFinite(progress) && progress >= previous - 1e-8 && progress <= 1);
      previous = progress;
      for (let i = 0; i < words.length; i++) {
        if (p >= words[i].start) assert.ok(progress >= branchAnchor(i, words.length) - 1e-8);
      }
    }
    words.forEach((word, i) => assert.ok(branchStemProgress(words, word.start) >= branchAnchor(i, words.length)));
  }
});

test("Web reveals a word's spoke and both endpoints of every visible ring first", () => {
  const radii = [.28, .53, .78, 1];
  for (const words of fixtures) {
    for (let p = words[0].start - .3; p <= words.at(-1)!.end + .5; p += 1 / 240) {
      const { wordSpokes, spokes, rings } = webScaffold(words, p);
      assert.equal(new Set(wordSpokes).size, words.length);
      assert.ok(spokes.every(x => Number.isFinite(x) && x >= 0 && x <= 1));
      for (let i = 0; i < words.length; i++) if (p >= words[i].start) assert.ok(spokes[wordSpokes[i]] >= 1 - 1e-8);
      rings.forEach((ring, k) => ring.forEach((progress, i) => {
        if (progress > 0) {
          assert.ok(spokes[i] >= radii[k] - 1e-8);
          assert.ok(spokes[(i + 1) % spokes.length] >= radii[k] - 1e-8);
        }
      }));
    }
    const p = words[0].start + .1;
    assert.deepEqual(webScaffold(words, p), webScaffold(words, p));
  }
});
