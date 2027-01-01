// Compare bundles compiled from the base and candidate trees with the same fixture.
const { chromium }=require(process.env.PLAYWRIGHT_MODULE_PATH || 'playwright');
const fs=require('node:fs'), path=require('node:path');
const ui=path.resolve(__dirname,'..');
const css=['tokens','studio','windows'].map(f=>fs.readFileSync(path.join(ui,'src','styles',f+'.css'),'utf8')).join('\n');
(async()=>{
 const browser=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM_EXECUTABLE_PATH||undefined,args:JSON.parse(process.env.CHROMIUM_ARGS||'[]')});
 const all={baseline:[],candidate:[]};
 try{
  const checker=await browser.newPage({viewport:{width:1440,height:900}});
  await checker.setContent('<html><body></body></html>');
  await checker.addScriptTag({path:path.join(__dirname,'.scene-reconcile-check.js')});
  const correctness=await checker.evaluate(()=>window.sceneReconcileResult);
  console.log('RECONCILIATION',JSON.stringify(correctness)); if(!correctness||correctness.errors.length)throw new Error('Reconciliation correctness failure');
  await checker.close();
  for(const kind of ['baseline','candidate','candidate','baseline']){
   const page=await browser.newPage({viewport:{width:1440,height:900}});await page.setContent('<html><body></body></html>');
   await page.addStyleTag({content:css});
   await page.addScriptTag({path:path.resolve(process.env[kind==='baseline'?'SMOOTHNESS_BASELINE_BUNDLE':'SMOOTHNESS_CANDIDATE_BUNDLE']||path.join(__dirname,kind==='baseline'?'.baseline-smoothness.js':'.candidate-smoothness.js'))});
   const results=await page.evaluate(()=>window.runSmoothnessBench(28));
   all[kind].push(results);
   console.log(kind,JSON.stringify(results));await page.close();
  }
  for(const [kind,runs] of Object.entries(all)) {
   const rows=runs.flat();
   if(rows.some(row=>!row.equivalent))throw new Error(kind+' does not match fresh scene markup');
   console.log('SUMMARY',kind,JSON.stringify({
    cases:rows.length, frames:rows.reduce((n,r)=>n+r.frames,0),
    averageCaseP95RenderLayoutMs:rows.reduce((n,r)=>n+r.p95RenderLayoutMs,0)/rows.length,
    averageCaseP95FrameIntervalMs:rows.reduce((n,r)=>n+r.p95FrameIntervalMs,0)/rows.length,
    stableSceneFrames:rows.reduce((n,r)=>n+r.stableSceneFrames,0),
    keptRoot:rows.reduce((n,r)=>n+r.keptRoot,0)
   }));
  }
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1});
