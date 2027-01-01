import type { PersistedState } from "../types";
import { referenceGradient, referenceStylePalette } from "./referencePalette";
import { REFERENCE_GRAIN } from "./referenceGrain";
import { validEmbeddedArtwork } from "./artworkPalette";

const clamp=(value:number,lo:number,hi:number)=>Math.max(lo,Math.min(hi,value));

/** Mirrors the live artwork geometry/opacity of Swift FullArtworkBackgroundLayer. */
export function artworkAppearance(settings:PersistedState, clock:number, beat:number, width:number,height:number) {
  const imageMode=(settings.backgroundSourceMode??"Original Image")==="Original Image";
  const moving=(settings.backgroundMotionMode??"Subtle Movement")==="Subtle Movement";
  const blur=clamp(settings.backgroundBlur??0,0,40);
  const darkness=clamp(settings.backgroundDarkness??0.38,0,0.9);
  const opacity=clamp(settings.backgroundOpacity??1,0.05,1);
  const overscan=blur>0?Math.min(0.18,blur*0.0045):0;
  const motionScale=moving?0.055+0.022*Math.sin(clock*0.09)+beat*0.014:0;
  const scale=1+overscan+motionScale;
  const driftX=moving?Math.sin(clock*0.07)*Math.min(18,Math.max(0,width*(scale-1)*0.42)):0;
  const driftY=moving?Math.cos(clock*0.06)*Math.min(12,Math.max(0,height*(scale-1)*0.42)):0;
  const position=settings.backgroundPosition==="Top"?"center top":settings.backgroundPosition==="Bottom"?"center bottom":"center center";
  return {imageMode,blur,darkness,opacity,position,scale,driftX,driftY,moving};
}

/** Persistent stage layer: avoid reallocating or decoding the artwork on every frame. */
export class ArtworkBackground {
  readonly element:HTMLDivElement;
  private image:HTMLImageElement;
  private shade:HTMLDivElement;
  private source:string|null=null;
  private grain:HTMLDivElement;
  private lastBackground = "";
  private referenceGrain = false;
  private inputSource: string | null | undefined = undefined;
  private lastStaticKey = "";
  private lastTransform = "";
  private enabled = true;
  private visibleArtwork = false;
  private showsImage = false;
  private moving = false;

  get hasReferenceGrain(): boolean { return this.referenceGrain; }

