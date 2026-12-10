// The tool label over a running Task names a tool that is still running. Pi runs the tool calls of
// one message together: here web_fetch starts first and keeps going after ls has ended, so the
// label must go back to web_fetch, in the first run and in the run after a rework from a Review.
// Disposable local instance, fake Pi, no model calls.
const fs=require('node:fs'),os=require('node:os'),path=require('node:path'),assert=require('node:assert/strict'),{spawn}=require('node:child_process');
const {chromium}=require(process.env.PLAYWRIGHT_MODULE||'playwright');
(async()=>{
 const dir=fs.mkdtempSync(path.join(os.tmpdir(),'tool-label-')),bin=path.join(dir,'bin'),base='http://127.0.0.1:18313';fs.mkdirSync(bin);
 // One message with two calls, web_fetch first. web_fetch ends only when the test writes the release file.
 fs.writeFileSync(path.join(bin,'pi'),`#!/usr/bin/env python3
import json,sys,time,uuid,pathlib
a=sys.argv[1:]
if '--mode' not in a:print('pi');sys.exit(0)
sys.stdin.read();cwd=pathlib.Path.cwd();n=str(uuid.uuid4())[:8];release=pathlib.Path(sys.argv[0]).resolve().parent.parent/'release'
def emit(x):print(json.dumps(x),flush=True)
calls=[dict(type='toolCall',id='call_wf_'+n,name='web_fetch',arguments=dict(url='https://example.com/docs')),dict(type='toolCall',id='call_ls_'+n,name='ls',arguments=dict(path='.'))]
sid=next((a[a.index(f)+1] for f in ('--session-id','--resume','--session') if f in a),str(uuid.uuid4()))
emit(dict(type='session',version=3,id=sid,cwd=str(cwd)));emit(dict(type='agent_start'));emit(dict(type='turn_start'))
emit(dict(type='message_end',message=dict(role='assistant',content=calls,stopReason='toolUse')))
for c in calls:emit(dict(type='tool_execution_start',toolCallId=c['id'],toolName=c['name'],args=c['arguments']))
emit(dict(type='tool_execution_end',toolCallId=calls[1]['id'],toolName='ls',result=dict(content=[dict(type='text',text='README.md')]),isError=False))
for i in range(300):
 if release.exists():break
 time.sleep(.1)
release.unlink(missing_ok=True)
emit(dict(type='tool_execution_end',toolCallId=calls[0]['id'],toolName='web_fetch',result=dict(content=[dict(type='text',text='# Docs')]),isError=False))
emit(dict(type='turn_start'))
emit(dict(type='message_end',message=dict(role='assistant',stopReason='stop',content=[dict(type='text',text='<nodo_result>'+json.dumps(dict(status='completed',summary='Fetched',questions=[],artifacts=[]))+'</nodo_result>')])))
emit(dict(type='agent_end',messages=[]))
`,{mode:0o755});
 const server=spawn(path.resolve('target/debug/rightcommit'),[],{cwd:dir,env:{HOME:dir,PATH:bin+':'+process.env.PATH,LANG:'en_US.UTF-8',NODO_DATA:path.join(dir,'data'),NODO_SOURCES:path.join(dir,'sources'),NODO_LISTEN:'127.0.0.1:18313',NODO_SECURE_COOKIE:'0',RIGHTCOMMIT_UPDATE_CHECK:'0',OPENAI_API_KEY:'tool-label-test-key'},stdio:'ignore'});let browser;
 try{
  for(let i=0;i<100;i++){try{if((await fetch(base+'/healthz')).ok)break}catch{}await new Promise(r=>setTimeout(r,100))}
  browser=await chromium.launch({channel:'chrome',headless:true});const page=await browser.newPage({viewport:{width:1440,height:1000}}),errors=[];page.on('pageerror',e=>errors.push(e.message));
  for(const f of ['controls.js','app.js','app.css','i18n.js'])await page.route('**/'+f,r=>r.fulfill({path:path.resolve('web/'+f)}));
  await page.addInitScript(()=>localStorage.setItem('rightcommit.hideAgentSetupNotice','true'));
  const api=async(p,b,method)=>{const r=await page.request.fetch(base+'/api'+p,{method:method||(b?'POST':'GET'),headers:{'X-Nodo-Request':'1'},data:b});assert(r.ok(),await r.text());return r.json()};
  await api('/auth/register',{email:'tool-label@test.local',password:'temporary-tool-label-password'});
  const settings=await api('/settings');assert((await api('/settings',{revision:settings._revision,changes:{agents:{pi:{provider:'openai',model:'tool-label-model'}}}},'PATCH')).agents.pi.configured);
  const wf={id:'tool-label',name:'Tool label',description:'Offline tool label fixture',entry:'task',nodes:[
   {id:'source',kind:'Source',title:'Source',source_type:'example',x:80,y:120},{id:'agent',kind:'Agent',title:'Pi',runtime:'pi',x:80,y:320},
   {id:'task',kind:'Task',title:'Work',agent:'agent',prompt:'List the files and read the docs',x:380,y:200},{id:'review',kind:'Review',title:'Check',mode:'human',prompt:'Check the work',x:680,y:200}],
   edges:[{from:'source',to:'agent',kind:'context'},{from:'agent',to:'task',kind:'context'},{from:'task',to:'review',kind:'control',outcome:''},{from:'review',to:'task',kind:'rework',outcome:'rework'}]};
  await api('/workflows',wf);await page.goto(base);await page.locator('#app').waitFor({state:'visible'});
  const run=await api('/runs',{workflow_id:wf.id});await page.evaluate(id=>loadRun(id),run.id);
  const label=page.locator('#nodes > .node[data-id=task] .node-tool-label > span:not(.node-tool-previous)');
  const turn=async after=>{
   // ls has ended and web_fetch still runs: the label names web_fetch.
   let events;for(let i=0;i<200;i++){events=await api('/runs/'+run.id+'/events?after='+after);if(events.some(e=>e.kind==='activity'&&JSON.parse(e.text).tool==='ls'&&JSON.parse(e.text).phase==='end'))break;await page.waitForTimeout(100)}
   const tools=events.filter(e=>e.kind==='activity').map(e=>JSON.parse(e.text)).filter(d=>d.tool).map(d=>d.phase+' '+d.tool);
   assert.deepEqual(tools,['start web_fetch','start ls','end ls']);
   await page.waitForFunction(()=>document.querySelector('#nodes > .node[data-id=task]')?.dataset.status==='running');
   await page.waitForFunction(seq=>app.lastEvent>=seq,Math.max(...events.map(e=>e.seq)));assert.equal(await label.textContent(),'web_fetch');
   fs.writeFileSync(path.join(dir,'release'),'');
   let state;for(let i=0;i<200;i++){state=(await api('/runs/'+run.id)).run;if(state.status==='waiting_review')break;await page.waitForTimeout(100)}
   assert.equal(state.status,'waiting_review',state.error);
   await page.locator('#nodes > .node[data-id=task] .node-tool-label').waitFor({state:'detached'});
   return Math.max(...(await api('/runs/'+run.id+'/events?after='+after)).map(e=>e.seq));
  };
  const last=await turn(0);
  // A rejected review sends the run back to the Task, which runs again in the same session.
  await api('/runs/'+run.id+'/decide',{action:'reject',answer:'Fetch the docs again'});
  await turn(last);
  assert.deepEqual(errors,[]);
  console.log('PASS: the tool label names the tool still running after a parallel call ends, in the first run and after a rework');
 }finally{await browser?.close();server.kill('SIGINT');await new Promise(r=>server.exitCode!==null?r():server.once('exit',r));fs.rmSync(dir,{recursive:true,force:true})}
})().catch(e=>{console.error(e);process.exit(1)});
