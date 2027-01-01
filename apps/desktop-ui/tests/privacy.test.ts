import assert from "node:assert/strict";
import test from "node:test";
import { privateActionError, privateDiagnosticText, privateErrorText } from "../src/ui/privacy";
import { validEmbeddedArtwork } from "../src/renderers/artworkPalette";

const marker = "SYNTHETIC_PRIVATE_MARKER";
test("diagnostic errors redact paths, URLs, authentication and embedded data", () => {
  const privateValues = [
    `C:\\Users\\${marker}\\Music\\lyrics.lrc`,
    `\\\\host\\share\\${marker}`,
    `/home/${marker}/lyrics.lrc`,
    `https://fixture.invalid/?apikey=${marker}`,
    `Authorization: Bearer ${marker}`,
    `Authorization: Basic ${marker}`,
    `"apiKey":"${marker}"`,
    `X-API-Key: ${marker}`,
    `data:image/png;base64,${marker}`,
  ];
  for (const value of privateValues) {
    assert.ok(!privateErrorText(value).includes(marker), "sensitive fixture marker survived redaction");
  }
  assert.equal(privateErrorText("Player denied the command"), "Player denied the command");
  assert.ok(!privateActionError("Save credential", marker).includes(marker));
});

test("legacy track-specific diagnostic logs omit listening history", () => {
  assert.equal(privateDiagnosticText(`Detected track: '${marker}' by '${marker}'`), "Windows media track detected");
  assert.equal(privateDiagnosticText(`Lookup finished for '${marker}' — status: found`), "Lyrics lookup finished · found");
});

test("artwork media URL validator allows embedded raster images, denies remote/active media", () => {
  assert.equal(validEmbeddedArtwork("data:image/png;base64,AA=="), true);
  assert.equal(validEmbeddedArtwork("data:image/jpeg;base64,AA=="), true);
  assert.equal(validEmbeddedArtwork("data:image/svg+xml;base64,AA=="), false);
  assert.equal(validEmbeddedArtwork("https://fixture.invalid/album.jpg"), false);
  assert.equal(validEmbeddedArtwork("data:text/html;base64,AA=="), false);
});