  constructor(){
    this.element=document.createElement("div");
    this.element.className="ag-artwork-background";
    this.element.style.cssText="position:absolute;inset:0;overflow:hidden;pointer-events:none;isolation:isolate;contain:paint;background:linear-gradient(145deg,#0b0d10,#08090c)";
    this.image=document.createElement("img");
    this.image.alt="";
    this.image.style.cssText="position:absolute;inset:0;width:100%;height:100%;object-fit:cover;display:none;pointer-events:none;transition:opacity 240ms ease";
    this.shade=document.createElement("div");
    this.shade.style.cssText="position:absolute;inset:0;pointer-events:none;display:none";
    this.grain=document.createElement("div");
    this.grain.className="ag-reference-grain";
    this.grain.style.cssText=`position:absolute;inset:0;pointer-events:none;display:none;background-image:url("${REFERENCE_GRAIN}");background-repeat:repeat;background-size:96px 96px;mix-blend-mode:soft-light;opacity:.38`;
    this.element.append(this.image,this.shade,this.grain);
  }
  update(settings:PersistedState, source:string|null, clock:number,beat:number,width:number,height:number,enabled:boolean):boolean {
    // Properties unrelated to time should never invalidate style or paint on
    // every lyric frame. The backdrop is often completely static; keep its
    // gradient, grain and hidden image out of the animation hot path.
    if (enabled !== this.enabled) {
      this.enabled = enabled;
      this.element.style.display = enabled ? "block" : "none";
      this.lastStaticKey = "";
    }
    if (!enabled) {
      if (this.referenceGrain) this.grain.style.display = "none";
      this.referenceGrain = false;
      return false;
    }

    // Validate only if the Windows-supplied embedded source actually changed.
    if (source !== this.inputSource) {
      this.inputSource = source;
      const valid = validEmbeddedArtwork(source) ? source : null;
      if (valid !== this.source) {
        this.source = valid;
        if (valid) this.image.src = valid;
        else this.image.removeAttribute("src");
        this.lastStaticKey = "";
        this.lastTransform = "";
      }
    }
    const valid = this.source;
    const accent = settings.accentColor || "#baf26b", secondary = settings.secondaryColor || "#98a2b3";
    // Use values, not object identity: settings can be mutated in place by
    // the controls and can also arrive as a fresh object on every frame.
    const staticKey = JSON.stringify([
      settings.backgroundSourceMode, settings.backgroundMotionMode,
      settings.backgroundPosition, settings.backgroundBlur, settings.backgroundOpacity,
      settings.backgroundDarkness, accent, secondary, settings.selectedStyle,
      settings.selectedEngine, settings.activeExperience, settings.flowLyricsEnabled,
      settings.filmGrainEnabled,
    ]);
    if (staticKey !== this.lastStaticKey) {
      this.lastStaticKey = staticKey;
      const art = artworkAppearance(settings, clock, beat, width, height);
      const showsImage = valid !== null && art.imageMode;
      const colorTheme = valid !== null && !art.imageMode;
      this.showsImage = showsImage;
      this.visibleArtwork = showsImage || colorTheme;
      this.moving = art.moving;
      this.image.style.display = valid ? "block" : "none";
      if (valid) {
        this.image.style.objectPosition = art.position;
        this.image.style.transformOrigin = art.position;
        this.image.style.opacity = String(showsImage ? art.opacity : colorTheme ? 0.32 : 0);
        this.image.style.filter = `blur(${showsImage ? art.blur : 24}px)`;
        this.lastTransform = "";
      }
      this.shade.style.display = showsImage ? "block" : "none";
      if (showsImage) {
        this.shade.style.background = `radial-gradient(ellipse at center,transparent 28%,rgba(0,0,0,${Math.min(0.52,art.darkness*0.72)}) 100%),rgba(0,0,0,${art.darkness})`;
      }
      const palette = referenceStylePalette(settings);
      const stockTheme = accent.toLowerCase() === "#baf26b" && secondary.toLowerCase() === "#98a2b3";
      const designed = palette !== null && !showsImage && (art.imageMode || stockTheme);
      const background = showsImage ? "linear-gradient(145deg,#0b0d10,#08090c)" :
        designed ? referenceGradient(palette) :
        `radial-gradient(ellipse at 28% 30%,color-mix(in srgb,${accent} 18%,transparent),transparent 65%),radial-gradient(ellipse at 75% 75%,color-mix(in srgb,${secondary} 20%,transparent),transparent 65%),linear-gradient(145deg,#0b0d10,#08090c)`;
      if (background !== this.lastBackground) {
        this.lastBackground = background;
        this.element.style.background = background;
      }
      this.referenceGrain = designed && (settings.filmGrainEnabled ?? true);
      const grainDisplay = this.referenceGrain ? "block" : "none";
      if (this.grain.style.display !== grainDisplay) this.grain.style.display = grainDisplay;
    }

    // When album art moves, animate only its transform. A static backdrop has
    // no DOM writes after the first frame, even during lyrics/beat changes.
    if (valid && (this.moving || !this.lastTransform)) {
      const art = artworkAppearance(settings, clock, beat, width, height);
      const transform = this.showsImage
        ? `translate(${art.driftX.toFixed(2)}px,${art.driftY.toFixed(2)}px) scale(${art.scale.toFixed(4)})`
        : `scale(${(art.moving ? 1.14 + 0.03 * Math.sin(clock * 0.11) : 1.14).toFixed(4)})`;
      if (this.lastTransform !== transform) {
        this.lastTransform = transform;
        this.image.style.transform = transform;
      }
    }
    return this.visibleArtwork;
  }
}
