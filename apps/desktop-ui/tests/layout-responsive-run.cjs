// Real Chromium UI reachability and keyboard regression for the listening / immersive shell.
// Uses the full renderer catalog and synthetic fixture only; no real player, files or media.
const {chromium}=require(process.env.PLAYWRIGHT_MODULE_PATH||"playwright");
const fs=require("node:fs"),path=require("node:path"),assert=require("node:assert/strict");
const ui=path.resolve(__dirname,"..");
const bundle=process.env.AFTERGLOW_CONTROLS_BUNDLE||path.join(ui,"node_modules",".cache","afterglow-all-controls.js");
const css=["tokens","studio","windows"].map(f=>fs.readFileSync(path.join(ui,"src","styles",f+".css"),"utf8")).join("\n");
const widths=[[820,720],[1024,768],[1280,800],[1440,900],[1920,1080],[2560,1600]];
const results=[];
const test=async(name,fn)=>{try{const details=await fn();results.push({name,pass:true,details});console.log("PASS",name,JSON.stringify(details||{}));}catch(e){results.push({name,pass:false,error:String(e)});console.error("FAIL",name,String(e));}};
const open=(page,name)=>page.locator('[data-action="'+name+'"]:visible').first();
const library=page=>page.locator("#studio-library");
const controls=page=>page.locator("#studio-controls");
const root=page=>page.locator(".studio-root");
async function closeDrawer(page) {
 if(await library(page).isVisible())await library(page).locator('[data-action="close-sidebar"]').click();
 if(await controls(page).isVisible())await controls(page).locator('[data-action="close-inspector"]').click();
 await library(page).waitFor({state:"hidden"});await controls(page).waitFor({state:"hidden"});
}
async function showDrawer(page,kind,keyboard=false) {
 const panel=kind==="library"?library(page):controls(page);
 if(await panel.isVisible())return panel;
 await closeDrawer(page);
 const toggle=open(page,kind==="library"?"toggle-sidebar":"toggle-inspector");
 await toggle.waitFor({state:"visible"});
 if(keyboard){await toggle.focus();await toggle.press("Enter");}else await toggle.click();
 await panel.waitFor({state:"visible"});
 return panel;
}
async function hit(locator) {
 await locator.scrollIntoViewIfNeeded();
 const p=await locator.evaluate(el=>{
  const r=el.getBoundingClientRect(),x=r.left+r.width/2,y=r.top+r.height/2;
  const picked=document.elementFromPoint(x,y);
  return {ok:r.width>0&&r.height>0&&x>=0&&x<innerWidth&&y>=0&&y<innerHeight&&(picked===el||el.contains(picked)),x,y,found:picked?.outerHTML.slice(0,120),action:el.getAttribute("data-action")};
 });
 assert.ok(p.ok,"blocked/offscreen target "+JSON.stringify(p));
}
async function auditPanel(panel) {
 const elements=panel.locator("button:visible,select:visible,input:visible,textarea:visible,[role=button]:visible");
 const count=await elements.count(),unnamed=[],blocked=[];
 for(let i=0;i<count;i++){
   const el=elements.nth(i);
   if(await el.isDisabled())continue;
   const semantic=await el.evaluate(e=>{
     const label=e.getAttribute("aria-label")?.trim()||e.getAttribute("title")?.trim()||
       e.getAttribute("aria-labelledby")?.split(/\s+/).map(id=>document.getElementById(id)?.textContent||"").join(" ").trim()||
       Array.from(e.labels||[]).map(l=>l.textContent).join(" ").trim()||((e.tagName==="BUTTON"||e.getAttribute("role")==="button")?e.textContent?.trim():"");
     return {name:label,action:e.getAttribute("data-action"),kind:e.tagName,hidden:!!e.closest('[aria-hidden="true"],[inert]')};
   });
   if(!semantic.name||semantic.hidden)unnamed.push(semantic);
   try{await hit(el)}catch(e){blocked.push(String(e))}
 }
 assert.deepEqual(unnamed,[],"unnamed or inaccessible enabled controls");
 assert.deepEqual(blocked,[],"controls blocked despite scrolling");
 return count;
}
async function tabAudit(page,panel,steps=24) {
 const seen=new Set();
 for(let i=0;i<steps;i++){
   await page.keyboard.press(i===steps-1?"Shift+Tab":"Tab");
   const focus=await page.evaluate(id=>{const e=document.activeElement;return {tag:e?.tagName,id:e?.id,action:e?.getAttribute("data-action"),hidden:!!e?.closest('[aria-hidden="true"],[inert],.is-hidden'),inPanel:!!e&&!!document.getElementById(id)?.contains(e)};},await panel.getAttribute("id"));
   assert.equal(focus.hidden,false,"keyboard focused hidden control");
   assert.equal(focus.inPanel,true,"drawer let keyboard focus escape to blocked background: "+JSON.stringify(focus));
   if(focus.action)seen.add(focus.action);
 }
 assert.ok(seen.size>=2,"keyboard cannot traverse drawer controls");
 return seen.size;
}
async function setStudioView(page,view) {
 await closeDrawer(page);
 if(await root(page).getAttribute("data-studio-view")!==view){
   const btn=open(page,view==="immersive"?"toggle-immersive":"show-listening");
   await hit(btn);await btn.click();
   await page.waitForFunction(v=>document.querySelector(".studio-root")?.getAttribute("data-studio-view")===v,view);
 }
}
(async()=>{
 const browser=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM_EXECUTABLE_PATH||undefined,args:JSON.parse(process.env.CHROMIUM_ARGS||"[]")});
 const context=await browser.newContext({viewport:{width:1280,height:800}});
 try {
   const page=await context.newPage();const pageErrors=[];page.on("pageerror",e=>pageErrors.push(e.message));
   await page.setContent('<html><body><div id="app"></div></body></html>');
   await page.evaluate(()=>{globalThis.__fixtureView="studio";const original=HTMLCanvasElement.prototype.getContext;HTMLCanvasElement.prototype.getContext=function(type,...args){if(type.startsWith("webgl"))throw Error("Main-thread WebGL forbidden");return original.call(this,type,...args);};});
   await page.addStyleTag({content:css});await page.addScriptTag({path:bundle});
   await root(page).waitFor();
   await test("initial shell opens immersive/listening modes without native fullscreen",async()=>{
     assert.equal(await root(page).getAttribute("data-studio-view"),"listening");
     assert.equal(await library(page).isVisible(),false);assert.equal(await controls(page).isVisible(),false);
     await setStudioView(page,"immersive");await setStudioView(page,"listening");
     assert.equal(await page.evaluate(()=>globalThis.__controls.calls.includes("cinema")),false);
   });
   for(const [w,h] of widths){
     for(const view of ["listening","immersive"]){
       await test(w+"×"+h+" "+view+" layout, primary controls, drawer focus",async()=>{
         await page.setViewportSize({width:w,height:h});await setStudioView(page,view);
         const geometry=await page.evaluate(()=>{const stage=document.querySelector(".stage-frame")?.getBoundingClientRect();return{scrollWidth:document.documentElement.scrollWidth,viewport:innerWidth,stageW:stage?.width,stageH:stage?.height,shader:!!document.querySelector(".ag-stage-webgl"),stagePointer:getComputedStyle(document.querySelector(".ag-stage-host")).pointerEvents};});
         assert.ok(geometry.scrollWidth<=w+1,"horizontal page overflow "+JSON.stringify(geometry));
         assert.ok(geometry.stageW>Math.min(w*.4,500)&&geometry.stageH>120,"stage squeezed "+JSON.stringify(geometry));
         assert.equal(geometry.stagePointer,"none");
         assert.equal(await page.locator('.ag-stage-host').count(),1);
         for(const a of ["toggle-sidebar","toggle-inspector","toggle-floating","toggle-cinema","open-lyrics-controls","toggle-overlay-quick","scrub-preview","toggle-preview"]){const b=open(page,a);await b.waitFor({state:"visible"});await hit(b);}
         let n=0;
         for(const kind of ["library","controls"]){
           const panel=await showDrawer(page,kind,true);
           const other=kind==="library"?controls(page):library(page);assert.equal(await other.isVisible(),false);
           const role=await panel.evaluate(el=>el.getAttribute("role")||(el.tagName==="ASIDE"?"complementary":null));
           assert.ok(role==="dialog"||role==="complementary"||role==="navigation","drawer lacks structural role "+role);
           assert.ok(await panel.getAttribute("aria-label")||await panel.getAttribute("aria-labelledby"),"drawer lacks accessible name");
           const focusN=await tabAudit(page,panel,16);n+=focusN;
           const representative=kind==="library"?['[data-style="Ship"]','[data-style="Native Design Notifications"]','[data-engine="Presets"]','[data-exp="Notification Flow"]']:['[data-action="select-player"]','[data-action="select-shader"]','[data-action="bg-position"]','[data-action="open-editor"]','[data-action="toggle-overlay"]'];
           for(const selector of representative){const item=panel.locator(selector+":visible").first();await item.waitFor({state:"visible"});if(!await item.isDisabled())await hit(item);}
           await page.keyboard.press("Escape");await panel.waitFor({state:"hidden"});
           const expected=kind==="library"?"toggle-sidebar":"toggle-inspector";
           assert.equal(await page.evaluate(()=>document.activeElement?.getAttribute("data-action")),expected,"focus not returned to drawer opener");
         }
         await open(page,"toggle-preview").click();await page.waitForFunction(()=>globalThis.__controls.app.state.samplePreviewPlaying===true&&globalThis.__controls.calls.at(-1)?.startsWith("preview:true:"));
         await open(page,"toggle-preview").click();await page.waitForFunction(()=>globalThis.__controls.app.state.samplePreviewPlaying===false&&globalThis.__controls.calls.at(-1)?.startsWith("preview:false:"));
         return {stageW:geometry.stageW,stageH:geometry.stageH,tabActions:n};
       });
     }
   }
   // Exercise every visible renderer catalog item, not merely count cards.
   await page.setViewportSize({width:820,height:720});await setStudioView(page,"listening");
   await test("all 19 classic styles, 8 engines, 22 presets, 30 motion systems, 20 Kinetic Pro presets are reachable and save",async()=>{
     const catalog=await page.evaluate(()=>globalThis.__controls.catalog);
     let count=0;
     const selectEach=async(selector,attr,ids,setting)=>{
       for(const id of ids){
         await showDrawer(page,"library");
         // Exact identity, not substring search, for names such as Fisheye / Fisheye Visual.
         const exact=library(page).locator(selector+"["+attr+"="+JSON.stringify(id)+"]:visible").first();
         await exact.waitFor({state:"visible"});await hit(exact);await exact.click();
         await page.waitForFunction(([k,v])=>{const s=globalThis.__controls.settings;return k==="activePreset"?s.kineticTypography?.activePreset===v:s[k]===v},[setting,id]);
         count++;
       }
     };
     for(const [set,selector,attr,key] of [[catalog.styles.map(x=>x.id),'[data-action="select-style"]','data-style','selectedStyle'],[catalog.engines,'[data-action="select-engine"]','data-engine','selectedEngine']]){
       await selectEach(selector,attr,set,key);
     }
     const pickEngine=async(name)=>{await showDrawer(page,"library");await library(page).locator('[data-engine='+JSON.stringify(name)+']').click();await page.waitForFunction(v=>globalThis.__controls.settings.selectedEngine===v,name);};
     await pickEngine("Presets");
     await selectEach('[data-action="select-preset"]',"data-id",catalog.presets.map(x=>x.id),"selectedPreset");
     await pickEngine("Motion 30");
     await selectEach('[data-action="select-motion-system"]',"data-id",catalog.motionSystems.map(x=>x.id),"selectedMotionSystem");
     await showDrawer(page,"library");await library(page).locator('[data-exp="Kinetic Pro"]').click();await page.waitForFunction(()=>globalThis.__controls.settings.activeExperience==="Kinetic Pro");
     await selectEach('[data-action="select-kinetic-preset"]',"data-id",catalog.kineticPresets,"activePreset");
     assert.equal(count,19+8+22+30+20);
     await closeDrawer(page);return {catalogSelections:count};
   });
   await test("scene-specific inspector controls are named, reachable and not clipped",async()=>{
     let audited=0;
     for(const [selector,expected] of [
       ['[data-engine="Kinetic"]',["toggle-grain"]],
       ['[data-engine="Presets"]',["motion-mat","motion-cam","preset-intensity","toggle-auto-preset","toggle-ambient","toggle-grain"]],
       ['[data-engine="Motion 30"]',["toggle-auto-motion","toggle-semantic","motion-comp","motion-art","motion-mat","motion-cam","motion-speed","motion-depth","motion-particles","motion-complexity"]],
       ['[data-exp="Kinetic Pro"]',["kt-weight","kt-size","kt-letter","kt-word","kt-speed","kt-duration","kt-blur","kt-glow","kt-audio","kt-highlight"]],
       ['[data-exp="Notification Flow"]',["nf-cards","nf-width","nf-height","nf-radius","nf-tint","nf-border","nf-glow","nf-audio"]]
     ]){
       await showDrawer(page,"library");await library(page).locator(selector).click();
       const panel=await showDrawer(page,"controls");
       for(const name of expected)assert.equal(await panel.locator('[data-action="'+name+'"]').count(),1,"missing conditional setting "+name);
       audited+=await auditPanel(panel);await closeDrawer(page);
     }
     return{audited};
   });
   await test("derived scrubber progress and custom listening backdrop stay synchronized",async()=>{
     await closeDrawer(page);await setStudioView(page,"listening");
     const scrub=open(page,"scrub-preview");
     await scrub.focus();await scrub.press("Home");await scrub.press("ArrowRight");
     const ratio=await scrub.evaluate(el=>({actual:el.style.getPropertyValue("--scrub-progress").trim(),expected:(100*Number(el.value)/Number(el.max)).toFixed(2)+"%"}));
     assert.equal(ratio.actual,ratio.expected,"scrubber visual progress not derived from actual input value");
     const panel=await showDrawer(page,"controls");const source=panel.locator('[data-action="bg-source"]');
     await source.selectOption("Color Theme");await page.waitForFunction(()=>globalThis.__controls.settings.backgroundSourceMode==="Color Theme");
     assert.equal(await root(page).getAttribute("data-room-backdrop"),"custom");
     await source.selectOption("Original Image");await page.waitForFunction(()=>globalThis.__controls.settings.backgroundSourceMode==="Original Image");
     await closeDrawer(page);
     const drawer=await showDrawer(page,"library");const back=page.locator(".drawer-backdrop"),bounds=await back.boundingBox();assert.ok(bounds);
     await back.click({position:{x:Math.max(1,bounds.width-10),y:Math.max(1,bounds.height-10)}});await drawer.waitFor({state:"hidden"});
   });
   await test("live dock and overlay shortcuts dispatch real mock commands; Lyrics opens correct drawer",async()=>{
     await closeDrawer(page);await page.evaluate(()=>globalThis.__controls.live());
     await page.waitForFunction(()=>document.querySelector('.transport-play')?.getAttribute("data-action")==="player-toggle");
     const play=open(page,"player-toggle");await hit(play);await play.click();await page.waitForFunction(()=>globalThis.__controls.calls.includes("toggle"));
     for(const key of ["player-prev","player-next"]) {const btn=open(page,key);await hit(btn);await btn.click();}
     await page.waitForFunction(()=>["previous","next"].every(k=>globalThis.__controls.calls.includes(k)));
     await open(page,"toggle-overlay-quick").click();await page.waitForFunction(()=>globalThis.__controls.settings.overlayEnabled);
     await open(page,"open-lyrics-controls").click();await controls(page).waitFor({state:"visible"});
     const check=controls(page).locator('[data-action="toggle-overlay"]');assert.equal(await check.isChecked(),true);
     await check.uncheck();await page.waitForFunction(()=>!globalThis.__controls.settings.overlayEnabled);
     await closeDrawer(page);
     await page.evaluate(()=>globalThis.__controls.noSeek());
     for(const key of ["player-prev","player-next","scrub-preview"])assert.equal(await open(page,key).isDisabled(),true);
   });
   assert.deepEqual(pageErrors,[],"browser errors");
   console.log(JSON.stringify(results));if(results.some(x=>!x.pass))process.exitCode=1;
 }finally{await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1;});