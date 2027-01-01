const { chromium }=require(process.env.PLAYWRIGHT_MODULE_PATH || 'playwright');
const fs=require('node:fs');
const path=require('node:path');
const ui=path.resolve(__dirname,'..');
const assert=require('node:assert/strict');
const css=['tokens','studio','windows'].map(f=>fs.readFileSync(path.join(ui,'src','styles',f+'.css'),'utf8')).join('\n');
(async()=>{
const browser=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM_EXECUTABLE_PATH||undefined,args:process.env.CHROMIUM_ARGS?JSON.parse(process.env.CHROMIUM_ARGS):[]});
const context=await browser.newContext({viewport:{width:1240,height:825}});
const results=[]; const check=async (name,fn)=>{try{await fn();results.push({name,pass:true});console.log("PASS",name);}catch(e){results.push({name,pass:false,error:String(e)});console.log("FAIL",name,String(e));}};
const makePage=async(view='studio')=>{const page=await context.newPage(); await page.setContent('<html><body><div id="app"></div></body></html>'); await page.evaluate(view=>{globalThis.__fixtureView=view},view); page.setDefaultTimeout(6000);page.on("pageerror",e=>console.log("PAGE ERROR",e.message));await page.evaluate(()=>{const original=HTMLCanvasElement.prototype.getContext;HTMLCanvasElement.prototype.getContext=function(type,...args){if(type.startsWith("webgl"))throw new Error("Main-thread WebGL is prohibited in interactive views");return original.call(this,type,...args)}});await page.addStyleTag({content:css}); await page.addScriptTag({path:path.join(ui,'node_modules','.cache','afterglow-browser-controls.js')});return page;};
const visibleAction=(page,a)=>page.locator('[data-action="'+a+'"]:visible').first();
const library=page=>page.locator('#studio-library');
const controls=page=>page.locator('#studio-controls');
async function closeLibrary(page){
  if(await library(page).isVisible()){
    await visibleAction(page,'close-sidebar').click();
    await library(page).waitFor({state:'hidden'});
  }
}
async function closeControls(page){
  if(await controls(page).isVisible()){
    await visibleAction(page,'close-inspector').click();
    await controls(page).waitFor({state:'hidden'});
  }
}
async function openLibrary(page){
  if(await library(page).isVisible())return;
  await closeControls(page);
  await visibleAction(page,'toggle-sidebar').click();
  await library(page).waitFor({state:'visible'});
}
async function openControls(page){
  if(await controls(page).isVisible())return;
  await closeLibrary(page);
  await visibleAction(page,'toggle-inspector').click();
  await controls(page).waitFor({state:'visible'});
}
try {
const p=await makePage();
const action=(a)=>visibleAction(p,a);
const wait=()=>p.waitForTimeout(100);
const calls=()=>p.evaluate(()=>globalThis.__controls.calls);
await check('Studio starts CPU-first and explicit shader selection leaves controls usable',async()=>{
  await p.waitForTimeout(150);
  assert.equal(await p.locator('.ag-stage-webgl').count(),0);
  assert.equal(await p.locator('.ag-stage-canvas2d').count(),1);
  await openControls(p);
  await action('select-shader').selectOption('0');
  // Workers are created on the next rendered frame, not synchronously on
  // input: await the actual canvas even on a heavily scheduled CI browser.
  await p.locator('.ag-stage-webgl').waitFor({state:'attached',timeout:10000});
  assert.equal(await p.locator('.ag-stage-webgl').count(),1);
  await closeControls(p);
  assert.equal(await action('toggle-cinema').isEnabled(),true);
  await openControls(p);
  await action('select-shader').selectOption('-1');await wait();
  assert.equal(await p.locator('.ag-stage-webgl').count(),0);
  await action('select-shader').selectOption('-2');await wait();
  assert.equal(await p.locator('.ag-stage-webgl').count(),0);
  await closeControls(p);
});
await check('sample play and pause',async()=>{await action('toggle-preview').click();await wait();assert.match(await action('toggle-preview').getAttribute('aria-label'),/Pause/);await action('toggle-preview').click();await wait();assert.match(await action('toggle-preview').getAttribute('aria-label'),/Play/);});
await check('wide sidebar manually closed survives wide resize',async()=>{await openLibrary(p);await closeLibrary(p);assert.equal(await library(p).isVisible(),false);await p.setViewportSize({width:1280,height:820});await wait();assert.equal(await library(p).isVisible(),false);await openLibrary(p);assert.equal(await library(p).isVisible(),true);});
await check('sidebar click survives incoming async event between press and release',async()=>{await openLibrary(p);const details=library(p).locator('.style-list-details');if(!await details.evaluate(el=>el.open))await details.locator('summary').click();const item=details.locator('[data-style="Fisheye"]');await item.scrollIntoViewIfNeeded();const box=await item.boundingBox();assert.ok(box);await p.mouse.move(box.x+box.width/2,box.y+box.height/2);await p.mouse.down();await p.evaluate(()=>globalThis.__controls.audioEvent());assert.equal(await item.count(),1);await p.mouse.up();await wait();assert.match(await p.locator('.stage-footer [data-action="open-stage-library"]').textContent(),/Fisheye/);});
await check('rapid navigation saves are serialized',async()=>{await p.evaluate(()=>globalThis.__controls.setDelay(100));await openLibrary(p);await library(p).locator('[data-style="Ship"]:visible').first().click();await p.locator('#studio-library [data-engine="Flow"]').click();await p.waitForTimeout(300);let s=await p.evaluate(()=>globalThis.__controls.settings);assert.equal(s.selectedStyle,'Ship');assert.equal(s.selectedEngine,'Flow');await p.evaluate(()=>globalThis.__controls.setDelay(0));});
await check('Studio overlay checkbox saves enabled and disabled state',async()=>{
  await openControls(p);
  const toggle=action('toggle-overlay');
  await toggle.check();
  await p.waitForFunction(()=>globalThis.__controls.settings.overlayEnabled===true);
  await toggle.uncheck();
  await p.waitForFunction(()=>globalThis.__controls.settings.overlayEnabled===false);
});
await check('floating, settings and fullscreen navigation',async()=>{
  await closeControls(p);await closeLibrary(p);await action('toggle-floating').click();await wait();await openControls(p);await controls(p).locator('[data-action="open-settings"]').click();await wait();await closeControls(p);
  await action('show-listening').click();await action('toggle-cinema').click();
  await p.waitForFunction(()=>globalThis.__controls.windows.studioFullscreen===true);
  assert.equal((await calls()).filter(x=>x==='cinema').length,0,'Listening Fullscreen opened a separate Cinema');
  await action('toggle-immersive').click();await p.waitForFunction(()=>document.querySelector('.studio-root')?.getAttribute('data-studio-view')==='immersive');
  assert.equal(await p.evaluate(()=>globalThis.__controls.windows.studioFullscreen),true);
  await action('toggle-cinema').click();await p.waitForFunction(()=>globalThis.__controls.windows.studioFullscreen===false);
  await action('toggle-cinema').click();await p.waitForFunction(()=>globalThis.__controls.windows.cinemaOpen===true);
  await action('toggle-cinema').click();await p.waitForFunction(()=>globalThis.__controls.windows.cinemaOpen===false);
  await action('show-listening').click();
  const c=await calls();for(const k of ['floating','settings','studio-fullscreen:true','studio-fullscreen:false','cinema'])assert.ok(c.includes(k),k);
});
await check('narrow sidebar drawer opens and selects a style',async()=>{await p.setViewportSize({width:820,height:750});await wait();await closeLibrary(p);await openLibrary(p);assert.equal(await library(p).isVisible(),true);await library(p).locator('[data-style="Fisheye"]:visible').first().click();await p.waitForFunction(()=>globalThis.__controls.settings.selectedStyle==='Fisheye');assert.equal(await library(p).isVisible(),true);await closeLibrary(p);assert.equal(await library(p).isVisible(),false);});
await check('live play/pause, previous and next',async()=>{await p.setViewportSize({width:1280,height:825});await wait();await p.evaluate(()=>globalThis.__controls.live());await wait();const toggle=p.locator('.transport-play');await toggle.click();await wait();assert.equal(await toggle.getAttribute('aria-label'),'Pause');await toggle.click();await wait();assert.equal(await toggle.getAttribute('aria-label'),'Play');await action('player-prev').click();await action('player-next').click();await openControls(p);await action('player-refresh').click();await closeControls(p);const c=await calls();for(const k of ['toggle','previous','next','refresh'])assert.ok(c.includes(k),k);});
await check('seek scrubber is not reset by an incoming clock tick',async()=>{
  const range=action('scrub-preview'); const box=await range.boundingBox(); assert.ok(box);
  await p.mouse.move(box.x+box.width*.65,box.y+box.height/2); await p.mouse.down();
  await p.mouse.move(box.x+box.width*.83,box.y+box.height/2);
  const before=await range.inputValue();await p.evaluate(()=>globalThis.__controls.tick());assert.equal(await range.inputValue(),before);
  await p.mouse.up();await wait();assert.ok((await calls()).some(x=>x.startsWith("seek:")));
});
await check('media errors appear, unsupported capabilities disabled',async()=>{await p.evaluate(()=>globalThis.__controls.setFail(true));await p.locator('.transport-play').click();await wait();assert.match(await p.locator('.status-pill-text').textContent(),/simulated player refusal/);await p.evaluate(()=>{globalThis.__controls.setFail(false);globalThis.__controls.error();});await wait();assert.match(await p.locator('.status-pill-text').textContent(),/Player denied/);await p.evaluate(()=>globalThis.__controls.noSeek());await wait();assert.equal(await action('player-next').isDisabled(),true);assert.equal(await action('player-prev').isDisabled(),true);assert.equal(await action('scrub-preview').isDisabled(),true);});
await check('existing artwork controls persist source and position',async()=>{
  await openControls(p);
  await action('bg-source').selectOption('Color Theme');await wait();
  await action('bg-position').selectOption('Top');await wait();
  let s=await p.evaluate(()=>globalThis.__controls.settings);assert.equal(s.backgroundSourceMode,'Color Theme');assert.equal(s.backgroundPosition,'Top');
});
await check('automatic director switches persist without overriding manual visual selection',async()=>{
  await openLibrary(p);await library(p).locator('[data-engine="Presets"]').click();await wait();await openControls(p);
  await action('toggle-auto-preset').uncheck();await wait();assert.equal(await p.evaluate(()=>globalThis.__controls.settings.autoDirectorEnabled),false);
  await openLibrary(p);await library(p).locator('[data-engine="Motion 30"]').click();await wait();await openControls(p);
  await action('toggle-auto-motion').uncheck();await action('toggle-semantic').uncheck();await wait();
  const s=await p.evaluate(()=>globalThis.__controls.settings);assert.equal(s.autoMotionDirector,false);assert.equal(s.semanticMotionEnabled,false);
});
await p.close();
const cinema=await makePage('cinema');const caction=a=>cinema.locator('[data-action="'+a+'"]').first();
await check('cinema CPU default and explicit Shader cycle returns to Auto',async()=>{
  await cinema.waitForTimeout(150);
  assert.equal(await cinema.locator('.ag-stage-webgl').count(),0);
  assert.match(await cinema.locator('[data-cinema-shader-status]').textContent(),/SHADER AUTO · CPU/);
  await caction('shader').click();
  await cinema.waitForTimeout(100);
  assert.match(await cinema.locator('[data-cinema-shader-status]').textContent(),/SHADER 0:/);
  assert.equal(await cinema.locator('.ag-stage-webgl').count(),1);
  await cinema.keyboard.press('Shift+S');
  await cinema.waitForTimeout(100);
  assert.match(await cinema.locator('[data-cinema-shader-status]').textContent(),/SHADER AUTO · CPU/);
  assert.equal(await cinema.locator('.ag-stage-webgl').count(),0);
});
await check('cinema sample toggle and next/previous visuals',async()=>{
  await caction('toggle').click();await cinema.waitForTimeout(100);assert.equal(await caction('toggle').textContent(),'Pause');
  await caction('toggle').click();await cinema.waitForTimeout(100);assert.equal(await caction('toggle').textContent(),'Play');
  await caction('next').click();await cinema.waitForTimeout(100);assert.match(await cinema.locator('.cinema-top-bar').textContent(),/Fisheye/);
  await caction('prev').click();await cinema.waitForTimeout(100);assert.match(await cinema.locator('.cinema-top-bar').textContent(),/Ship/);
  await cinema.evaluate(()=>globalThis.__controls.live());await cinema.waitForTimeout(100);
  await caction('toggle').click();await cinema.waitForTimeout(100);assert.equal(await caction('toggle').textContent(),'Pause');
});
await cinema.close();
for (const method of ['Escape','Exit button']) {
  const page=await makePage('cinema');
  await check('cinema '+method+' remains available during a pending player command',async()=>{
    await page.evaluate(()=>{globalThis.__controls.live();globalThis.__controls.setDelay(1000);});
    await page.locator('[data-action="toggle"]').click();
    const pending=await page.evaluate(()=>({calls:globalThis.__controls.calls.slice(),playing:globalThis.__controls.app.livePlayback.isPlaying}));
    assert.ok(pending.calls.includes('toggle'));
    assert.equal(pending.playing,false);
    if(method==='Escape')await page.keyboard.press('Escape');
    else await page.locator('[data-action="exit"]').click();
    await page.waitForFunction(()=>globalThis.__controls.calls.includes('exit'));
    const result=await page.evaluate(()=>({calls:globalThis.__controls.calls.slice(),playing:globalThis.__controls.app.livePlayback.isPlaying}));
    assert.equal(result.playing,false,'must exit before the delayed media command completes');
    assert.equal(result.calls.filter(x=>x==='exit').length,1);
  });
  await page.close();
}
const floating=await makePage('floating');
await check('floating sample advances while shared preview is playing',async()=>{
  await floating.evaluate(()=>globalThis.__controls.preview(true,3.9));
  await floating.waitForTimeout(400);assert.equal(await floating.locator('.floating-lyric').textContent(),'A second fixture');
  await floating.evaluate(()=>globalThis.__controls.preview(false,0.1));
  await floating.waitForTimeout(100);assert.equal(await floating.locator('.floating-lyric').textContent(),'A synthetic test');
});
await check('floating drag handle and close button survive lyric changes',async()=>{
  const handle=floating.locator('.floating-drag-handle[data-tauri-drag-region]');
  assert.equal(await handle.count(),1);
  assert.equal(await floating.locator('.floating-card[data-tauri-drag-region]').count(),0);
  await floating.evaluate(()=>{globalThis.__originalDrag=document.querySelector('.floating-drag-handle');globalThis.__originalClose=document.querySelector('.floating-close');globalThis.__controls.preview(true,3.9);});
  await floating.waitForFunction(()=>document.querySelector('.floating-lyric')?.textContent==='A second fixture');
  assert.equal(await floating.evaluate(()=>globalThis.__originalDrag===document.querySelector('.floating-drag-handle')&&globalThis.__originalClose===document.querySelector('.floating-close')),true);
  await floating.locator('.floating-close').click();
  await floating.waitForFunction(()=>globalThis.__controls.calls.includes('floating-close'));
});
await floating.close();
const overlay=await makePage('overlay');
await check('overlay sample shares the preview anchor',async()=>{
  // Measure the actual monotonic anchor rather than assume a 400ms timer
  // means a new rAF has already painted under host scheduler contention.
  await overlay.evaluate(()=>{globalThis.__overlaySampleStart=performance.now();globalThis.__controls.preview(true,3.9);});
  await overlay.waitForFunction(()=>{const app=globalThis.__controls.app,pos=app.stageHost.lastFrameInput?.positionSecs,anchor=app.previewClock.position();return pos>4&&Math.abs(anchor-pos)<.25&&Math.abs(anchor-(3.9+(performance.now()-globalThis.__overlaySampleStart)/1000))<.1;});
  await overlay.evaluate(()=>globalThis.__controls.preview(false,2));
  await overlay.waitForFunction(()=>globalThis.__controls.app.stageHost.lastFrameInput?.positionSecs===2);
  assert.equal(await overlay.evaluate(()=>globalThis.__controls.app.previewClock.position()),2);
});
await overlay.close();
for (const view of ['studio','cinema','floating','overlay']) {
  const page=await makePage(view);
  await check(view+' compact playback ticks preserve surface and obey metadata version',async()=>{
    await page.waitForFunction(()=>globalThis.__controls.playbackReads===1);
    const results=await page.evaluate(()=>{
      const c=globalThis.__controls;
      const current=()=>viewName==='studio'?c.app.state.livePlayback:c.app.livePlayback;
      // View name is installed by makePage before the fixture boots.
      const viewName=globalThis.__fixtureView;
      c.live();
      const snap=current().snapshot;
      const art='data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+a3xYAAAAASUVORK5CYII=';
      const first={...current(),seq:10,metadataSeq:10,isPlaying:true,
        snapshot:{...snap,isPlaying:true,playbackStatus:'Playing',artworkDataUrl:art}};
      c.emitPlaybackFull(first);
      const surface=document.querySelector('#app').firstElementChild;
      const original=current().snapshot;
      c.emitPlaybackTick({seq:13,metadataSeq:12,positionSecs:99,durationSecs:30});
      const early=current().seq===10;
      c.emitPlaybackTick({seq:11,metadataSeq:10,positionSecs:7.1,durationSecs:30});
      const accepted=current().seq===11&&current().positionSecs===7.1&&current().snapshot===original&&
        current().snapshot.artworkDataUrl===art&&document.querySelector('#app').firstElementChild===surface;
      c.emitPlaybackTick({seq:11,metadataSeq:10,positionSecs:99,durationSecs:30});
      const dup=current().positionSecs===7.1;
      const newTrack={...first,seq:12,metadataSeq:12,activeIdentity:'test-2',positionSecs:2,
        snapshot:{...first.snapshot,sessionIdentity:'test-2',title:'Synthetic track B',canSeek:false}};
      c.emitPlaybackFull(newTrack);
      c.emitPlaybackTick({seq:14,metadataSeq:10,positionSecs:99,durationSecs:30});
      const oldTick=current().seq===12&&current().positionSecs===2;
      c.emitPlaybackTick({seq:15,metadataSeq:12,positionSecs:2.1,durationSecs:30});
      const newTick=current().seq===15&&current().positionSecs===2.1&&current().snapshot===newTrack.snapshot&&!current().snapshot.canSeek;
      c.emitPlaybackFull(first);
      const oldFull=current().seq===15&&current().activeIdentity==='test-2';
      c.emitPlaybackFull({...newTrack,seq:16,metadataSeq:16,positionSecs:2.2,isPlaying:false});
      c.emitPlaybackTick({seq:17,metadataSeq:16,positionSecs:3,durationSecs:30});
      const pause=current().seq===16&&current().positionSecs===2.2&&!current().isPlaying;
      return {early,accepted,dup,oldTick,newTick,oldFull,pause};
    });
    for(const [name,passed] of Object.entries(results))assert.equal(passed,true,view+' '+name);
    assert.equal(await page.evaluate(()=>globalThis.__controls.playbackReads),1);
  });
  await page.close();
}
const faulty=await makePage('studio');
await check('Studio navigation and settings persistence survive a throwing Liquid Morph renderer',async()=>{
  await openLibrary(faulty);await library(faulty).locator('[data-engine="Presets"]').first().click();
  await faulty.waitForFunction(()=>globalThis.__controls.settings.selectedEngine==='Presets');
  await faulty.evaluate(()=>{
    const c=globalThis.__controls, stage=c.app.stageHost, draw=stage.renderFrame;
    stage.renderFrame=function(...args){
      if(c.app.state.settings.selectedPreset==='Liquid Morph')throw new Error('Synthetic renderer failure');
      return draw.apply(this,args);
    };
  });
  await faulty.locator('[data-action="select-preset"][data-id="Liquid Morph"]').first().click();
  await faulty.waitForFunction(()=>globalThis.__controls.settings.selectedPreset==='Liquid Morph');
  await faulty.locator('[data-action="select-preset"][data-id="Glitch Distortion"]').first().click();
  await faulty.waitForFunction(()=>globalThis.__controls.settings.selectedPreset==='Glitch Distortion');
  await closeLibrary(faulty);
  await openLibrary(faulty);
  await closeLibrary(faulty);
  assert.equal(await faulty.evaluate(()=>globalThis.__controls.app.pendingSettingsWrites),0);
});
await faulty.close();
const settingsView=await makePage('settings');
await check('Preferences opacity drag stays mounted, live label tracks input, one save commits',async()=>{
  const opacity=settingsView.locator('[data-action="overlay-opacity"]');
  await opacity.scrollIntoViewIfNeeded();
  const bounds=await opacity.boundingBox();assert.ok(bounds);
  const before=await settingsView.evaluate(()=>globalThis.__controls.settingsSaves);
  await settingsView.evaluate(()=>{globalThis.__originalOpacity=document.querySelector('[data-action="overlay-opacity"]');});
  await settingsView.mouse.move(bounds.x+bounds.width*.95,bounds.y+bounds.height*.5);
  await settingsView.mouse.down();
  await settingsView.mouse.move(bounds.x+bounds.width*.25,bounds.y+bounds.height*.5,{steps:6});
  assert.equal(await settingsView.evaluate(()=>globalThis.__originalOpacity===document.querySelector('[data-action="overlay-opacity"]')),true);
  assert.equal(await settingsView.evaluate(()=>globalThis.__controls.settingsSaves),before);
  const selected=Number(await opacity.inputValue());
  assert.match(await settingsView.locator('[data-opacity-label]').textContent(),new RegExp(String(Math.round(selected*100))+'%'));
  await settingsView.mouse.up();
  await settingsView.waitForFunction(v=>globalThis.__controls.settings.overlayOpacity===v,selected);
  assert.equal(await settingsView.evaluate(()=>globalThis.__controls.settingsSaves),before+1);
});
await check('Preferences writes serialize, preserve password typing/focus and report refusal without wedging',async()=>{
  await settingsView.evaluate(()=>globalThis.__controls.setDelay(125));
  await settingsView.locator('[data-action="theme"]').selectOption('Light');
  await settingsView.locator('[data-action="placement"]').selectOption('Top');
  await settingsView.waitForFunction(()=>globalThis.__controls.settings.appTheme==='Light'&&globalThis.__controls.settings.overlayPlacement==='Top');
  await settingsView.evaluate(()=>globalThis.__controls.setDelay(0));
  const password=settingsView.locator('[data-cred-input="musixmatch.apiKey"]');
  await password.fill('synthetic fixture token');
  await settingsView.evaluate(()=>globalThis.__controls.emitSettings());
  assert.equal(await password.inputValue(),'synthetic fixture token');
  assert.equal(await password.evaluate(el=>document.activeElement===el),true);
  await settingsView.locator('[data-cred-save="musixmatch.apiKey"]').click();
  await settingsView.waitForFunction(()=>globalThis.__controls.calls.includes('credential-save:musixmatch.apiKey'));
  await settingsView.waitForFunction(()=>document.querySelector('[data-cred-input="musixmatch.apiKey"]').value==='');
  await settingsView.evaluate(()=>globalThis.__controls.setFailSettings(true));
  // A rejected optimistic checkbox is deliberately reverted immediately;
  // click rather than Playwright.check, which asserts it stays checked.
  await settingsView.locator('[data-action="keep-awake"]').click();
  await settingsView.locator('[role="alert"]').waitFor();
  assert.match(await settingsView.locator('[role="alert"]').textContent(),/synthetic settings refusal/);
  assert.equal(await settingsView.locator('[data-action="keep-awake"]').isChecked(),false);
  await settingsView.evaluate(()=>globalThis.__controls.setFailSettings(false));
  await settingsView.locator('[data-action="keep-awake"]').check();
  await settingsView.waitForFunction(()=>globalThis.__controls.settings.keepAwake===true);
  await settingsView.locator('[data-action="reset"]').click();
  await settingsView.waitForFunction(()=>globalThis.__controls.settings.keepAwake===false);
  await settingsView.locator('[data-action="close"]').last().click();
  await settingsView.waitForFunction(()=>globalThis.__controls.calls.includes('settings-close'));
});
await settingsView.close();
const flowPage=await makePage('studio');
await check('Flow toggle changes the actual engine and scene-specific controls are only active where supported',async()=>{
  await openLibrary(flowPage);await library(flowPage).locator('[data-engine="Flow"]').first().click();await openControls(flowPage);
  await flowPage.waitForFunction(()=>globalThis.__controls.settings.selectedEngine==='Flow'&&globalThis.__controls.settings.flowLyricsEnabled);
  const flow=flowPage.locator('[data-action="toggle-flow"]');
  assert.equal(await flow.getAttribute('aria-pressed'),'true');
  await flow.click();
  await flowPage.waitForFunction(()=>globalThis.__controls.settings.selectedEngine==='Kinetic'&&!globalThis.__controls.settings.flowLyricsEnabled);
  assert.equal(await flow.getAttribute('aria-pressed'),'false');
  assert.equal(await flowPage.locator('[data-action="motion-mat"]').count(),0);
  assert.equal(await flowPage.locator('[data-action="toggle-ambient"]').count(),0);
  await openLibrary(flowPage);await library(flowPage).locator('[data-engine="Presets"]').first().click();await openControls(flowPage);
  await flowPage.waitForFunction(()=>globalThis.__controls.settings.selectedEngine==='Presets');
  assert.equal(await flowPage.locator('[data-action="toggle-ambient"]').count(),1);
  await flow.click();
  await flowPage.waitForFunction(()=>globalThis.__controls.settings.selectedEngine==='Presets'&&globalThis.__controls.settings.flowLyricsEnabled);
  assert.equal(await flowPage.locator('[data-action="toggle-ambient"]').count(),0);
  await flow.click();
  await flowPage.waitForFunction(()=>globalThis.__controls.settings.selectedEngine==='Presets'&&!globalThis.__controls.settings.flowLyricsEnabled);
  assert.equal(await flowPage.locator('[data-action="toggle-ambient"]').count(),1);
});
await flowPage.close();
const editor=await makePage('studio');
await check('LRC editor opens sample read-only, preserves live draft, inserts timestamp, saves and applies',async()=>{
  const open=editor.locator('[data-action="open-editor"]');
  await openControls(editor);await open.click();
  assert.equal(await editor.locator('[data-action="editor-save"]').isDisabled(),true);
  assert.match(await editor.locator('[data-editor-field="text"]').inputValue(),/synthetic test/);
  await editor.getByRole('button',{name:'Cancel'}).click();
  await editor.waitForFunction(()=>!document.querySelector('.modal-sheet[role="dialog"]'));
  await editor.evaluate(()=>{
    const c=globalThis.__controls;c.live();
    c.emitLyrics({status:'found',trackIdentity:'test-1',document:{
      title:'Synthetic Track',artist:'QA',sourceName:'fixture',timing:'word',lines:[
        {start:1.25,text:'First fixture',words:[{text:'First',start:1.25,end:1.7},{text:'fixture',start:1.7,end:2.2}]},
      ]},instrumental:false,diagnostics:null,error:null});
  });
  await openControls(editor);await open.click();
  const title=editor.locator('[data-editor-field="title"]');
  const artist=editor.locator('[data-editor-field="artist"]');
  const body=editor.locator('[data-editor-field="text"]');
  assert.equal(await body.inputValue(),'[00:01.250]<00:01.250>First <00:01.700>fixture');
  await title.fill('Synthetic edited title');
  await artist.fill('Synthetic edited artist');
  await body.fill('Synthetic custom line');
  await body.evaluate(el=>el.setSelectionRange(3,3));
  await editor.evaluate(()=>globalThis.__controls.emitSettings());
  assert.equal(await body.inputValue(),'Synthetic custom line');
  assert.equal(await body.evaluate(el=>document.activeElement===el&&el.selectionStart===3),true);
  await editor.locator('[data-action="editor-insert-time"]').click();
  assert.equal(await body.inputValue(),'[00:07.000]Synthetic custom line');
  await editor.evaluate(()=>globalThis.__controls.setFailEditor(true));
  await editor.locator('[data-action="editor-save"]').click();
  await editor.locator('[role="alert"]').waitFor();
  assert.match(await editor.locator('[role="alert"]').textContent(),/synthetic editor write refusal/);
  assert.equal(await body.inputValue(),'[00:07.000]Synthetic custom line');
  await editor.evaluate(()=>globalThis.__controls.setFailEditor(false));
  await editor.locator('[data-action="editor-save"]').click();
  await editor.waitForFunction(()=>!document.querySelector('.modal-sheet[role="dialog"]'));
  const saved=await editor.evaluate(()=>globalThis.__controls.editorSaves.at(-1));
  assert.deepEqual(saved,{trackIdentity:'test-1',title:'Synthetic edited title',artist:'Synthetic edited artist',text:'[00:07.000]Synthetic custom line'});
  assert.equal(await editor.evaluate(()=>globalThis.__controls.app.state.liveLyrics.document.sourceName),'User edited');
});
await check('LRC editor protects draft against changed track and Cancel never saves',async()=>{
  await openControls(editor);await editor.locator('[data-action="open-editor"]').click();
  await editor.locator('[data-editor-field="text"]').fill('Synthetic unsaved draft');
  const before=await editor.evaluate(()=>globalThis.__controls.editorSaves.length);
  await editor.evaluate(()=>globalThis.__controls.switchTrack());
  assert.equal(await editor.locator('[data-editor-field="text"]').inputValue(),'Synthetic unsaved draft');
  assert.equal(await editor.locator('[data-action="editor-save"]').isDisabled(),true);
  assert.match(await editor.locator('.modal-subtitle').textContent(),/active track changed/i);
  await editor.getByRole('button',{name:'Cancel'}).click();
  assert.equal(await editor.evaluate(()=>globalThis.__controls.editorSaves.length),before);
});
await editor.close();
const local=await makePage('studio');
await check('Local lyrics folder validates, saves normalized path, allows cancel and clear without deleting files',async()=>{
  const folder=local.locator('[data-action="open-folder"]');
  const pathField=local.locator('[data-editor-field="folder"]');
  const save=local.locator('[data-action="folder-save"]');
  await openControls(local);await folder.click();
  await pathField.fill('relative/lyrics');
  await save.click();
  await local.locator('[role="alert"]').waitFor();
  assert.match(await local.locator('[role="alert"]').textContent(),/synthetic folder validation refusal/);
  assert.equal(await local.evaluate(()=>globalThis.__controls.settings.lyricFolderPath),undefined);
  await pathField.fill('C:\\Fixture\\Lyrics');
  await local.evaluate(()=>globalThis.__controls.setFailSettings(true));
  await save.click();
  await local.waitForFunction(()=>document.querySelector('[role="alert"]')?.textContent.includes('synthetic settings refusal'));
  assert.equal(await pathField.inputValue(),'C:\\Fixture\\Lyrics');
  await local.evaluate(()=>globalThis.__controls.setFailSettings(false));
  await save.click();
  await local.waitForFunction(()=>globalThis.__controls.settings.lyricFolderPath==='C:\\fixture\\lyrics'&&!document.querySelector('.modal-sheet[role="dialog"]'));
  await openControls(local);await folder.click();
  assert.equal(await pathField.inputValue(),'C:\\fixture\\lyrics');
  await pathField.fill('another/path');
  await local.getByRole('button',{name:'Cancel'}).click();
  assert.equal(await local.evaluate(()=>globalThis.__controls.settings.lyricFolderPath),'C:\\fixture\\lyrics');
  await openControls(local);await folder.click();
  await pathField.fill('');
  await save.click();
  await local.waitForFunction(()=>globalThis.__controls.settings.lyricFolderPath===''&&!document.querySelector('.modal-sheet[role="dialog"]'));
});
await check('Import uses an actual file chooser, opens a draft only and applies when explicitly saved',async()=>{
  await openControls(local);const importer=local.locator('[data-action="import-lyrics"]');
  assert.equal(await importer.isDisabled(),true);
  await local.evaluate(()=>globalThis.__controls.live());
  assert.equal(await importer.isEnabled(),true);
  const before=await local.evaluate(()=>globalThis.__controls.editorSaves.length);
  const pick=async(name,content)=>{
    await openControls(local);const [chooser]=await Promise.all([local.waitForEvent('filechooser'),importer.click()]);
    await chooser.setFiles({name,mimeType:'text/plain',buffer:Buffer.from(content)});
  };
  await pick('fixture.lrc','[00:07.000]Imported synthetic lyric');
  await local.locator('[data-editor-field="text"]').waitFor();
  assert.equal(await local.locator('[data-editor-field="text"]').inputValue(),'[00:07.000]Imported synthetic lyric');
  assert.equal(await local.evaluate(()=>globalThis.__controls.editorSaves.length),before);
  await local.getByRole('button',{name:'Cancel'}).click();
  assert.equal(await local.evaluate(()=>globalThis.__controls.editorSaves.length),before);
  await pick('fixture.txt','Synthetic plain lyric');
  await local.locator('[data-editor-field="text"]').waitFor();
  assert.equal(await local.locator('[data-editor-field="text"]').inputValue(),'Synthetic plain lyric');
  await local.locator('[data-action="editor-save"]').click();
  await local.waitForFunction(()=>!document.querySelector('.modal-sheet[role="dialog"]'));
  const applied=await local.evaluate(()=>globalThis.__controls.editorSaves.at(-1));
  assert.equal(applied.text,'Synthetic plain lyric');
  assert.equal(applied.trackIdentity,'test-1');
  const savedCount=await local.evaluate(()=>globalThis.__controls.editorSaves.length);
  await pick('bad.json','synthetic file');
  await local.waitForFunction(()=>document.querySelector('.status-pill-text')?.textContent.includes('Select an .lrc or .txt'));
  assert.equal(await local.locator('.modal-sheet[role="dialog"]').count(),0);
  await pick('too-large.lrc','x'.repeat(256*1024+1));
  await local.waitForFunction(()=>document.querySelector('.status-pill-text')?.textContent.includes('256 KiB'));
  assert.equal(await local.locator('.modal-sheet[role="dialog"]').count(),0);
  await openControls(local);const [chooser]=await Promise.all([local.waitForEvent('filechooser'),importer.click()]);
  await local.evaluate(()=>globalThis.__controls.switchTrack());
  await chooser.setFiles({name:'old-track.lrc',mimeType:'text/plain',buffer:Buffer.from('Synthetic old track fixture')});
  await local.waitForFunction(()=>document.querySelector('.status-pill-text')?.textContent.includes('active track changed'));
  assert.equal(await local.locator('.modal-sheet[role="dialog"]').count(),0);
  assert.equal(await local.evaluate(()=>globalThis.__controls.editorSaves.length),savedCount);
});
await local.close();
console.log(JSON.stringify(results));if(results.some(x=>!x.pass))process.exitCode=1;
} finally {await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1});
