// Browser integration against the real production main.ts and Tauri API bridge.
// All playback, artwork and native commands are synthetic and intercepted.
const {chromium}=require(process.env.PLAYWRIGHT_MODULE_PATH||"playwright");
const fs=require("node:fs"),path=require("node:path"),assert=require("node:assert/strict");
const ui=path.resolve(__dirname,"..");
const bundle=process.env.AFTERGLOW_ENTRY_FIXTURE||path.join(ui,"node_modules",".cache","afterglow-entry-fixture.js");
const css=["tokens","studio","windows"].map(f=>fs.readFileSync(path.join(ui,"src","styles",f+".css"),"utf8")).join("\n");
const results=[],errors=[];
const check=async(name,fn)=>{try{const details=await fn();results.push({name,pass:true,details});console.log("PASS",name,JSON.stringify(details||{}));}catch(e){results.push({name,pass:false,error:String(e)});console.log("FAIL",name,String(e));}};
const action=(p,name)=>p.locator('[data-action="'+name+'"]:visible').first();
const control=p=>p.locator("#studio-controls");
const studio=p=>p.locator(".studio-root");
const closeControls=async p=>{if(await control(p).isVisible()){await control(p).locator('[data-action="close-inspector"]').click();await control(p).waitFor({state:"hidden"});}};
const openControls=async p=>{if(!await control(p).isVisible()){await action(p,"toggle-inspector").click();await control(p).waitFor({state:"visible"});}};
const count=async(p,command)=>p.evaluate(command=>window.__entryFixture.commands.filter(c=>c===command).length,command);
const title=async(p,name)=>p.waitForFunction(name=>document.querySelector(".dock-track-title")?.textContent==="Synthetic "+name,name);
const paletteReady=async(p,ready)=>p.waitForFunction(value=>{const el=document.documentElement;const shell=document.querySelector(".studio-root");return [el,shell].some(e=>e?.getAttribute("data-artwork-palette")==="ready")===value;},ready);
const rgba=(value)=>{
 const v=value.trim();let m=v.match(/^#([0-9a-f]{6})$/i);if(m)return [0,2,4].map(i=>parseInt(m[1].slice(i,i+2),16));
 m=v.match(/^rgba?\(\s*([\d.]+)[, ]+\s*([\d.]+)[, ]+\s*([\d.]+)/);if(m)return m.slice(1,4).map(Number);
 throw Error("Expected explicit RGB color, got "+JSON.stringify(v));
};
const contrast=(a,b)=>{
 const luminance=color=>{const c=rgba(color).map(x=>{const n=x/255;return n<=.04045?n/12.92:((n+.055)/1.055)**2.4;});return .2126*c[0]+.7152*c[1]+.0722*c[2];};
 const x=luminance(a),y=luminance(b);return (Math.max(x,y)+.05)/(Math.min(x,y)+.05);
};
const settleFrame=async p=>p.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))));
const stageBackground=async p=>p.evaluate(()=>{const el=document.querySelector(".ag-artwork-background");return el?getComputedStyle(el).backgroundImage:""});
const palette=async p=>p.evaluate(()=>{
 const shell=document.querySelector(".studio-root")||document.documentElement;
 const style=getComputedStyle(shell);
 const props=["canvas","ambient","surface","border","ink","muted","accent","button-ink","secondary","dominant"];
 const values=Object.fromEntries(props.map(name=>[name,style.getPropertyValue("--artwork-"+name).trim()]));
 return {...values,effectiveAccent:style.getPropertyValue("--ag-accent").trim(),effectiveInk:style.getPropertyValue("--ag-ink").trim(),
   background:document.querySelector(".ag-artwork-background")?getComputedStyle(document.querySelector(".ag-artwork-background")).backgroundImage:"",theme:document.documentElement.getAttribute("data-theme")};
});
function checkContrast(p) {
 for(const fg of [p.ink,p.muted,p.accent])for(const bg of [p.canvas,p.surface,p.ambient])assert.ok(contrast(fg,bg)>=4.5,"Low text contrast "+JSON.stringify({fg,bg,ratio:contrast(fg,bg)}));
 assert.ok(contrast(p.accent,p["button-ink"])>=4.5,"Low button contrast");
 const eff=rgba(p.effectiveAccent),expected=rgba(p.accent);assert.deepEqual(eff,expected,"The effective UI accent does not use artwork palette");
}
(async()=>{
 const browser=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM_EXECUTABLE_PATH||undefined,args:JSON.parse(process.env.CHROMIUM_ARGS||"[]")});
 const context=await browser.newContext({viewport:{width:1280,height:800}});
 try{
 const make=async(options={},view="studio")=>{
   const page=await context.newPage();page.setDefaultTimeout(8000);
   page.on("pageerror",e=>errors.push(view+": "+e.message));
   page.on("console",m=>{if(m.type()==="warning"&&m.text().includes("Afterglow stage frame interrupted"))errors.push(view+": "+m.text());});
   // A completely intercepted fixture origin gives main.ts its real query
   // parameter handling. All outbound requests are rejected, not fetched.
   await page.route("**/*",route=>{const url=route.request().url();return url.startsWith("http://afterglow.fixture/")?route.fulfill({status:200,contentType:"text/html",body:'<html><body style="margin:0"><div id="app"></div></body></html>'}):route.abort();});
   await page.addInitScript(opts=>{window.__entryFixtureOptions=opts;const old=HTMLCanvasElement.prototype.getContext;HTMLCanvasElement.prototype.getContext=function(type,...args){if(type.startsWith("webgl"))throw Error("Main-thread WebGL forbidden in actual entry fixture");return old.call(this,type,...args);};},options);
   await page.goto("http://afterglow.fixture/?view="+view);
   await page.addStyleTag({content:css});await page.addScriptTag({path:bundle});
   await page.waitForFunction(()=>["mounted","failed"].includes(document.documentElement.dataset.afterglowBoot));
   assert.equal(await page.locator("html").getAttribute("data-afterglow-boot"),"mounted",await page.locator("#app").textContent());
   assert.equal(await page.locator("html").getAttribute("data-afterglow-boot-view"),view);
   await page.waitForFunction(()=>window.__entryFixture.commands.includes("get_live_playback_state"));
   assert.equal(await count(page,"get_bootstrap_state"),1);
   assert.equal(await count(page,"toggle_player_monitoring"),0,"Frontend should honor native monitoring policy, not auto-toggle");
   return page;
 };
 await check("Actual startup active session displays immediately without manual connect",async()=>{
   const p=await make({scenario:"connected"});
   try{await title(p,"boot");assert.equal(await action(p,"player-toggle").count(),1);await openControls(p);assert.match(await control(p).locator('[data-action="toggle-monitoring"]').textContent(),/Disconnect player/);assert.equal(await count(p,"toggle_player_monitoring"),0);return{boot:"connected"};}
   finally{await p.close();}
 });
 await check("Fresh automatic monitoring waiting, later player appears without manual click",async()=>{
   const p=await make({scenario:"waiting"});
   try{await openControls(p);assert.match(await control(p).locator('[data-action="toggle-monitoring"]').textContent(),/Disconnect player/);await closeControls(p);
   assert.equal(await action(p,"toggle-preview").count(),1);
   assert.equal(await p.evaluate(()=>window.__entryFixture.appear("later","red")),true);await title(p,"later");
   assert.equal(await action(p,"player-toggle").count(),1);assert.equal(await count(p,"toggle_player_monitoring"),0);
   await p.evaluate(()=>window.__entryFixture.disappear());await p.waitForFunction(()=>document.querySelector('[data-action="toggle-preview"]'));
   assert.equal(await p.evaluate(()=>window.__entryFixture.appear("return","blue")),true);await title(p,"return");
   assert.equal(await count(p,"toggle_player_monitoring"),0);return{autoTransitions:2};}
   finally{await p.close();}
 });
 for(const scenario of ["monitor-race","subscribe-race"]){
   await check("Bootstrap/subscription reconciles "+scenario,async()=>{
     const p=await make({scenario});
     try{if(scenario==="subscribe-race")await title(p,"race");else{await openControls(p);assert.match(await control(p).locator('[data-action="toggle-monitoring"]').textContent(),/Disconnect player/);await closeControls(p);await p.evaluate(()=>window.__entryFixture.appear("after-reconcile","blue"));await title(p,"after-reconcile");}
     assert.equal(await count(p,"get_live_playback_state"),1);assert.equal(await count(p,"toggle_player_monitoring"),0);}
     finally{await p.close();}
   });
 }
 await check("Explicit disconnect is not overridden; a persisted disabled restart stays offline until user reconnects",async()=>{
   const p=await make({scenario:"connected"});
   try{await title(p,"boot");await openControls(p);await control(p).locator('[data-action="toggle-monitoring"]').click();await p.waitForFunction(()=>!window.__entryFixture.monitoringIntent);
   await control(p).locator('[data-action="toggle-monitoring"]').waitFor({state:"visible"});await p.waitForFunction(()=>document.querySelector('#studio-controls [data-action="toggle-monitoring"]')?.textContent.includes("Connect to player"));
   await closeControls(p);assert.equal(await p.evaluate(()=>window.__entryFixture.appear("must-not-connect","blue")),false);
   assert.equal(await count(p,"toggle_player_monitoring"),1);await p.waitForFunction(()=>document.querySelector('[data-action="toggle-preview"]'));assert.equal(await count(p,"toggle_player_monitoring"),1);}
   finally{await p.close();}
   const restarted=await make({scenario:"disabled"});
   try{assert.equal(await restarted.evaluate(()=>window.__entryFixture.appear("restart-blocked","red")),false);await openControls(restarted);assert.match(await control(restarted).locator('[data-action="toggle-monitoring"]').textContent(),/Connect to player/);assert.equal(await count(restarted,"toggle_player_monitoring"),0);
   await control(restarted).locator('[data-action="toggle-monitoring"]').click();await restarted.waitForFunction(()=>window.__entryFixture.monitoringIntent);await closeControls(restarted);assert.equal(await restarted.evaluate(()=>window.__entryFixture.appear("manual-reconnect","green")),true);await title(restarted,"manual-reconnect");assert.equal(await count(restarted,"toggle_player_monitoring"),1);}
   finally{await restarted.close();}
   return{note:"Native disabled restart state supplied by fixture; backend persistence verified separately."};
 });
 await check("Preferred player filter survives automatic session discovery",async()=>{
   const p=await make({scenario:"waiting",player:"Spotify"});
   try{await openControls(p);assert.equal(await control(p).locator('[data-action="select-player"]').inputValue(),"Spotify");await closeControls(p);
   assert.equal(await p.evaluate(()=>window.__entryFixture.appear("wrong-player","red","appleMusic")),false);
   assert.equal(await p.evaluate(()=>window.__entryFixture.appear("preferred-player","blue","spotify")),true);await title(p,"preferred-player");assert.equal(await p.evaluate(()=>window.__entryFixture.settings.selectedPlayer),"Spotify");assert.equal(await count(p,"save_settings"),0);}
   finally{await p.close();}
 });
 await check("Matching artwork updates actual Studio accent and background, keeps contrast, rejects stale decode",async()=>{
   const p=await make({scenario:"connected",theme:"Match Artwork",matchArtwork:true,backgroundSourceMode:"Color Theme"});
   try{await paletteReady(p,true);await settleFrame(p);const red=await palette(p);checkContrast(red);const rgb=rgba(red.dominant);assert.ok(rgb[0]>rgb[2]+30);
   // Force an older image decode to finish after a newer palette. The source
   // is locally generated canvas art; no requests or protected materials.
   await p.evaluate(()=>{window.__entryFixture.holdArtwork("green");window.__entryFixture.appear("held-old","green");});
   await p.waitForFunction(()=>window.__entryFixture.heldCount("green")>0);await paletteReady(p,false);
   await p.evaluate(()=>window.__entryFixture.appear("latest","blue"));await title(p,"latest");await paletteReady(p,true);await settleFrame(p);const blue=await palette(p);checkContrast(blue);const b=rgba(blue.dominant);assert.ok(b[2]>b[0]+30);assert.notEqual(blue.accent,red.accent);assert.notEqual(blue.background,red.background,"Stage Color Theme backdrop did not follow artwork palette");
   await p.evaluate(()=>window.__entryFixture.releaseArtwork("green"));
   // Wait at least two actual animation frames; the old load callback has run.
   await p.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))));
   assert.equal((await palette(p)).dominant,blue.dominant,"Late old artwork overwrote current palette");
   const decodes=await p.evaluate(()=>window.__entryFixture.decodeCount("blue"));
   await p.evaluate(()=>{window.__entryFixture.emitMetadata();window.__entryFixture.tick(80);});
   await p.waitForFunction(()=>Number(document.querySelector('[data-action="scrub-preview"]')?.value)>7);await settleFrame(p);
   assert.equal(await p.evaluate(()=>window.__entryFixture.decodeCount("blue")),decodes,"Repeated metadata/ticks decoded same art again");
   assert.deepEqual(await palette(p),blue,"Palette shifted without new artwork");
   assert.equal(await count(p,"save_settings"),0,"Derived palette must not permanently overwrite settings");
   assert.equal(await p.evaluate(()=>window.__entryFixture.settings.accentColor),"#baf26b");
   await p.evaluate(()=>window.__entryFixture.appear("invalid-art","invalid"));await title(p,"invalid-art");await paletteReady(p,false);await settleFrame(p);assert.equal((await palette(p)).dominant,"");
   await p.evaluate(()=>window.__entryFixture.appear("no-art","none"));await title(p,"no-art");await paletteReady(p,false);
   const cleared=await palette(p);assert.equal(cleared.dominant,"");return{red:red.dominant,blue:blue.dominant,decodes};}
   finally{await p.close();}
 });
 await check("Fixed named themes override shell matching, preserve contrast and explicit custom stage colors",async()=>{
   const p=await make({scenario:"connected",theme:"Match Artwork",matchArtwork:true,backgroundSourceMode:"Color Theme"});
   try{await paletteReady(p,true);await settleFrame(p);const dark=await palette(p);checkContrast(dark);
   // Named light theme has its own shell identity; artwork toggle remains
   // independently available for stage colors.
   await p.evaluate(()=>window.__entryFixture.setSettings({appTheme:"Warm Paper",matchArtwork:true}));
   await p.waitForFunction(()=>document.documentElement.getAttribute("data-theme")==="Warm Paper");await paletteReady(p,false);await settleFrame(p);
   const light=await p.evaluate(()=>{const css=getComputedStyle(document.querySelector(".studio-root"));return{accent:css.getPropertyValue("--ag-accent").trim(),ink:css.getPropertyValue("--ag-ink").trim(),canvas:css.getPropertyValue("--ag-canvas").trim(),muted:css.getPropertyValue("--ag-muted").trim(),buttonInk:css.getPropertyValue("--ag-button-ink").trim()};});
   assert.ok(contrast(light.ink,light.canvas)>=4.5&&contrast(light.muted,light.canvas)>=4.5&&contrast(light.accent,light.buttonInk)>=4.5,"Fixed light theme contrast");
   const overlaid=await palette(p);assert.equal(overlaid.dominant,"");assert.notEqual(light.accent,dark.accent,"Named theme did not override shell");
   await p.evaluate(()=>window.__entryFixture.appear("fixed-blue","blue"));await title(p,"fixed-blue");await settleFrame(p);
   const named=await palette(p);assert.equal(named.effectiveAccent,light.accent,"Fixed theme shell changed with track");
   await p.evaluate(()=>window.__entryFixture.setSettings({appTheme:"Midnight",matchArtwork:false}));await paletteReady(p,false);await p.waitForFunction(()=>document.documentElement.getAttribute("data-theme")==="Midnight");
   assert.equal((await palette(p)).dominant,"");assert.equal(await count(p,"save_settings"),0,"Derived style mutated persisted user theme");
   await p.evaluate(()=>window.__entryFixture.setSettings({appTheme:"Match Artwork",matchArtwork:true,accentColor:"#a345e0",secondaryColor:"#306090",textColor:"#f0eade"}));await paletteReady(p,true);await settleFrame(p);const blueCustom=await palette(p);
   await p.evaluate(()=>window.__entryFixture.appear("custom-red","red"));await title(p,"custom-red");await paletteReady(p,true);await settleFrame(p);const redCustom=await palette(p);
   assert.notEqual(redCustom.accent,blueCustom.accent,"Matched shell did not update");
   assert.equal(redCustom.background,blueCustom.background,"Explicit custom stage colors were overwritten by artwork");
   assert.equal(await p.evaluate(()=>window.__entryFixture.settings.accentColor),"#a345e0");assert.equal(await count(p,"save_settings"),0);
   // Existing independent stage preference is now visible in Tune.
   await openControls(p);const toggle=control(p).locator('[data-action="toggle-match-artwork"]');assert.equal(await toggle.isChecked(),true);
   await toggle.uncheck();await p.waitForFunction(()=>!window.__entryFixture.settings.matchArtwork);await toggle.check();await p.waitForFunction(()=>window.__entryFixture.settings.matchArtwork);assert.equal(await count(p,"save_settings"),2);await closeControls(p);
   }
   finally{await p.close();}
 });
 await check("Repeated live changes, Studio view switches and mocked auxiliary-window commands keep one stage",async()=>{
   const p=await make({scenario:"connected",theme:"Match Artwork",matchArtwork:true});
   try{await p.evaluate(()=>window.__originalStage=document.querySelector(".ag-stage-host"));
   for(let i=0;i<12;i++){
     const k=i%2?"red":"blue";await p.evaluate(([i,k])=>{window.__entryFixture.appear("switch"+i,k);window.__entryFixture.tick(2);},[i,k]);await title(p,"switch"+i);
     const view=i%2?"show-listening":"toggle-immersive";await action(p,view).click();
     await p.waitForFunction(v=>document.querySelector(".studio-root")?.getAttribute("data-studio-view")===v,i%2?"listening":"immersive");
     if(i%2){
       // Listening Fullscreen is now the same Studio window; preserve stage
       // identity and close it before explicitly exercising separate Cinema.
       const before=await count(p,"toggle_cinema_window");
       await action(p,"toggle-cinema").click();
       await p.waitForFunction(()=>window.__entryFixture.nativeWindows.studioFullscreen===true);
       assert.equal(await count(p,"toggle_cinema_window"),before);
       await action(p,"toggle-immersive").click();
       await p.waitForFunction(()=>document.querySelector(".studio-root")?.getAttribute("data-studio-view")==="immersive");
       assert.equal(await p.evaluate(()=>window.__entryFixture.nativeWindows.studioFullscreen),true);
       await action(p,"toggle-cinema").click();
       await p.waitForFunction(()=>window.__entryFixture.nativeWindows.studioFullscreen===false);
     }
     // Every intentional separate-window toggle originates in windowed Cinema.
     await action(p,"toggle-cinema").click();await p.waitForFunction(n=>window.__entryFixture.commands.filter(x=>x==="toggle_cinema_window").length===n,2*i+1);
     await p.waitForFunction(()=>window.__entryFixture.nativeWindows.cinemaOpen===true);
     await action(p,"toggle-cinema").click();await p.waitForFunction(n=>window.__entryFixture.commands.filter(x=>x==="toggle_cinema_window").length===n,2*i+2);
     await p.waitForFunction(()=>window.__entryFixture.nativeWindows.cinemaOpen===false);
     await action(p,"toggle-floating").click();await p.waitForFunction(n=>window.__entryFixture.commands.filter(x=>x==="toggle_floating_window").length===n,i+1);
     assert.equal(await p.locator(".ag-stage-host").count(),1);
     assert.equal(await p.evaluate(()=>window.__originalStage===document.querySelector(".ag-stage-host")),true,"Studio recreated stage on metadata/UI updates");
   }
   assert.equal(await count(p,"toggle_cinema_window"),24);assert.equal(await count(p,"set_studio_fullscreen"),12);assert.equal(await count(p,"toggle_floating_window"),12);return{trackChanges:12,studioFullscreenCycles:6,separateCinemaCycles:12,note:"Mocked IPC; not a native host heap-corruption test."};}
   finally{await p.close();}
 });
 for(const view of ["cinema","floating","overlay"])await check("Actual "+view+" entrypoint mounts with automatic live bootstrap",async()=>{
   const p=await make({scenario:"connected",theme:"Match Artwork",matchArtwork:true,backgroundSourceMode:"Color Theme"},view);
   try{if(view==="cinema"){
     await p.locator(".cinema-root").waitFor();await p.waitForFunction(()=>document.querySelector(".ag-artwork-background")?.style.background.includes("color-mix"));
     const red=await stageBackground(p);await p.evaluate(()=>window.__entryFixture.appear("cinema-blue","blue"));
     await p.waitForFunction(red=>window.__entryFixture.decodeCount("blue")>0&&getComputedStyle(document.querySelector(".ag-artwork-background")).backgroundImage!==red,red);
     assert.equal(await p.locator(".ag-stage-host").count(),1);
   }
   if(view==="floating"){
     await p.locator(".floating-card").waitFor();assert.equal(await p.locator("[data-tauri-drag-region]").count(),1);
     const dot=p.locator(".floating-dot");await p.waitForFunction(()=>!!document.querySelector(".floating-dot")?.style.backgroundColor);
     const red=await dot.evaluate(el=>el.style.backgroundColor);await p.evaluate(()=>window.__entryFixture.appear("floating-blue","blue"));
     await p.waitForFunction(red=>window.__entryFixture.decodeCount("blue")>0&&document.querySelector(".floating-dot")?.style.backgroundColor&&document.querySelector(".floating-dot").style.backgroundColor!==red,red);
     assert.equal(await p.locator("[data-tauri-drag-region]").count(),1);
   }
   if(view==="overlay"){await p.locator(".overlay-root").waitFor();assert.equal(await p.locator("button,input,select,[data-action]").count(),0);assert.equal(await p.locator(".ag-stage-host").evaluate(el=>getComputedStyle(el).pointerEvents),"none");}
   assert.equal(await count(p,"toggle_player_monitoring"),0);}
   finally{await p.close();}
 });
 assert.deepEqual(errors,[],"Actual entrypoint browser errors");
 console.log("ENTRY_SUMMARY",JSON.stringify({passed:results.filter(r=>r.pass).length,failed:results.filter(r=>!r.pass),errors}));if(results.some(x=>!x.pass))process.exitCode=1;
 }finally{await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1;});