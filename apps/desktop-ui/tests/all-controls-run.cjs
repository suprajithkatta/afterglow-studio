
const {chromium}=require(process.env.PLAYWRIGHT_MODULE_PATH||'playwright'),fs=require('node:fs'),assert=require('node:assert/strict'),path=require('node:path');
const css=['tokens','studio','windows'].map(f=>fs.readFileSync('src/styles/'+f+'.css','utf8')).join('\n');
const fixture=process.env.AFTERGLOW_EXHAUSTIVE_FIXTURE || path.resolve('node_modules/.cache/afterglow-all-controls.js');
(async()=>{
const browser=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM_EXECUTABLE_PATH||undefined,args:process.env.CHROMIUM_ARGS?JSON.parse(process.env.CHROMIUM_ARGS):['--no-sandbox','--disable-dev-shm-usage']});
const results=[],seen=new Set(),tested=new Set(),deliberateDisabled=new Set(),errors=[];
const check=async(name,fn)=>{try{await fn();results.push({name,pass:true});console.log("PASS",name)}catch(e){results.push({name,pass:false,error:String(e)});console.log("FAIL",name,String(e).slice(0,350))}};
const opts={viewport:{width:1280,height:825}};
const context=await browser.newContext(opts);
const make=async(view='studio')=>{let p=await context.newPage();await p.setContent('<html><body><div id="app"></div></body></html>');p.setDefaultTimeout(7000);p.on('pageerror',e=>{errors.push(view+': '+e.message);console.log("PAGE ERROR",e.message)});await p.evaluate(v=>{window.__fixtureView=v},view);await p.addStyleTag({content:css});await p.addScriptTag({path:fixture});await p.waitForTimeout(100);return p};
const inventory=async(p,view)=>{for(const key of await p.evaluate(()=>[...document.querySelectorAll('[data-action], [data-nf-dismiss],[data-nf-restore],[data-cred-save],[data-cred-clear],[data-cred-input],[data-editor-field],[data-lyrics-import-file],[data-display-id], [data-tauri-drag-region]')].map(x=>x.dataset.action||Object.keys(x.dataset).find(k=>k.startsWith('nf')||k.startsWith('cred')||k.startsWith('editor')||k.startsWith('lyricsImport')||k.startsWith('display')||k.startsWith('tauri'))+':'+Object.values(x.dataset)[0])))seen.add(view+':'+key)};
const state=async(p,k)=>p.evaluate(k=>k.split('.').reduce((v,a)=>v?.[a],window.__controls.settings),k);
const waitState=async(p,k,x)=>p.waitForFunction(([key,target])=>JSON.stringify(key.split('.').reduce((v,a)=>v?.[a],window.__controls.settings))===JSON.stringify(target),[k,x],{timeout:6000});
const el=(p,a)=>p.locator('[data-action="'+a+'"]').first();
const visible=(p,a)=>p.locator('[data-action="'+a+'"]:visible').first();
const library=p=>p.locator('#studio-library');
const controls=p=>p.locator('#studio-controls');
async function closeDrawers(p){
 if(await library(p).isVisible()){await library(p).locator('[data-action="close-sidebar"]').click();await library(p).waitFor({state:'hidden'});}
 if(await controls(p).isVisible()){await controls(p).locator('[data-action="close-inspector"]').click();await controls(p).waitFor({state:'hidden'});}
}
async function showDrawer(p,kind){
 const panel=kind==='library'?library(p):controls(p);
 if(await panel.isVisible())return;
 await closeDrawers(p);
 await visible(p,kind==='library'?'toggle-sidebar':'toggle-inspector').click();
 await panel.waitFor({state:'visible'});
}
const libraryActions=new Set(['select-style','select-engine','select-experience','select-preset','select-motion-system','select-kinetic-preset','select-nf-bg','toggle-gallery']);
const dockActions=new Set(['toggle-preview','player-toggle','player-prev','player-next','toggle-floating','toggle-cinema','scrub-preview','toggle-overlay-quick','show-listening','toggle-immersive','open-library','open-stage-library','open-sync-controls','open-lyrics-controls']);
const contextActions=new Set(['toggle-sidebar','toggle-inspector','close-sidebar','close-inspector','close-drawers','close-modal','editor-save','editor-insert-time','folder-save','refresh-diagnostics','clear-diagnostics']);
async function reach(p,view,a,where){
 if(view!=='studio')return;
 if(contextActions.has(a))return;
 if(libraryActions.has(a)){await showDrawer(p,'library');return;}
 if(dockActions.has(a)){await closeDrawers(p);return;}
 // Preferences has explicit invokers in both drawers. Callers open the
 // desired drawer before passing a specific locator.
 if(a==='open-settings'&&where)return;
 await showDrawer(p,'controls');
}
const call=async(p,name,fn)=>{const n=await p.evaluate(()=>window.__controls.calls.filter(c=>c===name).length);await fn();await p.waitForFunction(([k,n])=>window.__controls.calls.filter(c=>c===k).length>n,[name,n],{timeout:6000})};
const click=async(p,view,a,where,fn)=>{await reach(p,view,a,where);const locator=where||visible(p,a);await locator.click();if(fn)await fn();tested.add(view+':'+a)};
const selectAll=async(p,view,a,k)=>{await reach(p,view,a);let l=visible(p,a),options=await l.locator('option').evaluateAll(xs=>xs.map(x=>x.value));for(const x of options){await check(view+' '+a+' '+x,async()=>{await visible(p,a).selectOption(x);await waitState(p,k,k==='notificationFlow.visibleCards'?Number(x):x);tested.add(view+':'+a)})}};
const range=async(p,view,a,k)=>check(view+' '+a,async()=>{await reach(p,view,a);let l=visible(p,a),before=Number(await l.inputValue()),max=Number(await l.getAttribute('max'));const first=before===max?'Home':'End',secondKey=first==='End'?'Home':'End';await l.focus();await l.press(first);const expected=Number(await l.inputValue());assert.notEqual(expected,before);await waitState(p,k,expected);await el(p,a).focus();await el(p,a).press(secondKey);const second=Number(await el(p,a).inputValue());await waitState(p,k,second);assert.notEqual(second,expected);tested.add(view+':'+a)});
const toggle=async(p,view,a,k)=>check(view+' '+a,async()=>{await reach(p,view,a);let l=visible(p,a),old=await l.isChecked();await l.click();await waitState(p,k,!old);await el(p,a).click();await waitState(p,k,old);tested.add(view+':'+a)});
try{
let p=await make('studio');let c=await p.evaluate(()=>window.__controls.catalog);assert.equal(c.styles.length,19);assert.equal(c.engines.length,8);assert.equal(c.presets.length,22);assert.equal(c.motionSystems.length,30);assert.equal(c.kineticPresets.length,20);await inventory(p,'studio');
await check('Folder opens without a live session; Import explicitly disabled for sample',async()=>{await showDrawer(p,'controls');const folder=el(p,'open-folder'),imp=el(p,'import-lyrics');assert.equal(await folder.isEnabled(),true);assert.equal(await imp.isDisabled(),true);await click(p,'studio','open-folder');await p.locator('[role="dialog"][aria-label="Local lyrics folder"]').waitFor({state:'visible'});await inventory(p,'studio');await click(p,'studio','close-modal',p.locator('.modal-footer [data-action="close-modal"]'));});
await check('Studio sample Playback toggle',async()=>{await click(p,'studio','toggle-preview');await p.waitForFunction(()=>document.querySelector('.transport-play')?.getAttribute('aria-label')==='Pause');await click(p,'studio','toggle-preview');await p.waitForFunction(()=>document.querySelector('.transport-play')?.getAttribute('aria-label')==='Play')});
await check('Studio sample scrubber',async()=>{await closeDrawers(p);const l=el(p,'scrub-preview');await l.focus();await l.press('ArrowRight');await p.waitForFunction(()=>window.__controls.calls.some(v=>v.startsWith('preview:false:')));tested.add('studio:scrub-preview')});
await check('Studio sample timeline seek',async()=>{await click(p,'studio','seek-line',p.locator('[data-action="seek-line"]').last());await p.waitForFunction(()=>window.__controls.calls.includes('preview:false:4.0'))});
for(const [a,selector,close] of [['toggle-sidebar','#studio-library','close-sidebar'],['toggle-inspector','#studio-controls','close-inspector']])await check('Studio '+a,async()=>{await closeDrawers(p);assert.equal(await p.locator(selector).isVisible(),false);await click(p,'studio',a);await p.locator(selector).waitFor({state:'visible'});await click(p,'studio',close);await p.locator(selector).waitFor({state:'hidden'});});
await check('Studio toggle theme menu',async()=>{await click(p,'studio','toggle-theme-menu');await p.locator('[data-action="set-theme"]').first().waitFor({state:'visible'});await inventory(p,'studio');});
for(const theme of c.themes)await check('Studio theme '+theme.id,async()=>{if(!await p.locator('[data-action="set-theme"]').first().isVisible())await el(p,'toggle-theme-menu').click();await click(p,'studio','set-theme',p.locator('[data-theme-id="'+theme.id+'"]'));await waitState(p,'appTheme',theme.id)});
await check('Studio gallery collapse/reopen',async()=>{await showDrawer(p,'library');let cards=()=>p.locator('.gallery-cards');assert.ok(await cards().isVisible());await click(p,'studio','toggle-gallery');await cards().waitFor({state:'hidden'});assert.equal(await cards().isVisible(),false);await click(p,'studio','toggle-gallery');await cards().waitFor({state:'visible'});assert.ok(await cards().isVisible())});
for(const a of ['toggle-floating','open-settings'])await check('Studio '+a,async()=>{let k={'toggle-floating':'floating','open-settings':'settings'}[a];await call(p,k,()=>click(p,'studio',a));await call(p,k,()=>click(p,'studio',a))});
await check('Studio fullscreen Listening Room same-window + separate Cinema choices',async()=>{await click(p,'studio','show-listening');await p.waitForFunction(()=>document.querySelector('.studio-root')?.dataset.studioView==='listening');const c=await p.evaluate(()=>window.__controls.calls.filter(x=>x==='cinema').length);await call(p,'studio-fullscreen:true',()=>click(p,'studio','toggle-cinema'));await p.waitForFunction(()=>window.__controls.windowState.studioFullscreen===true);assert.equal(await p.evaluate(()=>window.__controls.calls.filter(x=>x==='cinema').length),c);await call(p,'studio-fullscreen:false',()=>click(p,'studio','toggle-cinema'));await p.waitForFunction(()=>window.__controls.windowState.studioFullscreen===false);await click(p,'studio','toggle-immersive');await p.waitForFunction(()=>document.querySelector('.studio-root')?.dataset.studioView==='immersive');await call(p,'cinema',()=>click(p,'studio','toggle-cinema'));await p.waitForFunction(()=>window.__controls.windowState.cinemaOpen===true);await call(p,'cinema',()=>click(p,'studio','toggle-cinema'));await p.waitForFunction(()=>window.__controls.windowState.cinemaOpen===false);await click(p,'studio','show-listening');await p.waitForFunction(()=>document.querySelector('.studio-root')?.dataset.studioView==='listening')});
await check('Studio flow toggle',async()=>{await click(p,'studio','toggle-flow');await waitState(p,'flowLyricsEnabled',true);await click(p,'studio','toggle-flow');await waitState(p,'flowLyricsEnabled',false)});
await check('Studio controls and style-library Preferences both invoke',async()=>{for(const kind of ['controls','library']){await showDrawer(p,kind);const target=(kind==='controls'?controls(p):library(p)).locator('[data-action="open-settings"]');await call(p,'settings',()=>click(p,'studio','open-settings',target));}});
await check('Studio favorite pin',async()=>{let style=await state(p,'selectedStyle');await click(p,'studio','toggle-pin');await p.waitForFunction(s=>window.__controls.settings.pinnedStyles.includes(s),style);await click(p,'studio','toggle-pin');await p.waitForFunction(s=>!window.__controls.settings.pinnedStyles.includes(s),style)});
for(const style of c.styles)await check('Studio sidebar style '+style.id,async()=>{await showDrawer(p,'library');const details=library(p).locator('.style-list-details');if(!await details.evaluate(el=>el.open))await details.locator('summary').click();await click(p,'studio','select-style',details.locator('[data-style="'+style.id+'"]'));await waitState(p,'selectedStyle',style.id)});
for(const style of c.styles)await check('Studio gallery style '+style.id,async()=>{await click(p,'studio','select-style',p.locator('.gallery-card[data-style="'+style.id+'"]'));await waitState(p,'selectedStyle',style.id)});
await selectAll(p,'studio','select-player','selectedPlayer');await selectAll(p,'studio','select-placement','overlayPlacement');
for(const [a,k] of [['bg-source','backgroundSourceMode'],['bg-motion','backgroundMotionMode'],['bg-position','backgroundPosition']])await selectAll(p,'studio',a,k);
for(const [a,k] of [['bg-blur','backgroundBlur'],['bg-darkness','backgroundDarkness'],['bg-opacity','backgroundOpacity']])await range(p,'studio',a,k);
for(const [a,k] of [['toggle-overlay','overlayEnabled'],['toggle-awake','keepAwake'],['toggle-grain','filmGrainEnabled'],['toggle-match-artwork','matchArtwork']])await toggle(p,'studio',a,k);
await check('Studio monitor disconnect/connect',async()=>{await call(p,'monitor',()=>click(p,'studio','toggle-monitoring'));await call(p,'monitor',()=>click(p,'studio','toggle-monitoring'))});
await check('Studio audio selector/capture',async()=>{await showDrawer(p,'controls');await el(p,'select-audio-device').selectOption('device-a');tested.add('studio:select-audio-device');await call(p,'audio-start:device-a',()=>click(p,'studio','toggle-audio'));await call(p,'audio-start:device-b',()=>el(p,'select-audio-device').selectOption('device-b'));await call(p,'audio-stop',()=>click(p,'studio','toggle-audio'))});
await check('Studio diagnostics open refresh clear done',async()=>{await call(p,'diagnostics',()=>click(p,'studio','open-diagnostics'));await p.locator('.log-box').waitFor();await inventory(p,'studio');await call(p,'diagnostics',()=>click(p,'studio','refresh-diagnostics'));await call(p,'clear-diagnostics',()=>click(p,'studio','clear-diagnostics'));await click(p,'studio','close-modal',p.locator('.modal-footer [data-action="close-modal"]'));await p.locator('.modal-sheet').waitFor({state:'detached'});assert.equal(await p.locator('.modal-sheet').count(),0)});
await check('Studio Tune and Lyrics shortcuts reach diagnostics, dismiss using backdrop',async()=>{for(const shortcut of ['toggle-inspector','open-lyrics-controls']){await closeDrawers(p);await click(p,'studio',shortcut);await controls(p).waitFor({state:'visible'});await call(p,'diagnostics',()=>click(p,'studio','open-diagnostics',controls(p).locator('[data-action="open-diagnostics"]')));await p.locator('.modal-backdrop').click({position:{x:5,y:5}});await p.locator('.modal-sheet').waitFor({state:'detached'});assert.equal(await p.locator('.modal-sheet').count(),0);}});
await check('Studio sample editor is explicitly read-only',async()=>{await click(p,'studio','open-editor');await p.locator('.modal-title').waitFor({state:'visible'});assert.match(await p.locator('.modal-title').textContent(),/LRC Editor/);await inventory(p,'studio');assert.equal(await p.locator('[data-editor-field="title"]').evaluate(x=>x.readOnly),true);assert.equal(await p.locator('[data-editor-field="artist"]').evaluate(x=>x.readOnly),true);assert.equal(await p.locator('[data-editor-field="text"]').evaluate(x=>x.readOnly),true);assert.equal(await el(p,'editor-save').isDisabled(),true);assert.equal(await el(p,'editor-insert-time').isDisabled(),true);await click(p,'studio','close-modal',p.locator('.modal-header [data-action="close-modal"]'));await p.locator('.modal-sheet').waitFor({state:'detached'});assert.equal(await p.locator('.modal-sheet').count(),0)});
for(const engine of c.engines)await check('Studio engine '+engine,async()=>{await click(p,'studio','select-engine',p.locator('[data-engine="'+engine+'"]'));await waitState(p,'selectedEngine',engine);await inventory(p,'studio')});
const enterEngine=async(e)=>{await showDrawer(p,'library');await p.locator('[data-engine="'+e+'"]').click();await waitState(p,'selectedEngine',e);await inventory(p,'studio')};
await p.close();p=await make('studio');await enterEngine('Presets');await toggle(p,'studio','toggle-auto-preset','autoDirectorEnabled');
for(const [a,k] of [['motion-mat','motionMaterial'],['motion-cam','motionCameraMode']])await selectAll(p,'studio',a,k);
for(const [a,k] of [['preset-duration','presetDuration'],['preset-intensity','presetIntensity']])await range(p,'studio',a,k);
await toggle(p,'studio','toggle-ambient','ambientParticlesEnabled');
for(const preset of c.presets)await check('Studio preset '+preset.id,async()=>{await click(p,'studio','select-preset',p.locator('[data-action="select-preset"][data-id="'+preset.id+'"]'));await waitState(p,'selectedPreset',preset.id);await waitState(p,'autoDirectorEnabled',false);assert.equal(await state(p,'autoDirectorEnabled'),false)});
await p.close();p=await make('studio');await enterEngine('Motion 30');for(const [a,k] of [['toggle-auto-motion','autoMotionDirector'],['toggle-semantic','semanticMotionEnabled']])await toggle(p,'studio',a,k);
for(const [a,k] of [['motion-comp','compositionMode'],['motion-art','artDirectionProfile']])await selectAll(p,'studio',a,k);
for(const [a,k] of [['motion-speed','motionSpeed'],['motion-depth','motionDepth'],['motion-particles','motionParticleDensity'],['motion-complexity','motionComplexity']])await range(p,'studio',a,k);
for(const x of c.motionSystems)await check('Studio motion system '+x.id,async()=>{await click(p,'studio','select-motion-system',p.locator('[data-action="select-motion-system"][data-id="'+x.id+'"]'));await waitState(p,'selectedMotionSystem',x.id);await waitState(p,'autoMotionDirector',false);assert.equal(await state(p,'autoMotionDirector'),false)});
const enterExp=async(e)=>{await click(p,'studio','select-experience',p.locator('[data-exp="'+e+'"]'));await waitState(p,'activeExperience',e);await inventory(p,'studio')};
await p.close();p=await make('studio');await enterExp('Kinetic Pro');
await selectAll(p,'studio','kt-weight','kineticTypography.fontWeight');
for(const [a,k] of Object.entries({'kt-size':'fontSizeScale','kt-letter':'letterSpacing','kt-word':'wordSpacing','kt-speed':'animationSpeed','kt-duration':'animationDuration','kt-blur':'blurIntensity','kt-glow':'glowIntensity','kt-audio':'audioReactivity'}))await range(p,'studio',a,'kineticTypography.'+k);
await toggle(p,'studio','kt-highlight','kineticTypography.wordHighlightEnabled');
for(const id of c.kineticPresets)await check('Studio kinetic preset '+id,async()=>{await click(p,'studio','select-kinetic-preset',p.locator('[data-action="select-kinetic-preset"][data-id="'+id+'"]'));await waitState(p,'kineticTypography.activePreset',id)});
await p.close();p=await make('studio');await enterExp('Notification Flow');
await selectAll(p,'studio','nf-cards','notificationFlow.visibleCards');
for(const [a,k] of Object.entries({'nf-width':'cardWidthScale','nf-height':'cardHeightScale','nf-radius':'cornerRadius','nf-tint':'glassTransparency','nf-border':'borderIntensity','nf-glow':'glowIntensity','nf-audio':'audioReactivity'}))await range(p,'studio',a,'notificationFlow.'+k);
for(const id of c.notificationBackgrounds)await check('Studio notification background '+id,async()=>{await click(p,'studio','select-nf-bg',p.locator('[data-action="select-nf-bg"][data-id="'+id+'"]'));await waitState(p,'notificationFlow.backgroundStyle',id)});
await check('Notification Flow dismiss and restore actual cards',async()=>{await closeDrawers(p);await p.evaluate(()=>window.__controls.preview(false,.8));await p.locator('[data-nf-dismiss="0"]').waitFor({state:'visible'});await inventory(p,'studio');await p.locator('[data-nf-dismiss="0"]').click();tested.add('studio:nfDismiss:0');await p.locator('[data-nf-dismiss="0"]').waitFor({state:'detached'});await p.evaluate(()=>window.__controls.preview(false,4.8));await p.locator('[data-nf-dismiss="1"]').click();tested.add('studio:nfDismiss:1');await p.locator('[data-nf-restore]').waitFor({state:'visible'});await inventory(p,'studio');await p.locator('[data-nf-restore]').click();tested.add('studio:nfRestore:1');await p.locator('[data-nf-dismiss="1"]').waitFor({state:'visible'})});
await p.close();p=await make('studio');await enterEngine('Flow');await check('Flow engine header toggle actually exits Flow renderer',async()=>{await click(p,'studio','toggle-flow');await waitState(p,'flowLyricsEnabled',false);assert.notEqual(await state(p,'selectedEngine'),'Flow');});
await check('Visual controls are contextual and Flow temporarily overlays its underlying engine',async()=>{
 await enterEngine('Kinetic');
 for(const a of ['motion-mat','motion-cam','preset-duration','preset-intensity','toggle-auto-preset','toggle-ambient','motion-comp','motion-speed']){const l=el(p,a);assert.ok(await l.count()===0||await l.isDisabled(),a+' unexpectedly enabled in Kinetic')}
 for(const engine of ['Presets','Motion 30']){
   await enterEngine(engine);await showDrawer(p,'controls');const control=engine==='Presets'?'preset-duration':'motion-comp';assert.equal(await el(p,control).isEnabled(),true);
   await click(p,'studio','toggle-flow');await waitState(p,'flowLyricsEnabled',true);assert.equal(await state(p,'selectedEngine'),engine);let l=el(p,control);assert.ok(await l.count()===0||await l.isDisabled(),control+' active during Flow overlay');
   await click(p,'studio','toggle-flow');await waitState(p,'flowLyricsEnabled',false);assert.equal(await state(p,'selectedEngine'),engine);assert.equal(await el(p,control).isEnabled(),true);
 }
});await enterEngine('Kinetic');
await showDrawer(p,'controls');let shader=el(p,'select-shader');const slots=await shader.locator('option').evaluateAll(xs=>xs.map(x=>x.value));for(const slot of slots)await check('Studio shader '+slot,async()=>{await el(p,'select-shader').selectOption(slot);assert.equal(await el(p,'select-shader').inputValue(),slot);tested.add('studio:select-shader')});await el(p,'select-shader').selectOption('-2');
await p.evaluate(()=>window.__controls.live());await p.waitForTimeout(100);await inventory(p,'studio');
for(const [a,k] of [['player-prev','previous'],['player-next','next'],['player-refresh','refresh'],['player-toggle','toggle'],['retry-lyrics','retry']])await check('Studio live '+a,async()=>await call(p,k,()=>click(p,'studio',a)));
await check('Studio primary live Play/Pause in Listening and Immersive views',async()=>{for(const [mode,action] of [['listening','show-listening'],['immersive','toggle-immersive']]){await click(p,'studio',action);await p.waitForFunction(v=>document.querySelector('.studio-root')?.getAttribute('data-studio-view')===v,mode);assert.equal(await p.locator('.studio-root').getAttribute('data-studio-view'),mode);assert.equal(await p.locator('.transport-play').count(),1);await call(p,'toggle',()=>click(p,'studio','player-toggle',p.locator('.transport-play')));}await click(p,'studio','show-listening');});
await check('Studio live timeline seek',async()=>await call(p,'seek:4',()=>click(p,'studio','seek-line',p.locator('[data-action="seek-line"]').last())));
await check('Studio live offset slider',async()=>{await showDrawer(p,'controls');let l=el(p,'track-offset');await l.focus();await l.press('End');await p.waitForFunction(()=>window.__controls.calls.includes('offset:5'));tested.add('studio:track-offset')});
await check('Studio responsive drawer close/backdrop behavior',async()=>{await closeDrawers(p);await p.setViewportSize({width:820,height:650});await p.waitForTimeout(100);await click(p,'studio','toggle-sidebar');await inventory(p,'studio');await click(p,'studio','close-sidebar');await click(p,'studio','toggle-inspector');await inventory(p,'studio');await click(p,'studio','close-inspector');await click(p,'studio','toggle-sidebar');await inventory(p,'studio');const back=p.locator('.drawer-backdrop'),bounds=await back.boundingBox();assert.ok(bounds);await back.click({position:{x:Math.max(1,bounds.width-10),y:Math.max(1,bounds.height-10)}});tested.add('studio:close-drawers');await library(p).waitFor({state:'hidden'});assert.equal(await library(p).isVisible(),false)});
await check('Studio immersion and drawer shortcuts preserve independent fullscreen, overlay state and keyboard dismissal',async()=>{
 await closeDrawers(p);
 const before=await p.evaluate(()=>window.__controls.calls.filter(x=>x==='cinema').length);
 await click(p,'studio','toggle-immersive');await p.waitForFunction(()=>document.querySelector('.studio-root')?.getAttribute('data-studio-view')==='immersive');assert.equal(await p.locator('.studio-root').getAttribute('data-studio-view'),'immersive');
 for(const [a,which] of [['open-library','library'],['open-stage-library','library'],['open-sync-controls','controls'],['open-lyrics-controls','controls']]){
  await click(p,'studio',a);const drawer=which==='library'?library(p):controls(p);await drawer.waitFor({state:'visible'});await p.keyboard.press('Escape');await drawer.waitFor({state:'hidden'});assert.equal(await p.evaluate(()=>document.activeElement?.getAttribute('data-action')),a);
 }
 await click(p,'studio','show-listening');await p.waitForFunction(()=>document.querySelector('.studio-root')?.getAttribute('data-studio-view')==='listening');assert.equal(await p.locator('.studio-root').getAttribute('data-studio-view'),'listening');
 assert.equal(await p.evaluate(()=>window.__controls.calls.filter(x=>x==='cinema').length),before);
 const old=await state(p,'overlayEnabled');await click(p,'studio','toggle-overlay-quick');await waitState(p,'overlayEnabled',!old);await showDrawer(p,'controls');assert.equal(await controls(p).locator('[data-action="toggle-overlay"]').isChecked(),!old);await closeDrawers(p);await click(p,'studio','toggle-overlay-quick');await waitState(p,'overlayEnabled',old);
});await p.close();

const editorPage=await make('studio');const ep=editorPage;await ep.evaluate(()=>window.__controls.live());await ep.waitForTimeout(200);
const field=(p,n)=>p.locator('[data-editor-field="'+n+'"]');
const openEditor=async(p)=>{await showDrawer(p,'controls');await click(p,'studio','open-editor');await p.locator('[role="dialog"][aria-label="LRC Editor"]').waitFor({state:'visible'});await inventory(p,'studio')};
const cancelEditor=async(p)=>{await click(p,'studio','close-modal',p.locator('.modal-footer [data-action="close-modal"]'));await p.locator('[role="dialog"][aria-label="LRC Editor"]').waitFor({state:'detached'})};
await check('Editor enhanced LRC export and editable fields',async()=>{
 await openEditor(ep);assert.equal(await field(ep,'title').inputValue(),'Synthetic Track');assert.equal(await field(ep,'artist').inputValue(),'QA');
 const text=await field(ep,'text').inputValue();assert.match(text,/\[00:00\.000\]<00:00\.000>A <00:00\.250>synthetic <00:00\.900>test/);assert.match(text,/\[00:04\.000\]<00:04\.000>A/);
 for(const k of ['title','artist','text']){assert.equal(await field(ep,k).evaluate(x=>x.readOnly),false);tested.add('studio:editorField:'+k);}
 assert.equal(await el(ep,'editor-save').isEnabled(),true);
});
await check('Editor timestamp replaces current line timestamp at exact paused time',async()=>{
 await field(ep,'title').fill('Synthetic title revised');await field(ep,'artist').fill('QA revised');await field(ep,'text').fill('[00:01.000]First original fixture\nSecond original fixture');
 await field(ep,'text').evaluate(x=>{x.focus();x.setSelectionRange(15,15)});
 await click(ep,'studio','editor-insert-time');assert.match(await field(ep,'text').inputValue(),/^\[00:07\.000\]First original fixture\nSecond original fixture$/);
 await field(ep,'text').evaluate(x=>{x.focus();x.setSelectionRange(x.value.length,x.value.length)});
 await click(ep,'studio','editor-insert-time');assert.match(await field(ep,'text').inputValue(),/\n\[00:07\.000\]Second original fixture$/);
});
await check('Editor survives unrelated settings rerender with text and caret preserved',async()=>{
 let t=field(ep,'text');let draft=await t.inputValue();await t.evaluate(x=>{x.focus();x.setSelectionRange(3,8)});await ep.evaluate(()=>window.__controls.emitSettings());assert.equal(await t.inputValue(),draft);
 assert.equal(await field(ep,'title').inputValue(),'Synthetic title revised');assert.equal(await field(ep,'artist').inputValue(),'QA revised');
 assert.deepEqual(await t.evaluate(x=>[x.selectionStart,x.selectionEnd,document.activeElement===x]),[3,8,true]);
 await cancelEditor(ep);assert.equal(await ep.evaluate(()=>window.__controls.lastEditorSave),null);
 await openEditor(ep);assert.equal(await field(ep,'title').inputValue(),'Synthetic Track');assert.match(await field(ep,'text').inputValue(),/<00:00\.250>synthetic/);
});
await check('Editor empty input and host failure retain draft',async()=>{
 await field(ep,'text').fill('');await click(ep,'studio','editor-save');assert.match(await ep.locator('[role="alert"]').textContent(),/Enter lyrics/);assert.equal(await ep.evaluate(()=>window.__controls.calls.filter(x=>x.startsWith('editor-save:')).length),0);
 await field(ep,'text').fill('[00:00.000]A new synthetic fixture\n[00:07.000]Second original line');await field(ep,'title').fill('Edited synthetic title');await field(ep,'artist').fill('QA artist');
 await ep.evaluate(()=>window.__controls.rejectEditor(true));await call(ep,'editor-save:test-1',()=>click(ep,'studio','editor-save'));await ep.locator('[role="alert"]').waitFor({state:'visible'});assert.match(await ep.locator('[role="alert"]').textContent(),/Mock host refused/);assert.match(await field(ep,'text').inputValue(),/Second original line/);assert.equal(await el(ep,'editor-save').isEnabled(),true);
 await ep.evaluate(()=>window.__controls.rejectEditor(false));
});
await check('Editor successful Save & apply returns exact synthetic lyrics',async()=>{
 await call(ep,'editor-save:test-1',()=>click(ep,'studio','editor-save'));await ep.locator('[role="dialog"][aria-label="LRC Editor"]').waitFor({state:'detached'});
 assert.deepEqual(await ep.evaluate(()=>window.__controls.lastEditorSave),{identity:'test-1',title:'Edited synthetic title',artist:'QA artist',text:'[00:00.000]A new synthetic fixture\n[00:07.000]Second original line'});
 await openEditor(ep);assert.match(await field(ep,'text').inputValue(),/\[00:07\.000\]Second original line/);await cancelEditor(ep);
});
await check('Editor plain unsynchronized input save round-trip',async()=>{await openEditor(ep);await field(ep,'text').fill('An original quiet thought\nAnother original line');await call(ep,'editor-save:test-1',()=>click(ep,'studio','editor-save'));await ep.locator('[role="dialog"][aria-label="LRC Editor"]').waitFor({state:'detached'});await openEditor(ep);assert.equal(await field(ep,'text').inputValue(),'An original quiet thought\nAnother original line');await cancelEditor(ep)});
await check('Editor track switch makes stale draft unsaveable and Cancel restores current track',async()=>{
 await openEditor(ep);await field(ep,'text').fill('Original stale draft');await ep.evaluate(()=>window.__controls.changeTrack('test-2'));assert.match(await ep.locator('.modal-subtitle').textContent(),/track changed/i);assert.equal(await el(ep,'editor-save').isDisabled(),true);assert.equal(await el(ep,'editor-insert-time').isDisabled(),true);assert.equal(await field(ep,'text').inputValue(),'Original stale draft');await cancelEditor(ep);await openEditor(ep);assert.equal(await field(ep,'title').inputValue(),'Synthetic test-2');
});
await check('Editor in-flight identity switch never applies wrong-track response',async()=>{
 await field(ep,'text').fill('[00:00.000]Original race fixture');await ep.evaluate(()=>window.__controls.holdEditor());
 try {
   await call(ep,'editor-save:test-2',()=>click(ep,'studio','editor-save'));
   // The native call can start before the pointer-release render updates the
   // button. Wait for the actual disabled saving state, not a fixed sleep.
   await ep.waitForFunction(()=>document.querySelector('[data-action="editor-save"]')?.disabled===true);
   assert.equal(await el(ep,'editor-save').isDisabled(),true);
   await ep.evaluate(()=>{window.__controls.changeTrack('test-3');window.__controls.releaseEditor();});
   await ep.locator('[role="alert"]').waitFor({state:'visible'});
   await ep.waitForFunction(()=>{const save=document.querySelector('[data-action="editor-save"]'),cancel=document.querySelector('.modal-footer [data-action="close-modal"]');return save?.disabled===true&&cancel?.disabled===false;});
   assert.equal(await el(ep,'editor-save').isDisabled(),true);assert.equal(await field(ep,'text').inputValue(),'[00:00.000]Original race fixture');assert.notEqual(await ep.evaluate(()=>window.__controls.lastEditorSave?.identity),'test-2');
   await cancelEditor(ep);await openEditor(ep);assert.equal(await field(ep,'title').inputValue(),'Synthetic test-3');await cancelEditor(ep);
 }finally{await ep.evaluate(()=>window.__controls.releaseEditor());}
});
await check('Folder validates absolute synthetic path, persists, cancels and clears',async()=>{
 const dialog=ep.locator('[role="dialog"][aria-label="Local lyrics folder"]');
 await click(ep,'studio','open-folder');await dialog.waitFor({state:'visible'});await inventory(ep,'studio');
 const folderField=field(ep,'folder');await folderField.fill('relative-folder');tested.add('studio:editorField:folder');
 await click(ep,'studio','folder-save');await ep.locator('[role="alert"]').waitFor({state:'visible'});assert.equal(await dialog.isVisible(),true);assert.equal(await folderField.inputValue(),'relative-folder');
 const valid='C:\\Afterglow-QA\\SyntheticOnly';await folderField.fill(valid);await click(ep,'studio','folder-save');await dialog.waitFor({state:'detached'});await waitState(ep,'lyricFolderPath',valid);
 await click(ep,'studio','open-folder');assert.equal(await folderField.inputValue(),valid);await folderField.fill('C:\\Uncommitted-QA');await click(ep,'studio','close-modal',ep.locator('.modal-footer [data-action="close-modal"]'));await waitState(ep,'lyricFolderPath',valid);
 await click(ep,'studio','open-folder');await folderField.fill('');await click(ep,'studio','folder-save');await dialog.waitFor({state:'detached'});await waitState(ep,'lyricFolderPath','');
});
await check('Live Import file chooser opens synthetic LRC draft and Cancel does not apply',async()=>{
 const prior=await ep.evaluate(()=>window.__controls.lastEditorSave);const lyrics='[00:00.000]Original import fixture\n[00:07.000]Another original fixture';
 const [choose]=await Promise.all([ep.waitForEvent('filechooser'),click(ep,'studio','import-lyrics')]);
 await choose.setFiles({name:'fixture.lrc',mimeType:'text/plain',buffer:Buffer.from(lyrics)});tested.add('studio:lyricsImportFile:');await ep.locator('[role="dialog"][aria-label="LRC Editor"]').waitFor({state:'visible'});assert.equal(await field(ep,'text').inputValue(),lyrics);assert.deepEqual(await ep.evaluate(()=>window.__controls.lastEditorSave),prior);await cancelEditor(ep);
 await openEditor(ep);assert.notEqual(await field(ep,'text').inputValue(),lyrics);await cancelEditor(ep);
 const [choose2]=await Promise.all([ep.waitForEvent('filechooser'),click(ep,'studio','import-lyrics')]);await choose2.setFiles({name:'fixture.lrc',mimeType:'text/plain',buffer:Buffer.from(lyrics)});await ep.locator('[role="dialog"][aria-label="LRC Editor"]').waitFor({state:'visible'});
 await call(ep,'editor-save:test-3',()=>click(ep,'studio','editor-save'));await ep.locator('[role="dialog"][aria-label="LRC Editor"]').waitFor({state:'detached'});assert.equal(await ep.evaluate(()=>window.__controls.lastEditorSave.text),lyrics);
});await check('Import wrong extension and oversized synthetic file rejected without editor or save',async()=>{
 const before=await ep.evaluate(()=>window.__controls.lastEditorSave);
 for(const [name,buffer,err] of [['fixture.bin',Buffer.from('original synthetic test'),/Select an .lrc or .txt/i],['fixture.lrc',Buffer.alloc(256*1024+1,65),/256 KiB/i]]){
   const [choose]=await Promise.all([ep.waitForEvent('filechooser'),click(ep,'studio','import-lyrics')]);await choose.setFiles({name,mimeType:'text/plain',buffer});await ep.waitForFunction(()=>document.querySelector('.status-pill-text')?.textContent.includes('Import lyrics'));assert.match(await ep.locator('.status-pill-text').textContent(),err);assert.equal(await ep.locator('[role="dialog"][aria-label="LRC Editor"]').count(),0);
 }
 assert.deepEqual(await ep.evaluate(()=>window.__controls.lastEditorSave),before);
});await ep.close();
for(const width of [820,1120,1600])await check('Editor modal reachable and contained at '+width+'px',async()=>{
 let q=await make('studio');try{await q.setViewportSize({width,height:width===820?650:825});await q.evaluate(()=>window.__controls.live());await q.waitForTimeout(150);await openEditor(q);
 const dialog=q.locator('[role="dialog"][aria-label="LRC Editor"]');let b=await dialog.boundingBox();assert.ok(b&&b.x>=-.5&&b.x+b.width<=width+.5,'modal horizontally clipped');
 for(const target of [field(q,'title'),field(q,'artist'),field(q,'text'),el(q,'editor-insert-time'),el(q,'editor-save'),q.locator('.modal-footer [data-action="close-modal"]')]){
   await target.scrollIntoViewIfNeeded();let r=await target.boundingBox();assert.ok(r&&r.width>0&&r.height>0&&r.x>=-.5&&r.x+r.width<=width+.5,'control clipped horizontally');
 }
 await field(q,'text').fill('Viewport synthetic draft');await cancelEditor(q);await click(q,'studio','open-folder');const folderDialog=q.locator('[role="dialog"][aria-label="Local lyrics folder"]');let fb=await folderDialog.boundingBox();assert.ok(fb&&fb.x>=-.5&&fb.x+fb.width<=width+.5,'folder modal horizontally clipped');await field(q,'folder').fill('C:\\QA-Viewport');await click(q,'studio','close-modal',q.locator('.modal-footer [data-action="close-modal"]'));await folderDialog.waitFor({state:'detached'});
 }finally{await q.close()}
});

let settings=await make('settings');await inventory(settings,'settings');
for(const [a,k] of [['theme','appTheme'],['placement','overlayPlacement']])await selectAll(settings,'settings',a,k);
for(const [a,k] of [['text-scale','textScale'],['overlay-opacity','overlayOpacity']])await range(settings,'settings',a,k);
for(const [a,k] of [['overlay-enabled','overlayEnabled'],['overlay-top','overlayAlwaysOnTop'],['lrclib','lrclibEnabled'],['ovh','lyricsOvhEnabled'],['isrc','isrcEnrichmentEnabled'],['offline','offlineOnlyMode'],['keep-awake','keepAwake']])await toggle(settings,'settings',a,k);
await check('Preferences displays checkboxes',async()=>{let l=settings.locator('[data-display-id="display-b"]');await l.click();await waitState(settings,'displayIDs',['display-a','display-b']);tested.add('settings:displayId:display-b');await settings.locator('[data-display-id="display-a"]').click();await waitState(settings,'displayIDs',['display-b']);tested.add('settings:displayId:display-a')});
for(const acct of ['musixmatch.apiKey','cider.appToken'])await check('Preferences synthetic credential save/clear '+acct,async()=>{await settings.locator('[data-cred-input="'+acct+'"]').fill('fake-qa-only');tested.add('settings:credInput:'+acct);await call(settings,'cred-save:'+acct,()=>settings.locator('[data-cred-save="'+acct+'"]').click());tested.add('settings:credSave:'+acct);await call(settings,'cred-clear:'+acct,()=>settings.locator('[data-cred-clear="'+acct+'"]').click());tested.add('settings:credClear:'+acct)});
await check('Preferences reset defaults',async()=>await call(settings,'reset',()=>click(settings,'settings','reset')));
await check('Preferences both close buttons',async()=>{for(const l of await settings.locator('[data-action="close"]').all())await call(settings,'settings-close',()=>click(settings,'settings','close',l))});await settings.close();
let cinema=await make('cinema');await inventory(cinema,'cinema');
for(const [a,k] of [['prev','cycle:-1'],['next','cycle:1']])await check('Cinema '+a,async()=>await call(cinema,k,()=>click(cinema,'cinema',a)));
await check('Cinema sample and live play/pause',async()=>{await click(cinema,'cinema','toggle');await cinema.waitForFunction(()=>document.querySelector('[data-action="toggle"]')?.textContent==='Pause');await click(cinema,'cinema','toggle');await cinema.waitForFunction(()=>document.querySelector('[data-action="toggle"]')?.textContent==='Play');await cinema.evaluate(()=>window.__controls.live());await call(cinema,'toggle',()=>click(cinema,'cinema','toggle'))});
await check('Cinema shader button complete Auto/10 slots cycle',async()=>{for(let i=0;i<11;i++){await click(cinema,'cinema','shader');await cinema.waitForTimeout(40)}assert.match(await cinema.locator('[data-cinema-shader-status]').textContent(),/AUTO/)});
await check('Cinema keyboard shortcuts',async()=>{await call(cinema,'cycle:-1',()=>cinema.keyboard.press('ArrowLeft'));await call(cinema,'cycle:1',()=>cinema.keyboard.press('ArrowRight'));await call(cinema,'toggle',()=>cinema.keyboard.press('Space'));await cinema.keyboard.press('S');await cinema.keyboard.press('Shift+S');await cinema.evaluate(()=>window.__controls.setSettings({selectedEngine:'Presets',autoDirectorEnabled:true}));await cinema.keyboard.press('A');await waitState(cinema,'autoDirectorEnabled',false);await call(cinema,'exit',()=>cinema.keyboard.press('Escape'))});await cinema.close();
cinema=await make('cinema');await check('Cinema Exit button',async()=>await call(cinema,'exit',()=>click(cinema,'cinema','exit')));await cinema.close();
const floating=await make('floating');await inventory(floating,'floating');await check('Floating close and sole drag region',async()=>{assert.equal(await floating.locator('[data-tauri-drag-region]').count(),1);tested.add('floating:tauriDragRegion:');await call(floating,'floating-close',()=>click(floating,'floating','close'))});await floating.close();
const overlay=await make('overlay');await inventory(overlay,'overlay');await check('Overlay has no interactive controls and stage pointer-events:none',async()=>{assert.equal(await overlay.locator('button,input,select,[data-action]').count(),0);assert.equal(await overlay.locator('.ag-stage-host').evaluate(x=>getComputedStyle(x).pointerEvents),'none')});await overlay.close();
}finally{await browser.close();const summary={passed:results.filter(x=>x.pass).length,failed:results.filter(x=>!x.pass),seen:[...seen].sort(),tested:[...tested].sort(),deliberateDisabled:[...deliberateDisabled].sort(),untested:[...seen].filter(x=>!tested.has(x)&&!deliberateDisabled.has(x)).sort(),pageErrors:errors};console.log('SUMMARY',JSON.stringify(summary));if(summary.failed.length||summary.untested.length||summary.pageErrors.length)process.exitCode=1;}
})().catch(e=>{console.error(e);process.exitCode=1});
