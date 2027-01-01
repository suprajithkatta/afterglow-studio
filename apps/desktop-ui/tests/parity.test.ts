import "./privacy.test";
import "./artwork-theme.test";
import "./artwork-palette.test";
import test from "node:test";
import assert from "node:assert/strict";
import { selectLyricPresentation, timedLineIndex } from "../src/renderers/lyricPresentation";
import { buildRenderLines, findActiveLineIndex, findActiveMoment } from "../src/renderers/types";
import { resolveSpecialLyricScene, resolveStageShaderTarget } from "../src/renderers/stageHost";
import type { LivePlaybackState, LiveLyricsState, LyricDocument } from "../src/types";
import type { StageFrameInput } from "../src/renderers/stageHost";
import type { RenderStageData } from "../src/renderers/types";

const sample: LyricDocument = { title: "Preview", artist: "QA", sourceName: "sample", timing: "line", lines: [{ start: 0, text: "preview only", words: [] }] };
const current: LyricDocument = { title: "Live", artist: "QA", sourceName: "fixture", timing: "line", lines: [{ start: 5, text: "long x", words: [] }, { start: 25, text: "second", words: [] }] };
const live = { hasSession: true, activeIdentity: "track-B", snapshot: { sessionIdentity: "track-B" } } as LivePlaybackState;
const state = (status: LiveLyricsState["status"], document: LyricDocument | null = null, trackIdentity: string | null = "track-B") =>
  ({ status, document, trackIdentity, instrumental: status === "instrumental", diagnostics: null, error: null });
test("idle uses the preview, never a stale live lyric", () => {
  assert.equal(selectLyricPresentation({ ...live, hasSession: false, snapshot: null }, state("found", current), sample).document, sample);
});
for (const status of ["loading", "not_found", "instrumental", "error", "idle"] as const) {
  test(`live ${status} does not substitute sample lyrics`, () => {
    const selected = selectLyricPresentation(live, state(status), sample);
    assert.equal(selected.mode, "unavailable");
    assert.deepEqual(selected.document.lines, []);
    assert.ok(selected.message);
  });
}
test("track changes reject late results from the previous song", () => {
  assert.equal(selectLyricPresentation(live, state("found", current, "track-A"), sample).mode, "unavailable");
  assert.equal(selectLyricPresentation(live, state("found", current), sample).document, current);
});
test("empty found documents are never treated as timed lyrics", () => {
  assert.equal(selectLyricPresentation(live, state("found", { ...current, lines: [] }), sample).mode, "unavailable");
});
test("plain text remains unsynchronized and contains every line", () => {
  const plain = { ...current, timing: "plain" as const };
  const selected = selectLyricPresentation(live, state("found", plain), sample);
  assert.equal(selected.mode, "plain");
  assert.equal(selected.document, plain);
  assert.match(selected.message, /No timestamps/i);
});
test("timeline does not activate a line before its start, and handles seeks", () => {
  assert.equal(timedLineIndex(current.lines, 4.99), null);
  assert.equal(timedLineIndex(current.lines, 5), 0);
  assert.equal(timedLineIndex(current.lines, 24.99), 0);
  assert.equal(timedLineIndex(current.lines, 25), 1);
  assert.equal(timedLineIndex([], 99), null);
});
test("matches Swift render timing for line-synced lyrics and long instrumental gaps", () => {
  const lines = buildRenderLines(current, 180);
  assert.equal(lines[0].end, 12.5);
  assert.equal(lines[1].end, 29.5);
  assert.equal(lines[0].words[0].end, 11);
  assert.equal(lines[0].isWordSynced, false);
  assert.equal(findActiveLineIndex(lines, 4.8, false), null);
  assert.equal(findActiveLineIndex(lines, 4.96, false), 0);
  assert.equal(findActiveMoment(lines, 0, 13.5, false)?.fadeOut, 1);
  assert.equal(findActiveMoment(lines, 0, 10, true), null);
});
test("word-synced moments end on the actual final word, not the next lyric line", () => {
  const document: LyricDocument = { ...current, timing: "word", lines: [{ start: 5, text: "a b", words: [{ text: "a", start: 5.2, end: 5.6 }, { text: "b", start: 5.7, end: 6.1 }] }, current.lines[1]] };
  const lines = buildRenderLines(document);
  assert.equal(lines[0].start, 5.2);
  assert.equal(lines[0].end, 6.1);
  assert.equal(lines[0].isWordSynced, true);
  assert.equal(findActiveMoment(lines, 0, 5.1, false), null);
  assert.equal(findActiveMoment(lines, 0, 5.9, false)?.end, 6.1);
  assert.equal(findActiveMoment(lines, 0, 7, false)?.fadeOut, 1);
});
test("unavailable and plain modes bypass timed engines and escape lyric text", () => {
  const plain: LyricDocument = { ...current, timing: "plain", lines: [{ start: 0, text: "<b>fixture</b>", words: [] }, ...current.lines] };
  const input = { isSample: false, presentationMode: "plain", document: plain } as StageFrameInput;
  const data = { fullscreen: false, compact: false, textScale: 1, transparentBackground: false, textColor: "#fff", accentColor: "#0f0", secondaryColor: "#aaa", fontName: "SF Pro Rounded", trackTitle: "Live", trackArtist: "QA" } as RenderStageData;
  const view = resolveSpecialLyricScene(input, data);
  assert.match(view?.html ?? "", /&lt;b&gt;fixture&lt;\/b&gt;/);
  assert.match(view?.html ?? "", /overflow-y:auto/);
  assert.match(view?.html ?? "", /second/);
  assert.equal(view?.shaderModeId, null);
  assert.match(resolveSpecialLyricScene({ ...input, presentationMode: "unavailable" }, data)?.html ?? "", /Lyrics unavailable/);
  assert.equal(resolveSpecialLyricScene({ ...input, isSample: true }, data), null);
});

