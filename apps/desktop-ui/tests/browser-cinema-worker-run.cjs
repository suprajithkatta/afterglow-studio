const { chromium } = require(process.env.PLAYWRIGHT_MODULE_PATH || "playwright");
const assert = require("node:assert/strict");
const base = process.env.AFTERGLOW_QA_URL || "http://127.0.0.1:4175";
(async () => {
  const browser = await chromium.launch({
    headless:true,
    executablePath:process.env.CHROMIUM_EXECUTABLE_PATH || undefined,
    args:process.env.CHROMIUM_ARGS ? JSON.parse(process.env.CHROMIUM_ARGS) : []
  });
  try {
    for (const blockedOffscreen of [false,true]) {
      const page = await browser.newPage({viewport:{width:1024,height:768}});
      try {
        const errors=[];
        page.on("pageerror", error=>errors.push(error.message));
        await page.addInitScript(blocked => {
          window.__testTrace=[];
          window.__agNativeFullscreenQaTrace=(s,d)=>window.__testTrace.push({s,d});
          if(blocked)Object.defineProperty(HTMLCanvasElement.prototype,"transferControlToOffscreen",{value:undefined,configurable:true});
        }, blockedOffscreen);
        await page.goto(base+"/tests/cinema-worker.html?view=cinema");
        await page.locator(".cinema-root").waitFor({timeout:10000});
        await page.waitForFunction(()=>window.__testTrace.some(e=>e.s==="cinema-first-frame"),undefined,{timeout:10000});
        assert.equal(await page.locator(".ag-stage-webgl").count(),0);
        await page.getByRole("button",{name:"Shader",exact:true}).click();
        await page.waitForFunction(()=>window.__testTrace.some(e=>e.s==="cinema-shader-worker-first-frame"||e.s==="cinema-shader-fallback"),undefined,{timeout:16000});
        const trace=await page.evaluate(()=>window.__testTrace);
        if(blockedOffscreen){
          assert.ok(trace.some(e=>e.s==="cinema-shader-fallback"&&e.d.kind==="unsupported"));
        }else{
          assert.ok(trace.some(e=>e.s==="cinema-shader-worker-first-frame"));
          assert.ok(trace.some(e=>e.s==="cinema-shader-worker-ready"&&e.d.compiledModes===10&&e.d.totalModes===10));
          const modes=await page.evaluate(()=>window.testCinemaWorkerModes());
          assert.deepEqual(modes,[0,1,2,3,4,5,6,7,8,9]);
        }
        await page.keyboard.press("Escape");
        await page.waitForFunction(()=>window.__controls.calls.includes("exit"),undefined,{timeout:5000});
        assert.deepEqual(errors,[]);
        console.log("PASS", blockedOffscreen?"2D fallback keeps Cinema Escape functional":"real Cinema worker renders all ten shader modes and Escape stays functional");
      } finally { await page.close(); }
    }
  } finally { await browser.close(); }
})().catch(error=>{console.error(error);process.exitCode=1;});
