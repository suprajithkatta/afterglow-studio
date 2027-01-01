import assert from "node:assert/strict";
import test from "node:test";
import { artworkStageSettings } from "../src/ui/artworkTheme";
import { deriveArtworkPalette } from "../src/renderers/artworkPalette";
import type { PersistedState } from "../src/types";

const settings = {
  selectedStyle: "Ship", selectedPlayer: "Automatic", fontName: "SF Pro Rounded", textScale: 1,
  textColor: "#F4F2E5", accentColor: "#BAF26B", secondaryColor: "#99A0AA", matchArtwork: true,
  overlayEnabled: false, keepAwake: false, displayIDs: [], pinnedStyles: [], perTrackOffsets: {},
  appTheme: "Match Artwork", backgroundSourceMode: "Original Image",
  backgroundBlur: 12, backgroundOpacity: .7,
} satisfies PersistedState;
const palette = deriveArtworkPalette(new Uint8ClampedArray(Array.from({length: 64}, () => [22, 97, 225, 255]).flat()))!;

test("matching artwork derives only stock stage colors and preserves persisted settings and background", () => {
  const result = artworkStageSettings(settings, palette);
  assert.equal(result.textColor, palette.stageText);
  assert.equal(result.accentColor, palette.stageAccent);
  assert.equal(result.secondaryColor, palette.stageSecondary);
  assert.equal(result.backgroundBlur, 12);
  assert.equal(result.backgroundOpacity, .7);
  assert.equal(settings.accentColor, "#BAF26B");
  assert.equal(settings.textColor, "#F4F2E5");
});

test("explicit custom colors survive matching and opting out restores settings identity", () => {
  const custom = { ...settings, textColor:"#123456", accentColor:"#ae5234" };
  const matched = artworkStageSettings(custom, palette);
  assert.equal(matched.textColor, custom.textColor);
  assert.equal(matched.accentColor, custom.accentColor);
  assert.equal(matched.secondaryColor, palette.stageSecondary);
  const disabled = {...custom, matchArtwork:false};
  assert.equal(artworkStageSettings(disabled, palette), disabled);
  assert.equal(artworkStageSettings(custom, null), custom);
  assert.equal(artworkStageSettings({...settings, appTheme:"Midnight"}, palette).accentColor, palette.stageAccent,
    "fixed shell theme does not disable an explicit stage match preference");
});
