// The Artifacts view hides Python virtual environments whatever their name. Runs before the server
// found them by their pyvenv.cfg captured an agent's .venv-pdf: its files are hidden when the run's
// artifacts include <folder>/pyvenv.cfg, or when they lie in lib/python3.x/site-packages (Unix) or
// Lib/site-packages (Windows), from the folder that holds lib or Lib. Files named like them stay.
// Slices of web/app.js in a blank page; no server.
const fs=require('node:fs'),assert=require('node:assert/strict');
const {chromium}=require(process.env.PLAYWRIGHT_MODULE||'playwright');
(async()=>{
 const browser=await chromium.launch({channel:'chrome',headless:true});
 try{
  const page=await browser.newPage(),errors=[];page.on('pageerror',e=>errors.push(e.message));
  await page.setContent('<!doctype html><title>artifact venv</title>');
  await page.evaluate(source=>{
   window.app={run:{id:'run',context:{}}};window.nodoLocale=()=>'en';
   eval(source.slice(source.indexOf('function artifactKey('),source.indexOf('function artifactFolderPath('))
    +'\nwindow.latestArtifacts=latestArtifacts;window.artifactIsCache=artifactIsCache;window.artifactVenvFolders=artifactVenvFolders;');
  },fs.readFileSync('web/app.js','utf8'));
  const artifact=(path,root='/sources',version=1)=>({path,version,node:'task',created:1,file:{root,location:root+'/'+path,change:'added'}});
  const visible=async paths=>page.evaluate(arts=>latestArtifacts(arts).map(a=>a.file.root+'/'+a.path).sort(),paths.map(p=>Array.isArray(p)?artifact(...p):artifact(p)));
  // The run from the report: .venv-pdf in a permanent Source, with its pyvenv.cfg captured.
  const marked=await visible([
   'test_local_llm/.venv-pdf/pyvenv.cfg',
   'test_local_llm/.venv-pdf/lib/python3.15/site-packages/pypdf/__init__.py',
   'test_local_llm/.venv-pdf/bin/activate',
   'test_local_llm/.venv-pdf/share/man/man1/tool.1',
   'test_local_llm/.venv-pdf.md',
   'test_local_llm/app.py',
   'docs/site-packages-notes.md',
   // The same relative path under another artifact root is another folder.
   ['test_local_llm/.venv-pdf/bin/activate','/data'],
  ]);
  assert.deepEqual(marked,['/data/test_local_llm/.venv-pdf/bin/activate','/sources/docs/site-packages-notes.md','/sources/test_local_llm/.venv-pdf.md','/sources/test_local_llm/app.py']);
  // Without pyvenv.cfg among the artifacts: the site-packages layout marks the folder holding lib or Lib.
  const layout=await visible([
   'tools/.env-x/lib/python3.12/site-packages/x.py',
   'tools/.env-x/bin/tool',
   'tools/.env-x/include/site/python3.12/greenlet/greenlet.h',
   'win/.venv-w/Lib/site-packages/y.py',
   'win/.venv-w/Scripts/activate.bat',
   // At the artifact root only the site-packages files go: the root itself is never hidden.
   'lib/python3.11/site-packages/z.py',
   'README.md',
   // A file named like a folder of the layout is content, and so is lib without site-packages.
   'pkg/lib/python3/site-packages',
   'src/lib/python3/helpers.py',
   'tools/notes.md',
  ]);
  assert.deepEqual(layout,['/sources/README.md','/sources/pkg/lib/python3/site-packages','/sources/src/lib/python3/helpers.py','/sources/tools/notes.md']);
  // A folder named .venv-pdf without either sign is ordinary content.
  assert.deepEqual(await visible(['notes/.venv-pdf/readme.md']),['/sources/notes/.venv-pdf/readme.md']);
  // artifactIsCache alone knows the layout; the rest of the folder needs the run's artifacts.
  const alone=await page.evaluate(()=>{
   const a=path=>({path,file:{root:'/sources'}}),venvs=artifactVenvFolders([a('x/.venv-pdf/pyvenv.cfg')]);
   return [artifactIsCache(a('x/.venv-pdf/lib/python3.15/site-packages/m.py')),artifactIsCache(a('x/.venv-pdf/bin/activate')),
    artifactIsCache(a('x/.venv-pdf/bin/activate'),venvs),artifactIsCache(a('x/.venv-pdf.md'),venvs),[...venvs]];
  });
  assert.deepEqual(alone,[true,false,true,false,['/sources/x/.venv-pdf/']]);
  assert.deepEqual(errors,[]);
  console.log('artifact venv smoke: ok');
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exit(1)});
