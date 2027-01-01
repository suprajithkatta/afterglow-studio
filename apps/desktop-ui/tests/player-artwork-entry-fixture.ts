// Actual frontend entrypoint with a synthetic native IPC host; no real player,
// artwork download, user files, or native WebView invocation.
import { NEUTRAL_AUDIO_FRAME } from "../src/shaders/webgl2Engine";
import type { BootstrapState, LivePlaybackState, LivePlaybackTick, LiveLyricsState, PersistedState, UpdateStatus } from "../src/types";
const settings: PersistedState = {
  selectedStyle:"Ship", selectedEngine:"Kinetic", activeExperience:"Engines", selectedPlayer:"Automatic",
  fontName:"SF Pro Rounded", textScale:1, textColor:"#f4f4f1", accentColor:"#baf26b",
  secondaryColor:"#98a2b3", matchArtwork:false, overlayEnabled:false, keepAwake:false,
  displayIDs:[], pinnedStyles:[], perTrackOffsets:{},
 selectedPreset:'Word Slam', appTheme:'Midnight', selectedMotionSystem:'3D Perspective Typography',autoDirectorEnabled:true,autoMotionDirector:true,semanticMotionEnabled:true,filmGrainEnabled:true,ambientParticlesEnabled:false,overlayAlwaysOnTop:true,overlayOpacity:1,overlayPlacement:'Bottom',
 kineticTypography:{activePreset:'Blur Emergence',fontFamily:'SF Pro Rounded',fontSizeScale:1,fontWeight:'Bold',letterSpacing:0,wordSpacing:.28,animationSpeed:1,blurIntensity:1,glowIntensity:.75,animationDuration:.48,backgroundOpacity:1,wordHighlightEnabled:true,audioReactivity:.85},
 notificationFlow:{cardWidthScale:.72,cardHeightScale:1,cornerRadius:28,cardSpacing:22,visibleCards:3,glassTransparency:.2,backgroundBlur:18,borderIntensity:.52,glowIntensity:.65,animationSpeed:1,typographyScale:1,fontFamily:'SF Pro Rounded',backgroundStyle:'Ambient Violet',audioReactivity:.75},
};
const windows = {studioFullscreen:false,settingsOpen:false,floatingOpen:false,cinemaOpen:false,overlayEnabled:false,overlayCount:0,overlayLabels:[],overlayDisplayIds:[],lastOverlayStoleFocus:false};
const idle: LivePlaybackState = {seq:0,metadataSeq:0,monitoringEnabled:false,hasSession:false,snapshot:null,availableSessions:[],positionSecs:0,durationSecs:0,isPlaying:false,activeIdentity:null,offsetSecs:0,error:null};
const doc={title:"Sample fixture",artist:"QA",sourceName:"test",timing:"line" as const,lines:[{start:0,text:"A synthetic test",words:[]},{start:4,text:"A second fixture",words:[]}]};
const editorDoc={title:"Synthetic Track",artist:"QA",sourceName:"fixture",timing:"word" as const,lines:[{start:0,text:"A synthetic test",words:[{text:"A",start:0,end:.25},{text:"synthetic",start:.25,end:.9},{text:"test",start:.9,end:1.4}]},{start:4,text:"A second fixture",words:[{text:"A",start:4,end:4.3},{text:"second",start:4.3,end:5},{text:"fixture",start:5,end:5.7}]}]};
const audioStatus={capturing:false,stateLabel:"Stopped",deviceId:null,deviceName:null,format:null,availableDevices:[{id:'device-a',name:'Mock headphones',isDefault:true},{id:'device-b',name:'Mock output',isDefault:false}],framesProcessed:0,framesPublished:0,publishedHz:0,error:null};
const catalog={"styleGroups":["Kinetic type","Motion scenes","Magnetic","Native scenes"],"styles":[{"id":"Ship","group":"Kinetic type","note":"Ship"},{"id":"Fisheye","group":"Kinetic type","note":"Fisheye"},{"id":"Visual","group":"Kinetic type","note":"Visual"},{"id":"Fisheye Visual","group":"Kinetic type","note":"Fisheye Visual"},{"id":"Wall","group":"Kinetic type","note":"Wall"},{"id":"Butter","group":"Kinetic type","note":"Butter"},{"id":"Slot Machine","group":"Kinetic type","note":"Slot Machine"},{"id":"Silk","group":"Kinetic type","note":"Silk"},{"id":"Codestyle","group":"Motion scenes","note":"Codestyle"},{"id":"Codestyle Visual","group":"Motion scenes","note":"Codestyle Visual"},{"id":"Branches","group":"Motion scenes","note":"Branches"},{"id":"Web","group":"Motion scenes","note":"Web"},{"id":"Constellation","group":"Motion scenes","note":"Constellation"},{"id":"Record","group":"Magnetic","note":"Record"},{"id":"Magnetic Rose","group":"Magnetic","note":"Magnetic Rose"},{"id":"Native Design","group":"Native scenes","note":"Native Design"},{"id":"Native Design Money","group":"Native scenes","note":"Native Design Money"},{"id":"Native Design Map","group":"Native scenes","note":"Native Design Map"},{"id":"Native Design Notifications","group":"Native scenes","note":"Native Design Notifications"}],"engines":["Motion 30","Presets","Kinetic","Flow","Cinema","Float","Pulse","Minimal"],"experiences":["Engines","Kinetic Pro","Notification Flow"],"presets":[{"id":"Word Slam","category":"Fixture"},{"id":"Elastic Pop","category":"Fixture"},{"id":"Letter Cascade","category":"Fixture"},{"id":"3D Flip","category":"Fixture"},{"id":"Kinetic Stack","category":"Fixture"},{"id":"Gravity Drop","category":"Fixture"},{"id":"Cinematic Zoom","category":"Fixture"},{"id":"Blur Reveal","category":"Fixture"},{"id":"Depth Parallax","category":"Fixture"},{"id":"Spotlight Reveal","category":"Fixture"},{"id":"Vertical Shutter","category":"Fixture"},{"id":"Particle Formation","category":"Fixture"},{"id":"Liquid Morph","category":"Fixture"},{"id":"Glitch Distortion","category":"Fixture"},{"id":"Neon Flicker","category":"Fixture"},{"id":"Smoke & Embers","category":"Fixture"},{"id":"Scramble Decode","category":"Fixture"},{"id":"Wave Typography","category":"Fixture"},{"id":"Radial Burst","category":"Fixture"},{"id":"Typewriter Reveal","category":"Fixture"},{"id":"Letter Squeeze","category":"Fixture"},{"id":"Echo Trail","category":"Fixture"}],"motionSystems":[{"id":"Liquid Typography","category":"Fixture","usesGpuShader":false},{"id":"Elastic Typography","category":"Fixture","usesGpuShader":false},{"id":"Typography Morph","category":"Fixture","usesGpuShader":false},{"id":"3D Perspective Typography","category":"Fixture","usesGpuShader":false},{"id":"Wave Typography","category":"Fixture","usesGpuShader":false},{"id":"Cinematic Reveal","category":"Fixture","usesGpuShader":false},{"id":"Shutter Typography","category":"Fixture","usesGpuShader":false},{"id":"Depth Explosion","category":"Fixture","usesGpuShader":false},{"id":"Volumetric Light Sweep","category":"Fixture","usesGpuShader":false},{"id":"Film Grain Typography","category":"Fixture","usesGpuShader":false},{"id":"Shatter Typography","category":"Fixture","usesGpuShader":false},{"id":"Digital Glitch","category":"Fixture","usesGpuShader":false},{"id":"Particle Dissolve","category":"Fixture","usesGpuShader":false},{"id":"Pixel Sorting","category":"Fixture","usesGpuShader":false},{"id":"Typography Explosion","category":"Fixture","usesGpuShader":false},{"id":"Particle Constellation","category":"Fixture","usesGpuShader":false},{"id":"Fluid Simulation","category":"Fixture","usesGpuShader":false},{"id":"Procedural Geometry Tunnel","category":"Fixture","usesGpuShader":false},{"id":"Recursive Typography","category":"Fixture","usesGpuShader":false},{"id":"3D Waveform Architecture","category":"Fixture","usesGpuShader":false},{"id":"Swiss Grid Typography","category":"Fixture","usesGpuShader":false},{"id":"Brutalist Typography","category":"Fixture","usesGpuShader":false},{"id":"Split-Screen Typography","category":"Fixture","usesGpuShader":false},{"id":"Typography Collage","category":"Fixture","usesGpuShader":false},{"id":"Newspaper Motion","category":"Fixture","usesGpuShader":false},{"id":"Anamorphic Typography","category":"Fixture","usesGpuShader":false},{"id":"Slit-Scan Typography","category":"Fixture","usesGpuShader":false},{"id":"Holographic Typography","category":"Fixture","usesGpuShader":false},{"id":"Infinite Typography","category":"Fixture","usesGpuShader":false},{"id":"Liquid Chrome","category":"Fixture","usesGpuShader":false}],"kineticPresets":["Cinematic Reveal","Blur Emergence","Kinetic Flow","Word Explosion","Liquid Typography","Elastic Letters","Neon Pulse","Typewriter Pro","Floating Words","Particle Typography","Wave Typography","Glitch Reveal","Magnetic Words","Rotating Characters","Depth Typography","Smoke Reveal","Light Sweep","Chromatic Motion","Frequency Typography","Dynamic Chorus"],"kineticWeights":["Regular","Medium","Semibold","Bold","Heavy","Black"],"themes":[{"id":"Warm Paper","isDark":false},{"id":"Midnight","isDark":true},{"id":"Slate Studio","isDark":true},{"id":"Nordic Mist","isDark":false},{"id":"Sunset Ember","isDark":true},{"id":"Match Artwork","isDark":true}],"players":["Automatic","Music","Spotify"],"overlayPlacements":["Top","Center","Bottom"],"compositionModes":["Immersive","Spatial","Editorial","Atmospheric","Experimental"],"artDirectionProfiles":["Auto","Rock","Romantic","Electronic","Hip-Hop","Classical","Ambient","Metal","Indie"],"motionMaterials":["Auto","Liquid Glass","Chrome","Holographic","Metallic","Matte","Neon","Frosted Glass","Iridescent","Emissive"],"motionCameraModes":["Auto","Locked","Slow Drift","Dolly In","3D Orbit","Tracking","Handheld"],"notificationBackgrounds":["Ambient Violet","Artwork Glow","Original Artwork"],"backgroundSources":["Original Image","Color Theme"],"backgroundMotions":["Static","Subtle Movement"],"backgroundPositions":["Center","Top","Bottom"]};
const samplePreview={playing:false,positionSecs:0};
const bootstrap:BootstrapState={settings,catalog,sampleLyrics:doc,sampleLoopDurationSecs:36,preview:samplePreview,playback:{positionSecs:0,durationSecs:36,isPlaying:false,activeIdentity:null,source:"test"},livePlayback:idle,liveLyrics:{status:"idle",trackIdentity:null,document:null,instrumental:false,diagnostics:null,error:null},audioStatus,audio:NEUTRAL_AUDIO_FRAME,displays:[{id:'display-a',name:'Synthetic primary',physicalWidth:1920,physicalHeight:1080,scaleFactor:1,isPrimary:true},{id:'display-b',name:'Synthetic second',physicalWidth:1280,physicalHeight:720,scaleFactor:1,isPrimary:false}],capabilities:{os:"test",displayEnumeration:true,overlayWindowStyles:true,gsmtcMonitoring:true,wasapiCapture:true,credentialManager:true,keepAwake:true,toastNotifications:false,systemTray:true},windows,statusMessage:"Ready"};

