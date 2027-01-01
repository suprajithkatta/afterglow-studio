import { ArtworkPaletteController, type ArtworkPalette } from "../renderers/artworkPalette";
import type { LivePlaybackState, PersistedState } from "../types";

const CSS_FIELDS = {
  dominant: "--artwork-dominant",
  secondary: "--artwork-secondary",
  accent: "--artwork-accent",
  canvas: "--artwork-canvas",
  ambient: "--artwork-ambient",
  surface: "--artwork-surface",
  border: "--artwork-border",
  ink: "--artwork-ink",
  muted: "--artwork-muted",
  buttonInk: "--artwork-button-ink",
} as const;

const STAGE_CSS_FIELDS = {
  stageAccent: "--stage-artwork-accent",
  stageSecondary: "--stage-artwork-secondary",
  dominant: "--stage-artwork-dominant",
} as const;

const HEX = /^#[0-9a-f]{6}$/i;

export function isDefaultArtworkBackground(settings: PersistedState): boolean {
  return (settings.backgroundSourceMode ?? "Original Image") === "Original Image" &&
    (settings.backgroundMotionMode ?? "Subtle Movement") === "Subtle Movement" &&
    (settings.backgroundPosition ?? "Center") === "Center" &&
    Math.abs(settings.backgroundBlur ?? 0) < .001 &&
    Math.abs((settings.backgroundDarkness ?? .38) - .38) < .001 &&
    Math.abs((settings.backgroundOpacity ?? 1) - 1) < .001 &&
    !settings.customBackgroundImagePath;
}
const stock = (value: string, defaults: string[]) =>
  defaults.includes((value || "").replace(/^#/, "").toLowerCase());

/** The automatic palette is display-only. Keep explicit custom colors and
 * all persisted background options unchanged, even when matching is on. */
export function artworkStageSettings(settings: PersistedState, palette: ArtworkPalette | null): PersistedState {
  if (!settings.matchArtwork || !palette) return settings;
  const textColor = stock(settings.textColor, ["f4f2e5", "f4f4f1"]) && HEX.test(palette.stageText)
    ? palette.stageText : settings.textColor;
  const accentColor = stock(settings.accentColor, ["baf26b"]) && HEX.test(palette.stageAccent)
    ? palette.stageAccent : settings.accentColor;
  const secondaryColor = stock(settings.secondaryColor, ["99a0aa", "98a2b3"]) && HEX.test(palette.stageSecondary)
    ? palette.stageSecondary : settings.secondaryColor;
  if (textColor === settings.textColor && accentColor === settings.accentColor && secondaryColor === settings.secondaryColor) return settings;
  return { ...settings, textColor, accentColor, secondaryColor };
}

/** One instance per view. No sampling, settings object creation, or DOM
 * updates in the render loop; only full playback/settings events update it. */
export class ViewArtworkTheme {
  private controller = new ArtworkPaletteController();
  private palette: ArtworkPalette | null = null;
  private settings: PersistedState | null = null;
  private derived: PersistedState | null = null;

  constructor(private readonly onChange: () => void) {}

  update(settings: PersistedState, playback: LivePlaybackState, dark: boolean): void {
    this.settings = settings;
    const source = (settings.matchArtwork || settings.appTheme === "Match Artwork") && playback.hasSession
      ? playback.snapshot?.artworkDataUrl ?? null : null;
    this.controller.update(source, dark, palette => {
      this.palette = palette;
      this.derived = this.settings ? artworkStageSettings(this.settings, palette) : null;
      this.onChange();
    });
    // Same artwork/theme can accompany new user color or style settings.
    this.derived = artworkStageSettings(settings, this.palette);
  }

  stageSettings(settings: PersistedState): PersistedState {
    return this.settings === settings ? this.derived ?? settings : settings;
  }

  applyShell(element: HTMLElement | null): void {
    if (!element) return;
    if (this.settings) element.dataset.roomBackdrop = isDefaultArtworkBackground(this.settings) ? "default" : "custom";

    // Stage matching follows its independent opt-in, not the shell theme.
    // Color derivation uses the dark-stage fields even under a fixed light
    // app theme. The full-window stage can blend its default backdrop without
    // ever replacing a user-customized source, opacity, blur or movement.
    const stagePalette = this.settings?.matchArtwork ? this.palette : null;
    if (stagePalette && Object.keys(STAGE_CSS_FIELDS).every(field => HEX.test(stagePalette[field as keyof typeof STAGE_CSS_FIELDS]))) {
      element.dataset.stageArtworkPalette = "ready";
      for (const [field, name] of Object.entries(STAGE_CSS_FIELDS)) {
        const color = stagePalette[field as keyof typeof STAGE_CSS_FIELDS];
        if (element.style.getPropertyValue(name) !== color) element.style.setProperty(name, color);
      }
    } else {
      delete element.dataset.stageArtworkPalette;
      for (const name of Object.values(STAGE_CSS_FIELDS)) element.style.removeProperty(name);
    }
    const palette = this.settings?.appTheme === "Match Artwork" ? this.palette : null;
    if (palette && Object.keys(CSS_FIELDS).every(field => HEX.test(palette[field as keyof typeof CSS_FIELDS]))) {
      element.dataset.artworkPalette = "ready";
      for (const [field, name] of Object.entries(CSS_FIELDS)) {
        const color = palette[field as keyof typeof CSS_FIELDS];
        if (element.style.getPropertyValue(name) !== color) element.style.setProperty(name, color);
      }
    } else {
      delete element.dataset.artworkPalette;
      for (const name of Object.values(CSS_FIELDS)) element.style.removeProperty(name);
    }
  }

  dispose(): void { this.controller.dispose(); }
}

export function themeIsDark(settings: PersistedState, themes: Array<{id: string; isDark: boolean}>): boolean {
  return themes.find(t => t.id === (settings.appTheme ?? "Midnight"))?.isDark ?? true;
}
