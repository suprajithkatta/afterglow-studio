const {chromium}=require(process.env.PLAYWRIGHT_MODULE_PATH||"playwright"),path=require("node:path");
(async()=>{
 const browser=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM_EXECUTABLE_PATH,args:JSON.parse(process.env.CHROMIUM_ARGS||"[]")});
 try {
  const page=await browser.newPage({viewport:{width:2560,height:1600},deviceScaleFactor:1});
  const errors=[];page.on("pageerror",e=>errors.push(String(e)));
  await page.setContent("<html><body style='margin:0'></body></html>");await page.addScriptTag({path:path.join(__dirname,"graph-support.js")});
  console.log("PURE",await page.evaluate(()=>window.runPureGraphChecks()));
  for(const style of ["Branches","Web"])for(const compact of [true,false])for(const sample of [true,false]){
    console.log("CASE",JSON.stringify(await page.evaluate(([s,c,p])=>window.runGraphBrowser(s,c,p),[style,compact,sample])));
  }
  console.log("ERRORS",JSON.stringify(errors));if(errors.length)throw new Error("Page errors");
 } finally {await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1});