const snapshot={sourceAppId:"test",playerKind:"spotify" as const,playerLabel:"Spotify fixture",title:"Synthetic Track",artist:"QA",album:"",albumArtist:"",trackNumber:0,genres:[],playbackStatus:"Paused",isPlaying:false,playbackRate:1,positionSecs:7,durationSecs:30,timelineLastUpdatedUnixSecs:null,timelineStale:false,canPlay:true,canPause:true,canSeek:true,canNext:true,canPrevious:true,artworkDataUrl:null,sessionIdentity:"test-1"};

type Scenario = "waiting" | "connected" | "disabled" | "subscribe-race" | "monitor-race";
const options = ((globalThis as any).__entryFixtureOptions ?? {}) as {
  scenario?: Scenario;
  player?: string;
  theme?: string;
  matchArtwork?: boolean;
  backgroundSourceMode?: PersistedState["backgroundSourceMode"];
  paletteDefault?: boolean;
  privacyProbe?: boolean;
  bootFailure?: boolean;
  updateDisabledReason?: UpdateStatus["disabledReason"];
};
let stored: PersistedState = { ...settings,
  selectedPlayer: options.player ?? "Automatic",
  appTheme: options.theme ?? "Midnight",
  matchArtwork: options.matchArtwork ?? false,
  backgroundSourceMode: options.backgroundSourceMode ?? "Original Image",
};
const scenario = options.scenario ?? "waiting";
let monitorIntent = scenario !== "disabled";
let state: LivePlaybackState = {...idle,seq:1,metadataSeq:1,monitoringEnabled:monitorIntent&&scenario!=="monitor-race"};
let lyrics: LiveLyricsState = {...bootstrap.liveLyrics};
let nativeWindows = {...windows};
const commands: string[] = [];
const callbacks=new Map<number,(payload:any)=>void>();
const eventIds=new Map<number,{event:string,handler:number}>();
let nextCallback=0,nextEvent=0;
const clone=<T>(value:T):T=>structuredClone(value);
function emit(name:string,payload:unknown){
  for(const [id,event] of eventIds){
    if(event.event===name)callbacks.get(event.handler)?.({event:name,id,payload:clone(payload)});
  }
}
// Synthetic native updater state; no update network, signing keys, package
// bytes or actual installer execution exist in this browser fixture.
let update: UpdateStatus = {
  revision: 1, currentVersion: "0.2.0", version: null,
  phase: options.updateDisabledReason ? "disabled" : "idle",
  receivedBytes: 0, totalBytes: null, periodicChecks: false,
  disabledReason: options.updateDisabledReason ?? null, errorCategory: null,
};
let completeCheck: ((status:UpdateStatus)=>void)|null = null;
let completeDownload: ((status:UpdateStatus)=>void)|null = null;
let confirmInstall = false;
let rejectUpdate = false;
const updaterArgs: Array<{command:string;keys:string[]}> = [];
function publishUpdate(patch: Partial<UpdateStatus>): UpdateStatus {
  update = {...update, ...patch, revision: update.revision + 1};
  emit("afterglow://update-status", update);
  return clone(update);
}
const full=(patch:Partial<LivePlaybackState>,notify=true)=>{
  const seq=state.seq+1;state={...state,...patch,seq,metadataSeq:seq};
  if(notify)emit("afterglow://playback-changed",state);
};
function art(color:string):string {
  const c=document.createElement("canvas");c.width=c.height=32;
  const ctx=c.getContext("2d")!;ctx.fillStyle=color;ctx.fillRect(0,0,32,32);
  return c.toDataURL("image/png");
}
const images={red:art("#b32e37"),blue:art("#2863bf"),green:art("#248a54"),invalid:"data:image/png;base64,not-an-image",none:null};
type Art=keyof typeof images;
const heldBySource=new Set<string>(),heldLoads=new Map<string,Array<()=>void>>();
const paletteDecodes=new Map<string,number>();
// Hold only synthetic Image-constructor decode callbacks, not DOM artwork
// elements. This deterministically makes an older palette finish after a newer.
const NativeImage=window.Image;
window.Image=function(width?:number,height?:number){
  const image=new NativeImage(width,height);
  let loadHandler:((event:Event)=>void)|null=null;
  Object.defineProperty(image,"onload",{configurable:true,get:()=>loadHandler,set(fn){loadHandler=fn;}});
  image.addEventListener("load",event=>{
    const source=image.src;
    paletteDecodes.set(source,(paletteDecodes.get(source)??0)+1);
    const complete=()=>loadHandler?.call(image,event);
    if(heldBySource.has(source)){const held=heldLoads.get(source)??[];held.push(complete);heldLoads.set(source,held);}
    else complete();
  });
  return image;
} as typeof Image;
window.Image.prototype=NativeImage.prototype;
function track(name:string, artwork:Art, notify=true, playerKind:"spotify"|"appleMusic"="spotify"){
  if(!monitorIntent || (!["Automatic",playerKind==="spotify"?"Spotify":"Music"].includes(stored.selectedPlayer)))return false;
  const title="Synthetic "+name,identity="track-"+name;
  full({hasSession:true,monitoringEnabled:true,activeIdentity:identity,isPlaying:true,positionSecs:4.2,durationSecs:30,
    snapshot:{...snapshot,title,sessionIdentity:identity,artworkDataUrl:images[artwork],playerKind,playerLabel:playerKind==="spotify"?"Spotify fixture":"Music fixture",
      playbackStatus:"Playing",isPlaying:true,positionSecs:4.2}},notify);
  lyrics={status:"found",document:{...editorDoc,title},trackIdentity:identity,instrumental:false,diagnostics:null,error:null};
  if(notify)emit("afterglow://lyrics-changed",lyrics);
  return true;
}
function detach(notify=true){
  full({hasSession:false,monitoringEnabled:monitorIntent,snapshot:null,activeIdentity:null,isPlaying:false,positionSecs:0,durationSecs:0},notify);
  lyrics={...bootstrap.liveLyrics};if(notify)emit("afterglow://lyrics-changed",lyrics);
}
if(scenario==="connected")track("boot","red",false);
const bootSnapshot=clone({...bootstrap,settings:stored,livePlayback:state,liveLyrics:lyrics});
if(scenario==="subscribe-race")track("race","blue",false);
if(scenario==="monitor-race")full({monitoringEnabled:true},false);
// Deliberately fake sensitive values, never real credentials or personal data.
const probeError = '<img id="injected-privacy" src=x> https://provider.invalid/private?apikey=synthetic-url-value Authorization: Basic c3ludGhldGljLWJhc2lj token="synthetic-labelled-value" C:\\Users\\SyntheticPerson\\Private';
let credentialStatus={musixmatchConfigured:false,ciderConfigured:false};
let rejectCredential=false;
let diagnosticsLogs=[
  {level:"info",target:"fixture",message:"Detected track: synthetic-private-listening"},
  {level:"info",target:"fixture",message:"Lookup finished for synthetic-private-listening (status: found)"},
  {level:"warn",target:"fixture",message:probeError}
];
const mockTauri={
  transformCallback(callback:(payload:any)=>void,_once=false){const id=++nextCallback;callbacks.set(id,callback);return id;},
  unregisterCallback(id:number){callbacks.delete(id);},
  async invoke(command:string,args:any={}):Promise<any>{
    commands.push(command);
    switch(command){
      case "get_bootstrap_state":if(options.bootFailure)throw Error(probeError);return clone(bootSnapshot);
      case "get_diagnostics":return {appVersion:"QA",uptimeSecs:1,capabilities:bootstrap.capabilities,displays:bootstrap.displays,settingsPath:"C:\\Users\\SyntheticPerson\\settings.json",settingsLoadedFromDisk:true,cacheEntries:0,cacheIsrcMappings:0,cachePath:"C:\\Users\\SyntheticPerson\\cache.json",providersReady:false,providerIds:[],providerError:probeError,logs:diagnosticsLogs};
      case "clear_diagnostics_log":diagnosticsLogs=[];return;
      case "get_credential_status":return clone(credentialStatus);
      case "get_update_status":
        if (rejectUpdate) throw Error(probeError);
        return clone(update);
      case "check_for_updates":
        updaterArgs.push({command,keys:Object.keys(args)});
        if (rejectUpdate) throw Error(probeError);
        if (stored.offlineOnlyMode || update.phase==="disabled") throw Error("Synthetic update blocked");
        if (!["idle","current","error"].includes(update.phase)) throw Error("Synthetic update busy");
        publishUpdate({phase:"checking",errorCategory:null,version:null,receivedBytes:0,totalBytes:null});
        return new Promise<UpdateStatus>(resolve=>{completeCheck=resolve;});
      case "set_periodic_update_checks":
        updaterArgs.push({command,keys:Object.keys(args)});
        if (rejectUpdate) throw Error(probeError);
        if (args.enabled && (stored.offlineOnlyMode || update.phase==="disabled")) throw Error("Synthetic update blocked");
        return publishUpdate({periodicChecks:Boolean(args.enabled)});
      case "download_available_update":
        updaterArgs.push({command,keys:Object.keys(args)});
        if (rejectUpdate) throw Error(probeError);
        if (stored.offlineOnlyMode || update.phase!=="available") throw Error("Synthetic update blocked");
        publishUpdate({phase:"downloading",receivedBytes:0,totalBytes:null,errorCategory:null});
        return new Promise<UpdateStatus>(resolve=>{completeDownload=resolve;});
      case "install_verified_update":
        updaterArgs.push({command,keys:Object.keys(args)});
        if (rejectUpdate) throw Error(probeError);
        if (stored.offlineOnlyMode || update.phase!=="ready") throw Error("Synthetic update blocked");
        // Model the native confirmation independently from the UI button.
        if (!confirmInstall) return clone(update);
        return publishUpdate({phase:"installing"});
      case "discard_update": {
        updaterArgs.push({command,keys:Object.keys(args)});
        if (rejectUpdate) throw Error(probeError);
        const stale=clone(update);
        const next=publishUpdate({phase:"idle",version:null,receivedBytes:0,totalBytes:null,errorCategory:null});
        // Exercise a real IPC race: an old download response arrives after
        // the cancel's newer publication. The UI must ignore it.
        if(completeDownload){completeDownload(stale);completeDownload=null;}
        return next;
      }
      case "set_provider_credential": {
        if(rejectCredential)throw Error("Synthetic opaque credential error "+args.value);
        if(!args.value.startsWith("synthetic-"))throw Error("Non-synthetic value rejected by fixture");
        credentialStatus={...credentialStatus,[args.account==="musixmatch.apiKey"?"musixmatchConfigured":"ciderConfigured"]:true};
        return clone(credentialStatus);
      }
      case "delete_provider_credential":
        credentialStatus={...credentialStatus,[args.account==="musixmatch.apiKey"?"musixmatchConfigured":"ciderConfigured"]:false};
        return clone(credentialStatus);
      case "get_displays":return clone(bootstrap.displays);
      case "get_live_playback_state":return clone(state);
      case "get_live_lyrics_state":return clone(lyrics);
      case "get_settings":return clone(stored);
      case "get_window_state":return clone(nativeWindows);
      case "plugin:event|listen":{const id=++nextEvent;eventIds.set(id,{event:args.event,handler:args.handler});return id;}
      case "plugin:event|unlisten":eventIds.delete(args.eventId);return;
      case "subscribe_runtime_stream":case "subscribe_audio_stream":return;
      case "toggle_player_monitoring":
        monitorIntent=!monitorIntent;
        if(!monitorIntent)detach();else full({monitoringEnabled:true});
        return monitorIntent;
      case "refresh_player":return;
      case "save_settings":
        stored=clone(args.incoming);emit("afterglow://settings-changed",stored);return clone(stored);
      case "set_studio_fullscreen":
        nativeWindows={...nativeWindows,studioFullscreen:Boolean(args.fullscreen)};
        emit("afterglow://windows-changed",nativeWindows);return clone(nativeWindows);
      case "toggle_cinema_window":
        nativeWindows={...nativeWindows,cinemaOpen:!nativeWindows.cinemaOpen};
        emit("afterglow://windows-changed",nativeWindows);return clone(nativeWindows);
      case "close_cinema_window":
        nativeWindows={...nativeWindows,cinemaOpen:false};
        emit("afterglow://windows-changed",nativeWindows);return clone(nativeWindows);
      case "toggle_floating_window":
        nativeWindows={...nativeWindows,floatingOpen:!nativeWindows.floatingOpen};
        emit("afterglow://windows-changed",nativeWindows);return clone(nativeWindows);
      case "close_floating_window":
        nativeWindows={...nativeWindows,floatingOpen:false};
        emit("afterglow://windows-changed",nativeWindows);return clone(nativeWindows);
      case "update_preview_state":emit("afterglow://preview-changed",args.preview);return clone(args.preview);
      case "player_play_pause":full({isPlaying:!state.isPlaying,snapshot:state.snapshot?{...state.snapshot,isPlaying:!state.isPlaying,playbackStatus:state.isPlaying?"Paused":"Playing"}:null});return;
      case "player_previous":case "player_next":return;
      default:throw Error("Unexpected fixture native command: "+command);
    }
  },
};
Object.defineProperty(window,"__TAURI_INTERNALS__",{value:mockTauri,configurable:true});
(globalThis as any).__entryFixture={
  commands,images,updaterArgs,
  get updateStatus(){return clone(update);},
  setUpdateStatus:(patch:Partial<UpdateStatus>)=>publishUpdate(patch),
  staleUpdateStatus:(status:UpdateStatus)=>emit("afterglow://update-status",status),
  finishUpdateCheck:(phase:"available"|"current"|"error"="available")=>{
    const result=publishUpdate({phase,version:phase==="available"?"0.2.1":null,errorCategory:phase==="error"?"network":null});
    completeCheck?.(result);completeCheck=null;
  },
  progressUpdate:(receivedBytes:number,totalBytes:number|null)=>publishUpdate({phase:"downloading",receivedBytes,totalBytes}),
  finishUpdateDownload:()=>{
    const result=publishUpdate({phase:"ready",receivedBytes:10485760,totalBytes:10485760});
    completeDownload?.(result);completeDownload=null;
  },
  confirmUpdateInstall:(value:boolean)=>{confirmInstall=value;},
  rejectUpdate:(value:boolean)=>{rejectUpdate=value;},
  rejectCredential:(value:boolean)=>{rejectCredential=value;},get credentialStatus(){return clone(credentialStatus);},
  get nativeState(){return clone(state);},get nativeWindows(){return clone(nativeWindows);},get settings(){return clone(stored);},get monitoringIntent(){return monitorIntent;},
  appear:(name:string,artwork:Art,playerKind:"spotify"|"appleMusic"="spotify")=>track(name,artwork,true,playerKind),
  disappear:()=>detach(),
  emitMetadata:()=>full({}),
  tick:(count=1)=>{for(let i=0;i<count;i++){const next:LivePlaybackTick={seq:state.seq+1,metadataSeq:state.metadataSeq!,positionSecs:state.positionSecs+.05,durationSecs:state.durationSecs};
    state={...state,seq:next.seq,positionSecs:next.positionSecs};emit("afterglow://playback-tick",next);}},
  setSettings:(patch:Partial<PersistedState>)=>{stored={...stored,...patch};emit("afterglow://settings-changed",stored);},
  holdArtwork:(key:Art)=>{const source=images[key];if(source)heldBySource.add(source);},
  heldCount:(key:Art)=>heldLoads.get(images[key]??"")?.length??0,
  releaseArtwork:(key:Art)=>{const source=images[key]??"";heldBySource.delete(source);const held=heldLoads.get(source)??[];heldLoads.delete(source);held.forEach(fn=>fn());},
  decodeCount:(key:Art)=>paletteDecodes.get(images[key]??"")??0,
  callbackCount:()=>callbacks.size
};
// Deliberately exercises get_bootstrap_state, real API subscribe/reconcile,
// actual Studio/Cinema/Floating/Overlay constructor and production boot marker.
void import("../src/main");
