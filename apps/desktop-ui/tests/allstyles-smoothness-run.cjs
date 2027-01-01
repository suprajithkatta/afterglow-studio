// Actual browser render + descendant-layout benchmark. 120 and 240 Hz simulate
// timeline increments only; they do not claim the display refreshes at those rates.
const {chromium}=require(process.env.PLAYWRIGHT_MODULE_PATH||"playwright");
const fs=require("node:fs"),path=require("node:path");
const ui=path.resolve(__dirname,"..");
const candidate=path.resolve(process.env.SMOOTHNESS_CANDIDATE_BUNDLE||path.join(__dirname,".allstyles-candidate.js"));
const baseline=process.env.SMOOTHNESS_BASELINE_BUNDLE?path.resolve(process.env.SMOOTHNESS_BASELINE_BUNDLE):null;
const count=Number(process.env.SMOOTHNESS_CASE_FRAMES||20);
if(!Number.isInteger(count)||count<12)throw new Error("SMOOTHNESS_CASE_FRAMES must be an integer >= 12");
const rates=(process.env.SMOOTHNESS_RATES||"60,120").split(",").map(x=>Number(x.trim()));
if(!rates.length||rates.some(rate=>![60,120,240].includes(rate))||new Set(rates).size!==rates.length)throw new Error("SMOOTHNESS_RATES must be a unique comma-separated selection of 60,120,240");
// Keep the 240 Hz timeline windows as long as the 120 Hz windows.
const samplesForRate=rate=>rate===240?count*2:count;
const abRate=rates.includes(240)?240:120;
const css=["tokens","studio","windows"].map(f=>fs.readFileSync(path.join(ui,"src","styles",f+".css"),"utf8")).join("\n");
(async()=>{
 const browser=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM_EXECUTABLE_PATH||undefined,args:JSON.parse(process.env.CHROMIUM_ARGS||"[]")});
 try {
  const errors=[],rows=[];
  const page=await browser.newPage({viewport:{width:1440,height:900},deviceScaleFactor:1});
  page.on("pageerror",e=>errors.push(String(e)));
  let current="";
  async function prepare(which) {
    if(current===which)return;
    await page.goto("about:blank");
    await page.setContent("<html><body style='margin:0'></body></html>");
    await page.addStyleTag({content:css});
    await page.addScriptTag({path:which==="baseline"?baseline:candidate});
    current=which;
  }
  await prepare(baseline?"baseline":"candidate");
  console.log("IDLE_START",JSON.stringify(await page.evaluate(()=>window.idleGaps())));
  const styles=await page.evaluate(()=>window.styles);
  if(styles.length!==19)throw new Error("Benchmark expected all 19 built-in styles");
  if(baseline) {
    for(const compact of [true,false])for(const style of ["Wall","Record","Magnetic Rose","Slot Machine"]) {
      for(const which of ["baseline","candidate","candidate","baseline"]) {
        await prepare(which);
        const row=await page.evaluate(([s,c,h,n])=>window.runScenario(s,c,h,n),[style,compact,abRate,samplesForRate(abRate)]);
        rows.push({which,...row});console.log("AB",JSON.stringify({which,...row}));
      }
    }
    console.log("IDLE_AFTER_AB",JSON.stringify(await page.evaluate(()=>window.idleGaps())));
  }
  await prepare("candidate");
  for(const hz of rates)for(const compact of [true,false])for(const style of styles){
    const row=await page.evaluate(([s,c,h,n])=>window.runScenario(s,c,h,n),[style,compact,hz,samplesForRate(hz)]);
    rows.push({which:"candidate-full",...row});console.log("CASE",JSON.stringify(row));
  }
  console.log("IDLE_END",JSON.stringify(await page.evaluate(()=>window.idleGaps())));
  console.log("ERRORS",JSON.stringify(errors));
  if(process.env.SMOOTHNESS_RESULT_FILE)fs.writeFileSync(path.resolve(process.env.SMOOTHNESS_RESULT_FILE),JSON.stringify({rows,errors},null,2));
  if(errors.length||rows.some(row=>!row.match||row.empty))throw new Error("Browser scene continuity check failed");
 } finally { await browser.close(); }
})().catch(e=>{console.error(e);process.exitCode=1});