import { analyzeMusicStructure, beatPulseAt, chooseAutomaticPreset } from "../src/renderers/musicStructure";
import { classifyMotionCue, decideMotion, inferMotionProfile } from "../src/renderers/motionDirector";
import { artworkAppearance } from "../src/renderers/artworkBackground";

const structuredDoc:LyricDocument={...current,timing:"line",lines:[
  {start:0,text:"[Intro] test fixture",words:[]},
  {start:4,text:"[Verse] arbitrary text",words:[]},
  {start:8,text:"[Chorus] test chorus",words:[]},
  {start:12,text:"another fixture line",words:[]},
  {start:16,text:"[Outro] final fixture",words:[]},
]};
test("flat lyrics never fabricate confident chorus sections",()=>{
  const flat=analyzeMusicStructure({...current,lines:[{start:0,text:"one",words:[]},{start:4,text:"one",words:[]},{start:8,text:"one",words:[]}]});
  assert.equal(flat.hasConfidentSections,false);
  assert.ok(flat.lines.every(l=>l.section==="Standard"));
});
test("Swift section tags persist until the next explicit section",()=>{
  const a=analyzeMusicStructure(structuredDoc);
  assert.equal(a.hasConfidentSections,true);
  assert.deepEqual(a.lines.map(l=>l.section),["Intro","Verse","Chorus","Chorus","Outro"]);
  assert.equal(a.lines[3].hasExplicitTag,false);
  assert.equal(analyzeMusicStructure({...structuredDoc,timing:"plain"}).hasConfidentSections,false);
});
test("repeated substantial lines provide chorus evidence without short-token false positives",()=>{
  const phrase="a synthetic repeated phrase";
  const a=analyzeMusicStructure({...current,lines:Array.from({length:8},(_,i)=>({start:i*4,text:[1,3,5].includes(i)?phrase:"fixture "+i,words:[]}))});
  assert.equal(a.hasConfidentSections,true);
  assert.equal(a.lines[3].section,"Chorus");
});
test("automatic preset matches confidence and manual selection",()=>{
  const meta=analyzeMusicStructure(structuredDoc).lines[4];
  assert.equal(chooseAutomaticPreset(meta,"fixture","Word Slam",true,true),"Cinematic Zoom");
  assert.equal(chooseAutomaticPreset(meta,"fixture","Word Slam",false,true),"Word Slam");
  assert.equal(chooseAutomaticPreset(meta,"fixture","Word Slam",true,false),"Word Slam");
  const chorus=analyzeMusicStructure(structuredDoc).lines[2];
  const p=chooseAutomaticPreset(chorus,"fixture","Word Slam",true,true);
  assert.equal(p,chooseAutomaticPreset(chorus,"fixture","Word Slam",true,true));
  assert.ok(["Word Slam","Radial Burst","Particle Formation","Elastic Pop","Kinetic Stack"].includes(p));
  assert.equal(beatPulseAt(1,0.5,false),0);
  assert.equal(beatPulseAt(1,0.5,true),1);
});
test("semantic routing honors phrase priority and negation",()=>{
  assert.deepEqual(classifyMotionCue("falling in love"),{cue:"love",negated:false});
  assert.deepEqual(classifyMotionCue("don't fall in love"),{cue:"love",negated:true});
  assert.equal(inferMotionProfile("Alternative Rock"),"Rock");
  assert.equal(inferMotionProfile(undefined),"Indie");
});
test("Motion 30 auto routing respects manual selection, semantic cues, and section confidence",()=>{
  const lines=buildRenderLines({...current,lines:[{start:0,text:"A fire fixture",words:[]}]});
  const data={currentLine:lines[0],lines,isPlain:false,meta:{index:0,section:"Standard",intensity:0.55,hasExplicitTag:false,wordDensity:1,isRepeated:false},audio:{rms:0,isLiveSignal:false,isSilent:true},hasConfidentSections:false,settings:{selectedMotionSystem:"Swiss Grid Typography",autoMotionDirector:true,semanticMotionEnabled:true}} as RenderStageData;
  assert.equal(decideMotion(data).system,"Volumetric Light Sweep");
  assert.equal(decideMotion({...data,settings:{...data.settings,autoMotionDirector:false}}).system,"Swiss Grid Typography");
  const noCue={...data,settings:{...data.settings,semanticMotionEnabled:false}};
  assert.equal(decideMotion(noCue).system,"Swiss Grid Typography");
  assert.equal(decideMotion({...noCue,hasConfidentSections:true,meta:{...data.meta,section:"Chorus"},trackGenre:"rock"}).system,"Shatter Typography");
});
test("artwork controls preserve geometry and clamp to Swift bounds",()=>{
  const staticArt=artworkAppearance({...({} as RenderStageData["settings"]),backgroundMotionMode:"Static",backgroundBlur:80,backgroundDarkness:1,backgroundOpacity:0,backgroundPosition:"Top"},100,1,900,500);
  assert.equal(staticArt.blur,40);assert.equal(staticArt.darkness,0.9);assert.equal(staticArt.opacity,0.05);
  assert.equal(staticArt.position,"center top");assert.equal(staticArt.driftX,0);assert.equal(staticArt.driftY,0);
  assert.equal(artworkAppearance({...({} as RenderStageData["settings"]),backgroundSourceMode:"Color Theme"},0,0,900,500).imageMode,false);
});

