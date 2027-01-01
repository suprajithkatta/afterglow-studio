// Actual production entrypoint (synthetic Tauri bridge), plus real StageHost
// geometry fixture. No real media, file access, or native window launches.
const {chromium}=require(process.env.PLAYWRIGHT_MODULE_PATH||"playwright");
const fs=require("node:fs"),path=require("node:path"),assert=require("node:assert/strict");
const ui=path.resolve(__dirname,"..");
const css=["tokens","studio","windows"].map(f=>fs.readFileSync(path.join(ui,"src","styles",f+".css"),"utf8")).join("\n");
const entry=process.env.AFTERGLOW_ENTRY_FIXTURE||path.join(ui,"node_modules",".cache","afterglow-entry-fixture.js");
const geometryBundle=process.env.AFTERGLOW_NATIVE_GEOMETRY_FIXTURE||path.join(ui,"node_modules",".cache","afterglow-native-design-geometry.js");
const results=[],errors=[];
const check=async(name,fn)=>{try{const details=await fn();results.push({name,pass:true,details});console.log("PASS",name,JSON.stringify(details||{}));}catch(e){results.push({name,pass:false,error:String(e)});console.log("FAIL",name,String(e));}};
const close=async p=>p.close();
const action=(p,name)=>p.locator('[data-action="'+name+'"]:visible').first();
const root=(p,view)=>p.locator(view==="studio"?".studio-root":".cinema-root");
const ready=async(p,view,kind,value)=>{await p.bringToFront();await p.waitForFunction(([sel,attr,expected])=>(document.querySelector(sel)?.getAttribute(attr)==="ready")===expected,[view==="studio"?".studio-root":".cinema-root",kind==="stage"?"data-stage-artwork-palette":"data-artwork-palette",value]);};
const settle=async p=>p.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))));
const rgb=value=>{const v=value.trim();const h=v.match(/^#([0-9a-f]{6})$/i);if(h)return[0,2,4].map(i=>parseInt(h[1].slice(i,i+2),16));const m=v.match(/^rgba?\(\s*([\d.]+)[, ]+\s*([\d.]+)[, ]+\s*([\d.]+)/);if(m)return m.slice(1,4).map(Number);throw Error("Expected explicit color "+v)};
const contrast=(a,b)=>{const l=c=>{const v=rgb(c).map(x=>{const n=x/255;return n<=.04045?n/12.92:((n+.055)/1.055)**2.4;});return .2126*v[0]+.7152*v[1]+.0722*v[2];};const x=l(a),y=l(b);return(Math.max(x,y)+.05)/(Math.min(x,y)+.05);};
const snapshot=(p,view)=>p.evaluate(sel=>{const el=document.querySelector(sel),s=getComputedStyle(el),bg=document.querySelector(".ag-artwork-background"),image=bg?.querySelector("img"),button=el.querySelector(sel===".studio-root"?".transport-play":'.cinema-btn[data-action="toggle"]');return{
 stageAccent:s.getPropertyValue("--stage-artwork-accent").trim(),stageSecondary:s.getPropertyValue("--stage-artwork-secondary").trim(),stageDominant:s.getPropertyValue("--stage-artwork-dominant").trim(),
 artworkAccent:s.getPropertyValue("--artwork-accent").trim(),artworkInk:s.getPropertyValue("--artwork-ink").trim(),artworkButtonInk:s.getPropertyValue("--artwork-button-ink").trim(),artworkSurface:s.getPropertyValue("--artwork-surface").trim(),
 effectiveAccent:s.getPropertyValue("--ag-accent").trim(),background:getComputedStyle(bg).backgroundImage,backgroundColor:getComputedStyle(bg).backgroundColor,
 imageOpacity:Number(getComputedStyle(image).opacity),imageFilter:getComputedStyle(image).filter,buttonColor:getComputedStyle(button).color,buttonBackground:getComputedStyle(button).backgroundColor,
 mode:el.getAttribute("data-room-backdrop"),theme:document.documentElement.getAttribute("data-theme")
};},view==="studio"?".studio-root":".cinema-root");
const expectOpacity=(p,opacity)=>p.waitForFunction(opacity=>{const img=document.querySelector(".ag-artwork-background img");return !!img&&Math.abs(Number(getComputedStyle(img).opacity)-opacity)<.035},opacity);
const recordStage=async p=>p.evaluate(()=>window.__polishStage=document.querySelector(".ag-stage-host"));
const sameStage=async p=>assert.equal(await p.evaluate(()=>window.__polishStage===document.querySelector(".ag-stage-host")&&document.querySelectorAll(".ag-stage-host").length===1),true,"Stage replaced during palette/settings update");
(async()=>{
 const browser=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM_EXECUTABLE_PATH||undefined,args:JSON.parse(process.env.CHROMIUM_ARGS||"[]")});
 const context=await browser.newContext({viewport:{width:1600,height:900}});
 try{
 const make=async(view="studio",options={},viewport={width:1600,height:900})=>{
  const p=await context.newPage();await p.setViewportSize(viewport);p.setDefaultTimeout(8000);
  p.on("pageerror",e=>errors.push(view+": "+e.message));p.on("console",m=>{if(m.type()==="warning"&&m.text().includes("Afterglow stage frame interrupted"))errors.push(view+": "+m.text());});
  await p.route("**/*",r=>r.request().url().startsWith("http://afterglow.fixture/")?r.fulfill({status:200,contentType:"text/html",body:'<html><body style="margin:0"><div id="app"></div></body></html>'}):r.abort());
  await p.addInitScript(opts=>{window.__entryFixtureOptions=opts;const old=HTMLCanvasElement.prototype.getContext;HTMLCanvasElement.prototype.getContext=function(type,...args){if(type.startsWith("webgl"))throw Error("Main-thread WebGL forbidden");return old.call(this,type,...args);};},{scenario:"connected",theme:"Match Artwork",matchArtwork:true,...options});
  await p.goto("http://afterglow.fixture/?view="+view);await p.addStyleTag({content:css});await p.addScriptTag({path:entry});
  await p.waitForFunction(()=>["mounted","failed"].includes(document.documentElement.dataset.afterglowBoot));assert.equal(await p.locator("html").getAttribute("data-afterglow-boot"),"mounted",await p.locator("#app").textContent());
  await p.waitForFunction(()=>window.__entryFixture.commands.includes("get_live_playback_state"));return p;
 };
 await check("Listening cover shrinks about a quarter, stage grows and shared dock stays unchanged",async()=>{
  const p=await make("studio");
  try{
   // Measured exact #39 baseline at matching CSS viewport sizes, with
   // original embedded synthetic cover and existing unchanged dock.
   const baselines=[[820,720,267.453125,477.34375,770.796875,92],[1600,900,480.234375,803.765625,1384,105],[2560,1600,620,1271.3125,2100,105]];
   const rows=[];
   await recordStage(p);
   for(const [w,h,oldCover,oldStage,oldDock,oldDockH] of baselines){
    await p.setViewportSize({width:w,height:h});await settle(p);
    const row=await p.evaluate(()=>{const cover=document.querySelector(".studio-cover").getBoundingClientRect(),stage=document.querySelector(".stage-frame").getBoundingClientRect(),dock=document.querySelector(".studio-dock").getBoundingClientRect();return{cover:cover.width,coverH:cover.height,stage:stage.width,dock:dock.width,dockH:dock.height,overflow:document.documentElement.scrollWidth>innerWidth+1}});
    assert.ok(row.cover/oldCover>=.70&&row.cover/oldCover<=.83,"unexpected cover ratio "+JSON.stringify({w,row,oldCover}));assert.ok(row.stage/oldStage>=1.07,"stage did not gain width");assert.ok(Math.abs(row.cover-row.coverH)<2,"cover isn't square");assert.ok(Math.abs(row.dock-oldDock)<2&&Math.abs(row.dockH-oldDockH)<2,"transport dock resized");assert.equal(row.overflow,false);
    rows.push({w,cover:row.cover,coverShrink:1-row.cover/oldCover,stageGain:row.stage/oldStage-1,dock:row.dock});
   }
   await sameStage(p);await action(p,"toggle-immersive").click();await p.waitForFunction(()=>document.querySelector(".studio-root").getAttribute("data-studio-view")==="immersive");
   assert.equal(await p.locator(".studio-cover").isVisible(),false);await sameStage(p);await action(p,"show-listening").click();await p.waitForFunction(()=>document.querySelector(".studio-root").getAttribute("data-studio-view")==="listening");await sameStage(p);return rows;
  }finally{await close(p);}
 });
 await check("Both Cinema paths have identical artwork palette/gradient, contrast, independent shell and custom opt-outs",async()=>{
  const s=await make("studio"),c=await make("cinema");
  try{
   await s.bringToFront();await action(s,"toggle-immersive").click();await s.waitForFunction(()=>document.querySelector(".studio-root").getAttribute("data-studio-view")==="immersive");
   for(const [p,v] of [[s,"studio"],[c,"cinema"]]){await p.locator(".ag-stage-host").waitFor();await ready(p,v,"stage",true);await ready(p,v,"shell",true);await expectOpacity(p,.34);await recordStage(p);}
   const sr=await snapshot(s,"studio"),cr=await snapshot(c,"cinema");
   for(const field of ["stageAccent","stageSecondary","stageDominant","artworkAccent","background","backgroundColor"])assert.equal(sr[field],cr[field],field+" differs red artwork");
   assert.ok(rgb(sr.stageDominant)[0]>rgb(sr.stageDominant)[2]+30);assert.notEqual(sr.background,"none");
   for(const scene of [sr,cr]){assert.equal(scene.mode,"default");assert.equal(scene.effectiveAccent,scene.artworkAccent);assert.ok(contrast(scene.artworkAccent,scene.artworkButtonInk)>=4.5);assert.ok(contrast(scene.artworkInk,scene.artworkSurface)>=4.5);assert.ok(contrast(scene.buttonColor,scene.buttonBackground)>=4.5,"actual play/pause contrast");}
   for(const [p,v] of [[s,"studio"],[c,"cinema"]]){await p.bringToFront();await p.evaluate(()=>window.__entryFixture.appear("cinema-blue","blue"));await p.waitForFunction(sel=>{const d=document.querySelector(sel)?.style.getPropertyValue("--stage-artwork-dominant");return d==="#2863bf";},v==="studio"?".studio-root":".cinema-root");await expectOpacity(p,.34);await settle(p);await sameStage(p);}
   const sb=await snapshot(s,"studio"),cb=await snapshot(c,"cinema");
   assert.notEqual(sb.background,sr.background,"matched gradient didn't follow track");assert.equal(sb.background,cb.background);assert.equal(sb.stageAccent,cb.stageAccent);assert.notEqual(sb.artworkAccent,sr.artworkAccent);
   // Named fixed app theme leaves chrome alone, while stage opt-in matches
   // the same artwork gradient independently.
   for(const [p,v] of [[s,"studio"],[c,"cinema"]]){await p.bringToFront();await p.evaluate(()=>window.__entryFixture.setSettings({appTheme:"Warm Paper",matchArtwork:true}));await p.waitForFunction(()=>document.documentElement.getAttribute("data-theme")==="Warm Paper");await ready(p,v,"shell",false);await ready(p,v,"stage",true);await expectOpacity(p,.34);await sameStage(p);}
   const sl=await snapshot(s,"studio"),cl=await snapshot(c,"cinema");assert.equal(sl.background,cl.background);assert.equal(sl.stageDominant,sb.stageDominant);assert.equal(sl.artworkAccent,"");assert.equal(cl.artworkAccent,"");assert.notEqual(sl.effectiveAccent,sb.effectiveAccent);assert.notEqual(cl.effectiveAccent,cb.effectiveAccent);
   // Explicit source/opacity/blur/darkness skips the atmospheric override.
   for(const [p,v] of [[s,"studio"],[c,"cinema"]]){await p.bringToFront();await p.evaluate(()=>window.__entryFixture.setSettings({backgroundOpacity:.58,backgroundBlur:6,backgroundDarkness:.42}));await root(p,v).waitFor();await p.waitForFunction(sel=>document.querySelector(sel)?.getAttribute("data-room-backdrop")==="custom",v==="studio"?".studio-root":".cinema-root");await expectOpacity(p,.58);await sameStage(p);}
   for(const [p,v] of [[s,"studio"],[c,"cinema"]]){const custom=await snapshot(p,v);assert.equal(custom.mode,"custom");assert.equal(custom.imageFilter,"blur(6px)");assert.notEqual(custom.background,sb.background);}
   // Shell and stage matching are independent; the picture regains normal
   // opacity if stage opt-in is off, even with Match Artwork shell on.
   for(const [p,v] of [[s,"studio"],[c,"cinema"]]){await p.bringToFront();await p.evaluate(()=>window.__entryFixture.setSettings({backgroundOpacity:1,backgroundBlur:0,backgroundDarkness:.38,appTheme:"Match Artwork",matchArtwork:false}));await ready(p,v,"stage",false);await ready(p,v,"shell",true);await expectOpacity(p,1);assert.equal((await snapshot(p,v)).stageAccent,"");await sameStage(p);}
   for(const [p,v] of [[s,"studio"],[c,"cinema"]]){await p.bringToFront();await p.evaluate(()=>window.__entryFixture.setSettings({matchArtwork:true}));await ready(p,v,"stage",true);await p.evaluate(()=>window.__entryFixture.appear("no-art","none"));await ready(p,v,"stage",false);await ready(p,v,"shell",false);assert.equal((await snapshot(p,v)).stageDominant,"");await sameStage(p);assert.equal(await p.evaluate(()=>window.__entryFixture.commands.filter(c=>c==="save_settings").length),0);}
   await s.bringToFront();await action(s,"player-toggle").click();await s.waitForFunction(()=>window.__entryFixture.commands.includes("player_play_pause"));
   await c.bringToFront();
   // Native Cinema intentionally hides HUD pointer targets after inactivity.
   // Real movement wakes the controls; never bypass the pointer target.
   await c.mouse.move(24,24);await c.mouse.move(60,45);
   await c.waitForFunction(()=>!document.querySelector(".cinema-hud")?.classList.contains("is-hidden"));
   await action(c,"toggle").click();await c.waitForFunction(()=>window.__entryFixture.commands.includes("player_play_pause"));await c.keyboard.press("Escape");await c.waitForFunction(()=>window.__entryFixture.commands.includes("close_cinema_window"));
   return{red:sr.stageDominant,blue:sb.stageDominant,opacity:sr.imageOpacity,bothMatched:true};
  }finally{await close(s);await close(c);}
 });
 await check("Native Design card sizes, word timing, wrapping, compact clipping and pointer safety",async()=>{
  const p=await context.newPage();try{await p.setContent("<html><body></body></html>");await p.addStyleTag({content:css});await p.addScriptTag({path:geometryBundle});const rows=await p.evaluate(()=>window.nativeSceneGeometry());assert.equal(rows.length,56);
   const bad=rows.filter(r=>!r.contained||r.clippedWords||!r.futureHidden||!r.settledWords||!r.textMatches||!r.pointerSafe);
   assert.deepEqual(bad,[],"Native current lyric card/text clipped or timing/pointer changed");
   // Exact #39 baselines hit 362px and 18px standard type at fullscreen.
   // Verify material enlargement on normal listening and full-size Cinema,
   // while compact overlays retain a readable font without clipping.
   for(const r of rows){
    if(r.compact){assert.ok(r.fontSize>=9&&r.panelWidth<=r.stageWidth,"compact readability/width "+JSON.stringify(r));}
    else if(r.stageWidth>=800){assert.ok(r.panelWidth>=400&&r.fontSize>=19,"desktop scene still too small "+JSON.stringify(r));}
    else{assert.ok(r.panelWidth>=240&&r.fontSize>=13,"listening small scene not enlarged "+JSON.stringify(r));}
   }
   return{scenes:rows.length,full2560:rows.filter(r=>r.name==="cinema-2560"&&r.mode==="normal").map(r=>({style:r.style,width:r.panelWidth,font:r.fontSize})),compactRows:rows.filter(r=>r.compact).length};
  }finally{await p.close();}
 });
 await check("Actual compact overlay/floating remain usable with Native Design variants",async()=>{
  const o=await make("overlay",{}, {width:460,height:220});
  const f=await make("floating",{}, {width:360,height:150});
  try{
   await o.bringToFront();await o.locator(".overlay-stage-mount").waitFor();
   for(const style of ["Native Design","Native Design Money","Native Design Map","Native Design Notifications"]){
    await o.evaluate(style=>window.__entryFixture.setSettings({selectedStyle:style}),style);
    const label=style==="Native Design"?'[aria-label="Lyric conversation"]':style==="Native Design Notifications"?'[data-key="native-notification:1"]':'[data-key="native-card:1"]';
    await o.locator(label).waitFor({state:"visible"});if(style==="Native Design Money"||style==="Native Design Map")await o.waitForFunction(text=>document.querySelector(".ag-stage-dom")?.textContent.includes(text),style==="Native Design Money"?"Lyric received":"Next direction");await o.waitForFunction(()=>{const w=document.querySelector(".ag-stage-dom [data-verci-word='0']");return !!w&&Number(getComputedStyle(w).opacity)>.98});await settle(o);const boxContained=await o.evaluate(label=>{const stage=document.querySelector(".ag-stage-host").getBoundingClientRect(),card=document.querySelector(label).getBoundingClientRect();return card.left>=stage.left-2&&card.right<=stage.right+2&&card.top>=stage.top-2&&card.bottom<=stage.bottom+2;},label);assert.ok(boxContained,"actual compact variant clipped: "+style);
    assert.equal(await o.locator(".ag-stage-host").count(),1);assert.equal(await o.locator(".ag-stage-host").evaluate(el=>getComputedStyle(el).pointerEvents),"none");assert.equal(await o.locator("button,input,select,[data-action]").count(),0);
   }
   await f.bringToFront();await f.locator(".floating-lyric").waitFor();assert.equal(await f.locator("[data-tauri-drag-region]").count(),1);
   const bounds=await f.evaluate(()=>{const a=document.querySelector(".floating-card").getBoundingClientRect(),b=document.querySelector(".floating-lyric").getBoundingClientRect();return b.left>=a.left-1&&b.right<=a.right+1&&b.top>=a.top-1&&b.bottom<=a.bottom+1;});assert.ok(bounds,"floating lyric clipped");
   await action(f,"close").click();await f.waitForFunction(()=>window.__entryFixture.commands.includes("close_floating_window"));return{overlayVariants:4,floating:true};
  }finally{await o.close();await f.close();}
 });
 assert.deepEqual(errors,[],"Browser page errors");console.log("POLISH_SUMMARY",JSON.stringify({passed:results.filter(r=>r.pass).length,failed:results.filter(r=>!r.pass),errors}));if(results.some(r=>!r.pass))process.exitCode=1;
 }finally{await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1;});