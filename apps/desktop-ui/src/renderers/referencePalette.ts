import type { PersistedState } from "../types";

type Palette = { deep: string; center: string; light: string };
const palette = (deep: string, center: string, light: string): Palette => ({ deep, center, light });

// Original interpretation of the observed Verci gallery color families.
// Preserve real album artwork and explicitly customized text/accent colors.
const PALETTES: Record<string, Palette> = {
  Ship: palette("#102034", "#245779", "#c17e51"),
  Fisheye: palette("#24112f", "#87315e", "#e28c67"),
  Visual: palette("#082c2c", "#21786c", "#c2ba67"),
  "Fisheye Visual": palette("#36162a", "#a84f53", "#e7a274"),
  Codestyle: palette("#111826", "#243e59", "#b24b40"),
  "Codestyle Visual": palette("#1a1934", "#493e75", "#b14677"),
  Branches: palette("#092820", "#165c43", "#6abd84"),
  Web: palette("#30190f", "#7c421f", "#ed9b4d"),
  Constellation: palette("#11142e", "#303b78", "#8a79c0"),
  "Native Design": palette("#0b213d", "#245fa0", "#71b6f2"),
  Wall: palette("#3d0d13", "#a5252b", "#e35445"),
  Butter: palette("#171b25", "#525b67", "#d8bf74"),
  "Slot Machine": palette("#382b10", "#80631e", "#dfc05f"),
  Record: palette("#181936", "#404a98", "#b65384"),
  "Magnetic Rose": palette("#3b1024", "#832d4c", "#e086a0"),
  Silk: palette("#24212d", "#665d75", "#c8beb6"),
  "Native Design Money": palette("#122a24", "#286757", "#62bd88"),
  "Native Design Map": palette("#17262f", "#327285", "#9bc7ca"),
  "Native Design Notifications": palette("#22213d", "#51488f", "#8fbbde"),
};

export function referenceStylePalette(settings: PersistedState): Palette | null {
  if ((settings.activeExperience ?? "Engines") !== "Engines" ||
      (settings.selectedEngine ?? "Kinetic") !== "Kinetic" || settings.flowLyricsEnabled) return null;
  return PALETTES[settings.selectedStyle ?? "Ship"] ?? null;
}

export function referenceGradient(p: Palette): string {
  return `radial-gradient(ellipse at 100% 40%, ${p.light} 0%, transparent 59%), radial-gradient(ellipse at 49% 38%, ${p.center} 0%, transparent 72%), radial-gradient(ellipse at 36% 110%, #090b13b0 0%, transparent 69%), linear-gradient(112deg, ${p.deep}, ${p.center} 60%, ${p.light})`;
}

// The stock lime accent was not part of the reference animation typography.
// Respect any explicit customization; only the legacy stock colors are replaced.
export function referenceStyleColors(settings: PersistedState) {
  const reference = referenceStylePalette(settings) !== null;
  const text = settings.textColor || "#f4f4f1";
  const accent = settings.accentColor || "#baf26b";
  const secondary = settings.secondaryColor || "#98a2b3";
  return {
    textColor: text,
    accentColor: reference && accent.toLowerCase() === "#baf26b" ? "#f4f4f1" : accent,
    secondaryColor: reference && secondary.toLowerCase() === "#98a2b3" ? "#c5c8d0" : secondary,
  };
}
