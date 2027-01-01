/* Synthetic privacy integration through real production main.ts and native IPC mock. */
const {chromium}=require(process.env.PLAYWRIGHT_MODULE_PATH||"playwright");
const fs=require("node:fs"),path=require("node:path"),assert=require("node:assert/strict");
const ui=path.resolve(__dirname,"..");
const bundle=process.env.AFTERGLOW_ENTRY_FIXTURE||path.join(ui,"node_modules",".cache","afterglow-entry-fixture.js");
const css=["tokens","studio","windows"].map(f=>fs.readFileSync(path.join(ui,"src","styles",f+".css"),"utf8")).join("\n");
const markers=["synthetic-url-value","c3ludGhldGljLWJhc2lj","synthetic-labelled-value","SyntheticPerson","synthetic-private-listening"];
const action=(page,name)=>page.locator('[data-action="'+name+'"]:visible').first();
async function privateText(page,locator){
 const text=await page.locator(locator).textContent();
 for(const marker of markers)assert.ok(!text.includes(marker),"Private fixture marker was displayed");
 assert.equal(await page.locator("#injected-privacy").count(),0,"Raw error DOM injection");
 return text;
}
(async()=>{
 const browser=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM_EXECUTABLE_PATH||undefined,args:JSON.parse(process.env.CHROMIUM_ARGS||"[]")});
 const context=await browser.newContext({viewport:{width:1280,height:850}});
 const errors=[],results=[];
 const check=async(name,test)=>{try{await test();results.push(name);console.log("PASS",name)}catch(e){console.log("FAIL",name,String(e));process.exitCode=1}};
 async function make(view,opts={}){
  const p=await context.newPage();p.setDefaultTimeout(8000);p.on("pageerror",e=>errors.push(e.name));
  await p.route("**/*",r=>r.request().url().startsWith("http://afterglow.fixture/")?r.fulfill({status:200,contentType:"text/html",body:'<html><body><div id="app"></div></body></html>'}):r.abort());
  await p.addInitScript(opts=>{window.__entryFixtureOptions=opts;},opts);
  await p.goto("http://afterglow.fixture/?view="+view);await p.addStyleTag({content:css});await p.addScriptTag({path:bundle});
  await p.waitForFunction(()=>["mounted","failed"].includes(document.documentElement.dataset.afterglowBoot));
  return p;
 }
 try{
 await check("Boot error redacts URLs, labelled secrets, Basic auth, path and avoids raw HTML",async()=>{
   const p=await make("studio",{bootFailure:true});
   try{assert.equal(await p.locator("html").getAttribute("data-afterglow-boot"),"failed");const text=await privateText(p,"#app");assert.match(text,/Failed to initialize/);assert.match(text,/redacted/);}
   finally{await p.close();}
 });
 await check("Diagnostics hide private paths, history and labelled errors; refresh and clear work",async()=>{
   const p=await make("studio",{scenario:"connected"});
   try{assert.equal(await p.locator("html").getAttribute("data-afterglow-boot"),"mounted");await action(p,"open-lyrics-controls").click();await action(p,"open-diagnostics").click();await p.locator(".log-box").waitFor();const text=await privateText(p,".modal-sheet");assert.match(text,/Windows media track detected/);assert.match(text,/Lyrics lookup finished/);assert.match(text,/redacted/);
   await action(p,"refresh-diagnostics").click();await p.waitForFunction(()=>window.__entryFixture.commands.filter(x=>x==="get_diagnostics").length>=2);
   await action(p,"clear-diagnostics").click();await p.waitForFunction(()=>document.querySelector(".log-box")?.textContent.includes("No entries"));await p.locator(".modal-footer [data-action=close-modal]").click();await p.locator(".modal-sheet").waitFor({state:"detached"});}
   finally{await p.close();}
 });
 await check("Credential input masked, retained across unrelated settings events, one IPC save/clear, generic rejection",async()=>{
   const p=await make("settings");
   try{assert.equal(await p.locator("html").getAttribute("data-afterglow-boot"),"mounted");await p.waitForFunction(()=>window.__entryFixture.commands.includes("get_credential_status"));
   for(const acct of ["musixmatch.apiKey","cider.appToken"]){
     const input=p.locator('[data-cred-input="'+acct+'"]');assert.equal(await input.getAttribute("type"),"password");assert.equal(await input.getAttribute("autocomplete"),"new-password");
     await input.fill("synthetic-credential-only");await p.evaluate(()=>window.__entryFixture.setSettings({keepAwake:true}));await p.waitForTimeout(80);assert.equal(await input.inputValue(),"synthetic-credential-only");assert.ok(!(await p.locator("#app").innerHTML()).includes("synthetic-credential-only"));
     await p.evaluate(()=>window.__entryFixture.rejectCredential(true));await p.locator('[data-cred-save="'+acct+'"]').click();await p.locator("[role=alert]").waitFor();const msg=await p.locator("[role=alert]").textContent();assert.match(msg,/Save credential failed/);assert.ok(!msg.includes("synthetic-credential-only"));
     await p.evaluate(()=>window.__entryFixture.rejectCredential(false));await p.locator('[data-cred-save="'+acct+'"]').click();await p.waitForFunction(a=>document.querySelector('[data-cred-input="'+a+'"]').value==="",acct);
     assert.equal(await p.evaluate(a=>window.__entryFixture.credentialStatus[a==="musixmatch.apiKey"?"musixmatchConfigured":"ciderConfigured"],acct),true);
     await p.locator('[data-cred-clear="'+acct+'"]').click();await p.waitForFunction(a=>!window.__entryFixture.credentialStatus[a==="musixmatch.apiKey"?"musixmatchConfigured":"ciderConfigured"],acct);
   }
   const count=await p.evaluate(()=>window.__entryFixture.commands.filter(c=>c==="set_provider_credential").length);assert.equal(count,4);
   assert.ok(!(await p.evaluate(()=>Object.values(localStorage).join(" ")+Object.values(sessionStorage).join(" "))).includes("synthetic-credential-only"));
   }finally{await p.close();}
 });
 }finally{await context.close();await browser.close();}
 console.log("PRIVACY_ENTRY_SUMMARY",JSON.stringify({passed:results.length,errors}));if(errors.length||results.length!==3)process.exitCode=1;
})().catch(e=>{console.error(e.name);process.exitCode=1});
