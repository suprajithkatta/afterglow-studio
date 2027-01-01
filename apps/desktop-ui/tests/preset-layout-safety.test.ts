import test from "node:test";
import assert from "node:assert/strict";
import {fitFontSize,measuredRows} from "../src/renderers/math";
import {PRESET_DESCRIPTORS,renderPresetScene} from "../src/renderers/presets";
import {buildRenderLines,type RenderStageData} from "../src/renderers/types";
import {NEUTRAL_AUDIO_FRAME} from "../src/shaders/webgl2Engine";
import type {LyricDocument,PersistedState} from "../src/types";

const words=Array.from({length:60},(_,i)=>({text:"word"+i,start:i*.12,end:(i+1)*.12}));
test("invalid preset size and layout settings cannot loop or emit a non-finite size",()=>{
  for(const bad of [Infinity,-Infinity,NaN,Number.MAX_VALUE,-1]){
    const result=fitFontSize(bad,words,bad,bad,bad,bad);
    assert.ok(Number.isFinite(result)&&result>=16&&result<=512);
  }
  const rows=measuredRows(words,800,32);
  assert.equal(rows,measuredRows(words,800,32),"same immutable layout reused");
  assert.deepEqual(rows.flat(),words,"no words dropped by bounded layout");
  assert.notEqual(rows,measuredRows(words,400,32),"width change invalidates layout");
});
test("long lyric lines remain complete and finite across all preset renderers",()=>{
 const doc:LyricDocument={title:"Synthetic",artist:"Fixture",sourceName:"test",timing:"word",lines:[{start:0,text:words.map(w=>w.text).join(" "),words}]};
 const lines=buildRenderLines(doc),line=lines[0];
 const settings={selectedStyle:"Ship",selectedEngine:"Presets",activeExperience:"Engines",selectedPlayer:"Automatic",fontName:"SF Pro Rounded",textScale:Infinity,textColor:"#f4f4f1",accentColor:"#baf26b",secondaryColor:"#98a2b3",matchArtwork:false,overlayEnabled:false,keepAwake:false,displayIDs:[],pinnedStyles:[],perTrackOffsets:{}} satisfies PersistedState;
 const frame:RenderStageData={lines,currentLineIndex:0,currentLine:line,activeMoment:null,position:2,clock:2,size:{width:1280,height:720},fontSize:64,textScale:Infinity,fontName:settings.fontName,textColor:settings.textColor,accentColor:settings.accentColor,secondaryColor:settings.secondaryColor,backgroundColor:"#101012",isSample:false,isPlain:false,sourceLabel:"TEST",trackTitle:doc.title,trackArtist:doc.artist,artworkDataUrl:null,progress:.28,isPlaying:true,audio:NEUTRAL_AUDIO_FRAME,beatPulse:.4,fullscreen:true,compact:false,transparentBackground:false,settings,meta:{index:0,section:"Standard",intensity:0.5,hasExplicitTag:false,wordDensity:2,isRepeated:false},hasConfidentSections:false};
 for(const preset of Object.keys(PRESET_DESCRIPTORS)){
   const scene=renderPresetScene(preset,frame);
   assert.doesNotMatch(scene.html,/NaN|Infinity/,preset);
   assert.match(scene.html,/word59/i,preset+" retains final word");
 }
});
