// Browser-only integration fixture. The Tauri API is mocked, never a real player.
import { api } from "../src/api";
import { StudioApp } from "../src/ui/studio";
import { CinemaWindow, FloatingWindow, OverlayWindow, SettingsWindow } from "../src/ui/windows";
import { NEUTRAL_AUDIO_FRAME } from "../src/shaders/webgl2Engine";
import type { BootstrapState, LiveLyricsState, LivePlaybackState, LivePlaybackTick, PersistedState } from "../src/types";

const settings: PersistedState = {
  selectedStyle:"Ship", selectedEngine:"Kinetic", activeExperience:"Engines", selectedPlayer:"Automatic",
  fontName:"SF Pro Rounded", textScale:1, textColor:"#f4f4f1", accentColor:"#baf26b",
  secondaryColor:"#98a2b3", matchArtwork:false, overlayEnabled:false, keepAwake:false,
  displayIDs:[], pinnedStyles:[], perTrackOffsets:{},
};
const windows = {studioFullscreen:false,settingsOpen:false,floatingOpen:false,cinemaOpen:false,overlayEnabled:false,overlayCount:0,overlayLabels:[],overlayDisplayIds:[],lastOverlayStoleFocus:false};
const idle: LivePlaybackState = {seq:0,metadataSeq:0,monitoringEnabled:false,hasSession:false,snapshot:null,availableSessions:[],positionSecs:0,durationSecs:0,isPlaying:false,activeIdentity:null,offsetSecs:0,error:null};
const doc={title:"Sample fixture",artist:"QA",sourceName:"test",timing:"line" as const,lines:[{start:0,text:"A synthetic test",words:[]},{start:4,text:"A second fixture",words:[]}]};
const audioStatus={capturing:false,stateLabel:"Stopped",deviceId:null,deviceName:null,format:null,availableDevices:[],framesProcessed:0,framesPublished:0,publishedHz:0,error:null};
const catalog={styleGroups:["Classic"],styles:["Ship","Fisheye","Native Design Notifications"].map(id=>({id,group:"Classic",note:id})),engines:["Kinetic","Flow","Cinema","Motion 30","Presets","Minimal"],experiences:["Engines","Kinetic Pro","Notification Flow"],presets:[{id:"Word Slam",category:"Kinetic"},{id:"Liquid Morph",category:"Fluid"},{id:"Glitch Distortion",category:"Digital"}],motionSystems:[{id:"3D Perspective Typography",category:"Motion",usesGpuShader:false}],kineticPresets:["Blur Emergence"],kineticWeights:["Semibold"],themes:[{id:"Midnight",isDark:true},{id:"Light",isDark:false}],players:["Automatic","Spotify","Music"],overlayPlacements:["Bottom","Center","Top"],compositionModes:["Immersive"],artDirectionProfiles:["Auto"],motionMaterials:["Auto"],motionCameraModes:["Auto"],notificationBackgrounds:["Ambient Violet"],backgroundSources:["Original Image","Color Theme"],backgroundMotions:["Static","Subtle Movement"],backgroundPositions:["Center","Top","Bottom"]};
const samplePreview={playing:false,positionSecs:0};
const displays=[{id:"primary",name:"Synthetic primary display",isPrimary:true,physicalX:0,physicalY:0,physicalWidth:1920,physicalHeight:1080,scaleFactor:1,logicalWidth:1920,logicalHeight:1080},{id:"secondary",name:"Synthetic extra display",isPrimary:false,physicalX:1920,physicalY:0,physicalWidth:1920,physicalHeight:1080,scaleFactor:1,logicalWidth:1920,logicalHeight:1080}];
const bootstrap:BootstrapState={settings,catalog,sampleLyrics:doc,sampleLoopDurationSecs:36,preview:samplePreview,playback:{positionSecs:0,durationSecs:36,isPlaying:false,activeIdentity:null,source:"test"},livePlayback:idle,liveLyrics:{status:"idle",trackIdentity:null,document:null,instrumental:false,diagnostics:null,error:null},audioStatus,audio:NEUTRAL_AUDIO_FRAME,displays,capabilities:{os:"test",displayEnumeration:true,overlayWindowStyles:true,gsmtcMonitoring:true,wasapiCapture:true,credentialManager:true,keepAwake:true,toastNotifications:false,systemTray:true},windows,statusMessage:"Ready"};
const events:Record<string,Function>={};
const calls:string[]=[];
let stored={...settings};
let state={...idle};
let win={...windows};
let delay=0;
let fail=false;
let failSettings=false;
let failEditor=false;
const editorSaves:Array<{trackIdentity:string;title:string;artist:string;text:string}>=[];
let settingsSaves=0;
let credentials={musixmatchConfigured:false,ciderConfigured:false};
const wait=(ms:number)=>new Promise(resolve=>setTimeout(resolve,ms));
function emit(name:string,value:unknown){events[name]?.(value);}
function live(next:Partial<LivePlaybackState>){const seq=state.seq+1;state={...state,...next,seq,metadataSeq:seq};emit("PlaybackChanged",state);}
function tick(){const packet:LivePlaybackTick={seq:state.seq+1,metadataSeq:state.metadataSeq!,positionSecs:state.positionSecs+.1,durationSecs:state.durationSecs};if(state.isPlaying)state={...state,seq:packet.seq,positionSecs:packet.positionSecs};emit("PlaybackTick",packet);}
const snapshot={sourceAppId:"test",playerKind:"spotify" as const,playerLabel:"Spotify fixture",title:"Synthetic Track",artist:"QA",album:"",albumArtist:"",trackNumber:0,genres:[],playbackStatus:"Paused",isPlaying:false,playbackRate:1,positionSecs:7,durationSecs:30,timelineLastUpdatedUnixSecs:null,timelineStale:false,canPlay:true,canPause:true,canSeek:true,canNext:true,canPrevious:true,artworkDataUrl:null,sessionIdentity:"test-1"};
const mock=api as any;
for (const event of ["SettingsChanged","WindowsChanged","PreviewChanged","PlaybackChanged","PlaybackTick","LyricsChanged","AudioStatus","AudioChanged","CinemaCloseError","DisplayChanged"]) mock["on"+event]=async(cb:Function)=>{events[event]=cb;return()=>{};};
let playbackReads=0;
mock.getLivePlaybackState=async()=>{playbackReads++;return state;};
mock.subscribeRuntimeStream=async()=>{};
mock.subscribeAudioStream=async()=>{};
mock.saveSettings=async(next:PersistedState)=>{settingsSaves++;calls.push("save:"+next.selectedStyle+":"+next.selectedEngine);await wait(delay);if(failSettings)throw Error("synthetic settings refusal");stored=next;emit("SettingsChanged",stored);return stored;};
mock.resetSettings=async()=>{calls.push("reset");await wait(delay);stored={...settings};emit("SettingsChanged",stored);return stored;};
mock.getDisplays=async()=>displays;
mock.getCredentialStatus=async()=>credentials;
mock.setProviderCredential=async(account:string,_value:string)=>{calls.push("credential-save:"+account);credentials={...credentials,[account.startsWith("musixmatch")?"musixmatchConfigured":"ciderConfigured"]:true};return credentials;};
mock.deleteProviderCredential=async(account:string)=>{calls.push("credential-clear:"+account);credentials={...credentials,[account.startsWith("musixmatch")?"musixmatchConfigured":"ciderConfigured"]:false};return credentials;};
mock.closeSettingsWindow=async()=>{calls.push("settings-close");return win;};
mock.updatePreviewState=async(next:typeof samplePreview)=>{calls.push("preview:"+next.playing+":"+next.positionSecs.toFixed(1));emit("PreviewChanged",next);return next;};
mock.toggleSettingsWindow=async()=>{calls.push("settings");win={...win,settingsOpen:!win.settingsOpen};emit("WindowsChanged",win);return win;};
mock.toggleFloatingWindow=async()=>{calls.push("floating");win={...win,floatingOpen:!win.floatingOpen};emit("WindowsChanged",win);return win;};
mock.setStudioFullscreen=async(fullscreen:boolean)=>{calls.push("studio-fullscreen:"+fullscreen);win={...win,studioFullscreen:fullscreen};emit("WindowsChanged",win);return win;};
mock.toggleCinemaWindow=async()=>{calls.push("cinema");win={...win,cinemaOpen:!win.cinemaOpen};emit("WindowsChanged",win);return win;};
mock.playerPlayPause=async()=>{calls.push("toggle");if(delay)await wait(delay);if(fail)throw new Error("simulated player refusal");live({isPlaying:!state.isPlaying,snapshot:{...snapshot,playbackStatus:state.isPlaying?"Paused":"Playing",isPlaying:!state.isPlaying}});};
mock.playerPrevious=async()=>{calls.push("previous");};
mock.playerNext=async()=>{calls.push("next");};
mock.playerSeek=async(pos:number)=>{calls.push("seek:"+pos);live({positionSecs:pos});};
mock.validateLyricFolder=async(path:string)=>{
  calls.push("validate-folder:"+path);
  if(path!=="C:\\Fixture\\Lyrics"&&path!=="C:\\fixture\\lyrics")throw Error("synthetic folder validation refusal");
  return "C:\\fixture\\lyrics";
};
mock.saveEditedLyrics=async(trackIdentity:string,title:string,artist:string,text:string)=>{
  editorSaves.push({trackIdentity,title,artist,text});
  await wait(delay);
  if(failEditor)throw Error("synthetic editor write refusal");
  if(state.activeIdentity!==trackIdentity||!state.hasSession)throw Error("active track changed");
  if(!text.trim())throw Error("empty lyrics");
  const next:LiveLyricsState={status:"found",trackIdentity,document:{title,artist,sourceName:"User edited",timing:"line",lines:[{start:7,text:"Synthetic saved line",words:[]}]},instrumental:false,diagnostics:null,error:null};
  emit("LyricsChanged",next);return next;
};
mock.refreshPlayer=async()=>{calls.push("refresh");};
mock.togglePlayerMonitoring=async()=>{calls.push("monitor");live({monitoringEnabled:!state.monitoringEnabled});return state.monitoringEnabled;};
mock.cycleActiveVisual=async(delta:number)=>{calls.push("cycle:"+delta);stored={...stored,selectedStyle:delta>0?"Fisheye":"Ship"};emit("SettingsChanged",stored);return stored;};
mock.closeCinemaWindow=async()=>{calls.push("exit");return win;};
mock.closeFloatingWindow=async()=>{calls.push("floating-close");return win;};
const root=document.getElementById("app")!;
const mode=(globalThis as any).__fixtureView ?? new URLSearchParams(location.search).get("view");
const app=mode==="cinema"?new CinemaWindow(root,bootstrap):mode==="floating"?new FloatingWindow(root,bootstrap):mode==="overlay"?new OverlayWindow(root,bootstrap,null):mode==="settings"?new SettingsWindow(root,bootstrap):new StudioApp(root,bootstrap);
(globalThis as any).__controls={app,calls,get windows(){return win;},get settings(){return stored;},setDelay:(ms:number)=>{delay=ms;},preview:(playing:boolean,positionSecs:number)=>emit("PreviewChanged",{playing,positionSecs}),setFail:(value:boolean)=>{fail=value;},setFailSettings:(value:boolean)=>{failSettings=value;},setFailEditor:(value:boolean)=>{failEditor=value;},editorSaves,emitLyrics:(value:LiveLyricsState)=>emit("LyricsChanged",value),switchTrack:()=>live({activeIdentity:"test-2",snapshot:{...snapshot,sessionIdentity:"test-2",title:"Synthetic Track B"}}),get settingsSaves(){return settingsSaves;},live:()=>live({hasSession:true,monitoringEnabled:true,isPlaying:false,snapshot,activeIdentity:"test-1",positionSecs:7,durationSecs:30}),tick,emitPlaybackFull:(value:LivePlaybackState)=>emit("PlaybackChanged",value),emitPlaybackTick:(value:LivePlaybackTick)=>emit("PlaybackTick",value),get playbackReads(){return playbackReads;},noSeek:()=>live({snapshot:{...snapshot,canSeek:false,canNext:false,canPrevious:false}}),error:()=>live({error:"Player denied the command"}),audioEvent:()=>emit("AudioStatus",{...audioStatus}),emitSettings:()=>emit("SettingsChanged",stored)};