import { PreviewClock } from "../src/renderers/previewClock";
test("preview clock advances, wraps at the loop end and pauses on its shared anchor",()=>{
  const clock=new PreviewClock({playing:true,positionSecs:35},36,1000);
  assert.equal(clock.position(3000),1);
  clock.set({playing:false,positionSecs:1},3000);
  assert.equal(clock.position(10000),1);
  clock.set({playing:true,positionSecs:5},10000);
  assert.equal(clock.position(10500),5.5);
});

import { magneticCue, repelParticle } from "../src/renderers/magneticParticles";
test("magnetic word animation follows exact word boundaries and never invents word timing",()=>{
  const line=buildRenderLines({...current,timing:"word",lines:[{start:5,text:"Alpha Beta",words:[{text:"Alpha",start:5,end:6},{text:"Beta",start:6.3,end:7.3}]}]})[0];
  assert.equal(magneticCue(line,4.9,false),null);
  assert.equal(magneticCue(line,5.5,false)?.text,"Alpha");
  assert.equal(magneticCue(line,6.1,false),null);
  assert.equal(magneticCue(line,6.5,false)?.text,"Beta");
  const lineTimed=buildRenderLines(current)[0];
  assert.equal(magneticCue(lineTimed,6,false)?.text,lineTimed.text);
  assert.equal(magneticCue(lineTimed,6,true),null);
});
test("magnetic pointer force displaces only nearby particles",()=>{
  assert.deepEqual(repelParticle({x:100,y:100},null,50),{x:100,y:100});
  assert.deepEqual(repelParticle({x:100,y:100},{x:0,y:0},50),{x:100,y:100});
  const moved=repelParticle({x:20,y:0},{x:0,y:0},50);
  assert.ok(moved.x>20 && moved.x<50);assert.equal(moved.y,0);
  assert.ok(Number.isFinite(repelParticle({x:0,y:0},{x:0,y:0},50).x));
});

