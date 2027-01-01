import { AfterglowStageHost, getActiveStageLoopCount } from "../src/renderers/stageHost";
import { ALL_STYLE_IDS } from "../src/renderers/styles";
import { ALL_MOTION_SYSTEM_IDS } from "../src/renderers/motionSystems";
import { ALL_KINETIC_PRO_PRESETS } from "../src/renderers/kineticPro";
import { PRESET_DESCRIPTORS } from "../src/renderers/presets";
import { AfterglowWebGL2Engine, NEUTRAL_AUDIO_FRAME } from "../src/shaders/webgl2Engine";
import { METAL_SHADER_MODES } from "../src/shaders/metalShaders";
import type { PersistedState, LyricDocument } from "../src/types";
const settings = {
  selectedStyle: "Ship", selectedEngine: "Kinetic", activeExperience: "Engines", selectedPlayer: "Automatic",
  fontName: "SF Pro Rounded", textScale: 1, textColor: "#f4f4f1", accentColor: "#baf26b",
  secondaryColor: "#98a2b3", matchArtwork: false, overlayEnabled: false, keepAwake: false, displayIDs: [], pinnedStyles: [], perTrackOffsets: {},
} satisfies PersistedState;
const doc: LyricDocument = {
  title: "Test track", artist: "Test artist", sourceName: "fixture", timing: "word",
  lines: Array.from({length: 8}, (_, i) => {
    const start = 5 + 4 * i;
    return { start, text: "Test one two three", words: ["Test","one","two","three"].map((text, j) => ({ text, start: start + j * .8, end: start + (j+1) * .8 })) };
  }),
};
const mount = document.createElement("div");
mount.style.cssText = "position:relative;width:900px;height:500px";
document.body.appendChild(mount);
const host = new AfterglowStageHost({enableWebGL2: false});
host.attachTo(mount);
const base = { settings, document: doc, positionSecs: 14.5, durationSecs: 45, isPlaying: true, isSample: false, sourceLabel: "LIVE", trackTitle: doc.title, trackArtist: doc.artist, artworkDataUrl: null, audio: NEUTRAL_AUDIO_FRAME, clockSecs: 2.5, presentationMode: "timed" as const };
const cases: [string, Partial<PersistedState>][] = [
  ...ALL_STYLE_IDS.map(id => [id,{selectedStyle:id}] as [string, Partial<PersistedState>]),
  ...ALL_MOTION_SYSTEM_IDS.map(id => [id,{selectedEngine:"Motion 30", selectedMotionSystem:id, autoMotionDirector:false}] as [string, Partial<PersistedState>]),
  ...ALL_KINETIC_PRO_PRESETS.map(id => [id,{activeExperience:"Kinetic Pro", kineticTypography:{activePreset:id} as PersistedState["kineticTypography"]}] as [string, Partial<PersistedState>]),
  ...Object.keys(PRESET_DESCRIPTORS).map(id => [id,{selectedEngine:"Presets", selectedPreset:id, autoDirectorEnabled:false}] as [string, Partial<PersistedState>]),
  ...["Flow","Cinema","Float","Pulse","Minimal"].map(id => [id,{selectedEngine:id}] as [string, Partial<PersistedState>]),
  ["Notification Flow",{activeExperience:"Notification Flow"}],
];
const errors: string[] = [];
for (const [name, patch] of cases) {
  try {
    const result = host.renderFrame({...base, settings:{...settings,...patch}});
    if (!result.html && !result.drawCanvas) errors.push(name + ": no HTML or canvas renderer");
  } catch (err) { errors.push(name + ": " + String(err)); }
}
const plain = {...doc, timing: "plain" as const};
host.renderFrame({...base, document:plain, presentationMode:"plain"});
const scroll = host.domLayer.querySelector<HTMLElement>("[aria-label='Unsynchronized lyrics']");
if (!scroll || scroll.textContent?.split("Test one two three").length !== 9) errors.push("plain text does not contain all eight lines");
host.renderFrame({...base, document:plain, presentationMode:"plain", positionSecs:16});
if (scroll !== host.domLayer.querySelector("[aria-label='Unsynchronized lyrics']")) errors.push("plain view replaced on clock tick");
host.renderFrame({...base, document:{...doc,lines:[]}, presentationMode:"unavailable", presentationMessage:"Lyrics unavailable for this track"});
if (!host.domLayer.textContent?.includes("Lyrics unavailable") || host.domLayer.textContent.includes("Test one two three")) errors.push("unavailable scene displayed incorrect content");
host.renderFrame({...base,positionSecs:1});
if (host.domLayer.textContent?.includes("Test one two three")) errors.push("first timed line appears too early");
const image="data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aVf8AAAAASUVORK5CYII=";
host.renderFrame({...base,artworkDataUrl:image,settings:{...settings,backgroundSourceMode:"Original Image",backgroundMotionMode:"Static",backgroundPosition:"Top",backgroundBlur:0,backgroundOpacity:0.8}});
const art=host.element.querySelector<HTMLImageElement>(".ag-artwork-background img");
if (!art || art.getAttribute("src")!==image || art.style.opacity!=="0.8" || art.style.objectPosition!=="center top") errors.push("artwork settings were not applied");
host.renderFrame({...base,artworkDataUrl:image,settings:{...settings,backgroundSourceMode:"Color Theme"}});
if (art?.style.opacity!=="0.32")errors.push("color-theme artwork mode missing");
// The real DOM should show a centered, individually timed word stack instead of a static phrase.
const styleFrame={...base,positionSecs:14.5,settings:{...settings,selectedStyle:"Visual"}};
host.renderFrame(styleFrame);
const visualWords=host.domLayer.querySelectorAll<HTMLElement>("[data-verci-word]");
const rollingVisual=host.domLayer.querySelectorAll<HTMLElement>("[data-hero-key]");
const visibleVisual=Array.from(rollingVisual).filter(word=>Number(word.style.opacity)>.01);
const futureVisual=host.domLayer.querySelector<HTMLElement>("[data-verci-word='2']");
if(rollingVisual.length<1||rollingVisual.length>6||visibleVisual.length>5||!host.domLayer.querySelector("[data-verci-word='1']")?.textContent?.includes("one")||Number(futureVisual?.style.opacity??0)>.01||!Array.from(visualWords).every(word=>word.textContent?.trim().length))errors.push("visual timed rolling word stack missing");
const slotStart={...base,positionSecs:13.81,settings:{...settings,selectedStyle:"Slot Machine"}};
host.renderFrame(slotStart);
const slotWord=host.domLayer.querySelector<HTMLElement>("[data-verci-word='1'] [data-verci-slot-letter]");
const beforeRoll=slotWord?.style.transform;
host.renderFrame({...slotStart,positionSecs:14.12});
const settledRoll=host.domLayer.querySelector<HTMLElement>("[data-verci-word='1'] [data-verci-slot-letter]")?.style.transform;
if(!beforeRoll||!settledRoll||beforeRoll===settledRoll||host.domLayer.querySelectorAll("[data-verci-slot-row] [data-verci-word]").length>3)errors.push("horizontal slot reels did not roll three words over time");
host.renderFrame({...base,positionSecs:13.81,settings:{...settings,selectedStyle:"Fisheye"}});
const lensBefore=host.domLayer.querySelector<HTMLElement>("[data-verci-word='1']")?.style.transform;
host.renderFrame({...base,positionSecs:14.08,settings:{...settings,selectedStyle:"Fisheye"}});
const lensAfter=host.domLayer.querySelector<HTMLElement>("[data-verci-word='1']")?.style.transform;
if(!lensBefore||!lensAfter||lensBefore===lensAfter||host.domLayer.querySelectorAll("[data-hero-key]").length>3)errors.push("fisheye three-word focal plane snapped instead of moving");
host.renderFrame({...base,positionSecs:14.5,settings:{...settings,selectedStyle:"Native Design"}});
const chatWords=host.domLayer.querySelectorAll<HTMLElement>("[aria-label='Lyric conversation'] [data-verci-word]");
if(chatWords.length!==4||chatWords[2]?.style.opacity!=="0"||Number(chatWords[1]?.style.opacity)===0)errors.push("native chat bubble missing word-level timed reveal");
// Compare the same timed frame with and without pointer movement in a magnetic scene.
const magneticInput={...base,settings:{...settings,selectedStyle:"Record"},positionSecs:14.5};
window.dispatchEvent(new Event("pointerleave"));
host.renderFrame(magneticInput);
const ctx=host.canvas2d.getContext("2d")!;
const before=ctx.getImageData(0,0,host.canvas2d.width,host.canvas2d.height).data;
const rect=host.element.getBoundingClientRect();
window.dispatchEvent(new PointerEvent("pointermove",{clientX:rect.left+rect.width/2,clientY:rect.top+rect.height*0.43}));
host.renderFrame(magneticInput);
const after=ctx.getImageData(0,0,host.canvas2d.width,host.canvas2d.height).data;
if(!before.some((v,i)=>v!==after[i]))errors.push("magnetic scene did not react to the pointer");
if(host.element.style.pointerEvents!=="none")errors.push("magnetic visual intercepted stage inputs");
window.dispatchEvent(new Event("pointerleave"));
host.dispose();
if (getActiveStageLoopCount() !== 0) errors.push("active loop leak");
// Exercise the actual shader compiler and render path using a small offscreen canvas.
const canvas = document.createElement("canvas");
canvas.width=320; canvas.height=180; canvas.style.cssText="width:320px;height:180px";
document.body.appendChild(canvas);
const gpu = new AfterglowWebGL2Engine(canvas, {preserveDrawingBuffer:true,adaptiveDpr:false,dprCap:1});
let shaders=0;
const gl=canvas.getContext("webgl2");
if(gpu.isReady&&gl){
  for(const status of gpu.getCompileStatuses())if(!status.ok)errors.push("shader "+status.name+": "+status.error);
  for(const mode of METAL_SHADER_MODES){
    gpu.setMode(mode.id);gpu.renderAt(2.5,mode.id,true);
    if(gl.getError()!==gl.NO_ERROR)errors.push("WebGL error for "+mode.name);
    else shaders++;
  }
} else errors.push("WebGL2 unavailable for shader smoke");
gpu.dispose();
(globalThis as any).__parityResult = {cases:cases.length, shaders, errors};
