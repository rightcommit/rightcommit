// Personal settings, Pi with a local server: which changes keep the saved key for Test connection. A fake Pi records the key it receives.
const assert=require('node:assert/strict'),fs=require('node:fs'),os=require('node:os'),path=require('node:path'),{spawn}=require('node:child_process');
const {chromium}=require(process.env.PLAYWRIGHT_MODULE||'playwright');
(async()=>{
 const dir=fs.mkdtempSync(path.join(os.tmpdir(),'pi-key-')),base='http://127.0.0.1:18397',bin=path.join(dir,'bin'),log=path.join(dir,'calls');fs.mkdirSync(bin);
 fs.writeFileSync(path.join(bin,'pi'),`#!/bin/sh
echo "key=$PI_LOCAL_API_KEY args=$*" >> ${log}
[ "$PI_LOCAL_API_KEY" = good-llama-key ] || { echo '{"type":"error","message":"401 Unauthorized"}'; exit 1; }
echo '{"type":"message_end","message":{"role":"assistant","stopReason":"stop","content":[{"type":"text","text":"OK"}]}}'
`,{mode:0o755});
 const env={PATH:bin+':'+process.env.PATH,HOME:dir,NODO_DATA:dir,NODO_LISTEN:'127.0.0.1:18397',NODO_SECURE_COOKIE:'0',RIGHTCOMMIT_UPDATE_CHECK:'0'};
 const server=spawn(path.resolve('target/debug/rightcommit'),[],{cwd:dir,env,stdio:'ignore'});let browser;
 try{
  for(let i=0;i<100;i++){try{if((await fetch(base+'/healthz')).ok)break}catch{}await new Promise(r=>setTimeout(r,100))}
  browser=await chromium.launch({channel:'chrome',headless:true});const page=await browser.newPage(),errors=[];page.on('pageerror',e=>errors.push(e.message));page.setDefaultTimeout(8000);
  await page.addInitScript(()=>localStorage.setItem('rightcommit.hideAgentSetupNotice','true'));
  const h={'X-Nodo-Request':'1'};
  await page.request.post(base+'/api/auth/register',{headers:h,data:{email:'a@test.local',password:'temporary-password'}});
  const s=await (await page.request.get(base+'/api/settings')).json();
  const r=await page.request.patch(base+'/api/settings',{headers:h,data:{revision:s._revision,changes:{agents:{pi:{provider:'local',base_url:'https://llama.example/v1',model:'model-a',api_key:'good-llama-key'}}}}});assert(r.ok());
  await page.goto(base);await page.locator('#app').waitFor();await page.evaluate(()=>settingsDialog('agents'));
  const f=n=>page.locator('#settings-form [name='+n+']'),note=page.locator('[data-pi-new-server-note]'),preview=()=>f('key_pi').getAttribute('placeholder');
  const test=async(ok,model)=>{await page.locator('[data-action=pi-check]').click();await page.waitForFunction(text=>document.querySelector('[data-pi-status]').textContent===text,ok?'Pi connection successful. The model responded correctly.':'Pi authentication failed. Check the API key for the selected provider.');
   const last=fs.readFileSync(log,'utf8').trim().split('\n').pop();assert(last.startsWith('key='+(ok?'good-llama-key ':'local ')),last);assert(last.includes('--model '+model+' '),last);await page.evaluate(()=>{document.querySelector('[data-pi-status]').textContent=''})};
  await test(true,'model-a');
  // Another model, or another path on the same server: the saved key is used without typing it or saving.
  await f('model_pi').fill('model-b');await test(true,'model-b');
  await f('base_url_pi').fill('https://llama.example/openai/v1');assert.equal(await preview(),'good-...key');assert(await note.isHidden());await test(true,'model-b');
  // Another server: the saved key is neither shown nor sent, and a typed key works without saving.
  await f('base_url_pi').fill('https://other.example/v1');assert.equal(await preview(),'');assert(await note.isVisible());await test(false,'model-b');
  await f('key_pi').fill('good-llama-key');await test(true,'model-b');await f('key_pi').fill('');
  // Back to the first server: the preview returns. Saving model and path keeps the key.
  await f('base_url_pi').fill('https://llama.example');assert.equal(await preview(),'good-...key');assert(await note.isHidden());await test(true,'model-b');
  // Requests for a missing result: default 1, limited to 0-5 and saved.
  assert.equal(await f('result_retries_pi').inputValue(),'1');await f('result_retries_pi').fill('4');assert.equal(await page.locator('[data-pi-retries]').innerText(),'4');
  if(process.env.SHOT)await page.locator('.settings-range').scrollIntoViewIfNeeded().then(()=>page.screenshot({path:process.env.SHOT}));
  await page.evaluate(()=>saveSettings());
  let pi;for(let i=0;i<50;i++){pi=(await (await page.request.get(base+'/api/settings')).json()).agents.pi;if(pi.model==='model-b')break;await page.waitForTimeout(100)}
  assert.deepEqual([pi.model,pi.base_url,pi.api_key_preview],['model-b','https://llama.example','good-...key']);
  assert.equal(pi.result_retries,4);
  await page.locator('[data-action=pi-check]').waitFor();assert.equal(await f('result_retries_pi').inputValue(),'4');await test(true,'model-b');
  const now=await (await page.request.get(base+'/api/settings')).json();
  assert.equal((await page.request.patch(base+'/api/settings',{headers:h,data:{revision:now._revision,changes:{agents:{pi:{result_retries:6}}}}})).status(),400);
  // Another server saved without a key: no saved key is sent, and the first server's key returns before and after saving.
  const save=async url=>{await f('base_url_pi').fill(url);await page.evaluate(()=>saveSettings());await page.waitForFunction(url=>app.settings.agents.pi.base_url===url,url);await page.locator('[data-action=pi-check]').waitFor()};
  await save('https://other.example/v1');assert.equal(await preview()||'','');assert(await note.isVisible());await test(false,'model-b');
  await f('base_url_pi').fill('https://llama.example/v1');assert.equal(await preview(),'good-...key');assert(await note.isHidden());await test(true,'model-b');
  await save('https://llama.example/v1');assert.equal(await preview(),'good-...key');assert(await note.isHidden());await test(true,'model-b');
  // A removal concerns the server in the URL field: moving to another server drops it.
  const clear=page.locator('[data-action=clear-key][data-field=key_pi]');
  await clear.click();assert.equal(await f('key_pi').inputValue(),'__CLEAR__');await f('base_url_pi').fill('https://other.example/v1');assert.equal(await f('key_pi').inputValue(),'');
  await f('base_url_pi').fill('https://llama.example/v1');assert.equal(await preview(),'good-...key');await clear.click();await save('https://llama.example/v2');await test(false,'model-b');
  await save('https://other.example/v1');await save('https://llama.example/v1');assert.equal(await preview()||'','');await test(false,'model-b');
  assert.deepEqual(errors,[]);console.log('PASS: each local server keeps its own Pi key across model, path and server changes, is never shown or sent to another server, and is removed alone; the number of requests for a missing result is saved and limited');
 }finally{await browser?.close();server.kill('SIGINT');fs.rmSync(dir,{recursive:true,force:true})}
})().catch(e=>{console.error(e);process.exit(1)});