import { magneticWordStrength } from "../src/renderers/magneticParticles";
import { kineticStackProgress } from "../src/renderers/styles";
test("magnetic lyrics form a persistent phrase at exact word boundaries",()=>{
  const doc:LyricDocument={...current,timing:"word",lines:[{start:5,text:"Alpha Beta",words:[{text:"Alpha",start:5,end:6},{text:"Beta",start:6.3,end:7.3}]}]};
  const [line]=buildRenderLines(doc);
  assert.equal(magneticWordStrength(line,0,4.99,false),0);
  assert.equal(magneticWordStrength(line,1,6.29,false),0);
  assert.equal(magneticWordStrength(line,0,6.55,false),1);
  assert.equal(magneticWordStrength(line,1,6.6,false),1);
  assert.equal(magneticWordStrength(line,0,9,false),0);
  assert.equal(magneticWordStrength(line,1,9,true),1);
  const [lineTimed]=buildRenderLines({...doc,timing:"line"});
  assert.equal(magneticWordStrength(lineTimed,0,5.3,false),magneticWordStrength(lineTimed,1,5.3,false));
});
test("fisheye focal plane transitions continuously without early word highlighting",()=>{
  const doc:LyricDocument={...current,timing:"word",lines:[{start:5,text:"Alpha Beta Gamma",words:[{text:"Alpha",start:5,end:6},{text:"Beta",start:6.2,end:7.2},{text:"Gamma",start:7.3,end:8.3}]}]};
  const [line]=buildRenderLines(doc);
  assert.deepEqual(kineticStackProgress(line,5.99,false).index,0);
  assert.equal(kineticStackProgress(line,6.2,false).center,0);
  const midway=kineticStackProgress(line,6.3,false);
  assert.equal(midway.index,1);
  assert.ok(midway.center>0&&midway.center<1);
  assert.equal(kineticStackProgress(line,6.6,false).center,1);
});

test("Cinema default is CPU-first while explicit GPU modes and Studio routing are preserved", () => {
  const scene = { html: "", transitionKey: "classic" };
  assert.equal(resolveStageShaderTarget(null, scene, undefined, false, true), null);
  assert.equal(resolveStageShaderTarget(null, scene, undefined, false, false), 0);
  assert.equal(resolveStageShaderTarget(null, scene, undefined, true, false), null);
  assert.equal(resolveStageShaderTarget(null, { ...scene, shaderModeId: 7 }, undefined, false, true), 7);
  assert.equal(resolveStageShaderTarget(null, scene, 2, false, true), 2);
  assert.equal(resolveStageShaderTarget(null, { ...scene, shaderModeId: 7 }, 2, false, true), 2);
  assert.equal(resolveStageShaderTarget(null, { ...scene, shaderModeId: 7 }, null, false, true), null);
  assert.equal(resolveStageShaderTarget({ ...scene, shaderModeId: null }, scene, 2, false, true), null);
});

import { referenceStylePalette, referenceStyleColors, referenceGradient } from "../src/renderers/referencePalette";
import { ALL_STYLE_IDS } from "../src/renderers/styles";
import type { PersistedState } from "../src/types";

test("all 19 classic styles have a distinct textured reference color family", () => {
  const colors = ALL_STYLE_IDS.map(selectedStyle =>
    referenceStylePalette({ selectedStyle, selectedEngine: "Kinetic", activeExperience: "Engines" } as PersistedState));
  assert.ok(colors.every(Boolean));
  assert.equal(new Set(colors.map(p => referenceGradient(p!))).size, ALL_STYLE_IDS.length);
  assert.equal(referenceStylePalette({ selectedEngine: "Flow" } as PersistedState), null);
});

test("reference styles replace the stock lime accent without discarding custom typography colors", () => {
  const settings = {selectedStyle:"Ship", selectedEngine:"Kinetic", accentColor:"#baf26b", secondaryColor:"#98a2b3",textColor:"#f4f4f1"} as PersistedState;
  assert.equal(referenceStyleColors(settings).accentColor,"#f4f4f1");
  assert.equal(referenceStyleColors({...settings,accentColor:"#ff8644",textColor:"#ffeecc",secondaryColor:"#99aadd"}).accentColor,"#ff8644");
  assert.equal(referenceStyleColors({...settings,textColor:"#ffeecc"}).textColor,"#ffeecc");
  assert.equal(referenceStyleColors({...settings,selectedEngine:"Flow"}).accentColor,"#baf26b");
});

import "./playback-frame-clock.test";
import "./playback-events.test";

import "./graph-timing.test";

import "./preset-layout-safety.test";
import "./constellation-timing.test";
