// Optional full-WASM interaction regression. Native commands are deterministic
// in-memory doubles: this never creates projects in the user's library.
// Build the UI first, then pass the generated web/public directory if needed.
import assert from 'node:assert/strict';
import {readFileSync, mkdirSync} from 'node:fs';
import {createServer} from 'node:http';
import {createRequire} from 'node:module';
import {resolve, extname, sep} from 'node:path';
import {fileURLToPath} from 'node:url';
const require = createRequire(import.meta.url);
const {chromium} = require(process.env.KELIOS_PLAYWRIGHT_MODULE || 'playwright');
const root = resolve(process.argv[2] || fileURLToPath(new URL('../target/dx/kelios-ui/debug/web/public', import.meta.url)));
const loader = readFileSync(resolve(root, 'wasm/kelios-ui.js'), 'utf8');
assert.equal((loader.match(/^__wbg_init\(\{module_or_path:/gm) || []).length, 1,
  'Use a completed build; concurrent dx builds can produce an invalid duplicate WASM loader.');
const mime = {'.wasm':'application/wasm', '.js':'text/javascript', '.css':'text/css', '.svg':'image/svg+xml', '.png':'image/png', '.html':'text/html'};
const server = createServer((request, response) => {
  const pathname = decodeURIComponent(new URL(request.url, 'http://localhost').pathname);
  const file = resolve(root, '.' + (pathname === '/' ? '/index.html' : pathname));
  if (!file.startsWith(root + sep)) { response.writeHead(403).end(); return; }
  try { response.setHeader('Content-Type', mime[extname(file)] || 'application/octet-stream'); response.end(readFileSync(file)); }
  catch { response.writeHead(404).end(); }
});
await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
let browser;
try {
  browser = await chromium.launch({channel:'msedge', headless:true});
  const page = await browser.newPage({viewport:{width:1280, height:800}});
  page.setDefaultTimeout(10_000);
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  page.on('console', message => { if (message.text().includes('panicked at')) errors.push(message.text()); });
  await page.route('https://fonts.googleapis.com/**', route => route.abort());
  await page.routeWebSocket('**/_dioxus*', () => {});
  await page.addInitScript(() => {
    const project = {schema_version:31, project_id:'Untitled project',
      timebase:{ticks_per_second:1_000_000}, duration_ticks:0,
      timeline_speed_milli:1000, frame_rate:{numerator:30, denominator:1}, assets:[],
      tracks:[{id:'track-screen', kind:'screen', name:'Video', muted:false, clips:[]}]};
    const session = {output_path:'C:/kelios-test/project', project, asset_paths:[],
      source_aspect_ratio:null, edit_revision:{session_id:'test', revision:'0'}, recovery_notice:null};
    window.openingTest = {created:0, opened:0, sessionReads:0, failOpen:false, edits:[],history:[],redo:[]};
    window.openingTest.seedClips = () => {
      const canvas=document.createElement('canvas');canvas.width=96;canvas.height=64;
      const ctx=canvas.getContext('2d');ctx.fillStyle='red';ctx.fillRect(0,0,96,64);const red=canvas.toDataURL();
      ctx.fillStyle='blue';ctx.fillRect(0,0,96,64);const blue=canvas.toDataURL();
      project.duration_ticks=6_000_000;project.captions_enabled=true;
      project.assets=['red','blue','voice'].map(id=>({id,kind:id==='voice'?'audio':'image',relative_path:id+'.bin',duration_ticks:6_000_000}));
      const clip=(id,asset,start=0)=>({id,asset_id:asset,timeline_start_ticks:start,source_start_ticks:0,duration_ticks:2_000_000});
      project.tracks=[{id:'track-screen',kind:'screen',name:'Video',muted:false,clips:[clip('red-clip','red'),clip('blue-clip','blue',4_000_000)]},
        {id:'voice-track',kind:'audio',name:'Voice',muted:false,clips:[clip('voice-clip','voice')]}];
      project.transcripts=[{id:'captions',language:'en',source_track_id:null,segments:[{id:'line',start_ticks:0,end_ticks:2_000_000,linked_media:false,
        words:[{id:'word',text:'Hello',start_ticks:0,end_ticks:2_000_000}]}]}];
      session.asset_paths=[{asset_id:'red',path:red},{asset_id:'blue',path:blue}];
    };
    const invoke = async (command, args) => {
      const state = window.openingTest;
      if (command === 'set_main_workspace') {
        document.documentElement.setAttribute('data-window-maximized', args.editor ? 'true' : 'false');
        return {ok:true};
      }
      if (command === 'create_editor_project') { state.created++; return {ok:true, data:session.output_path}; }
      if (command === 'open_editor_recording') {
        state.opened++;
        return state.failOpen ? {ok:false, error:'The test project is unavailable.'} : {ok:true};
      }
      if (command === 'get_editor_session') { state.sessionReads++; return session; }
      if(command==='get_editor_history_state')return {can_undo:state.history.length>0,can_redo:state.redo.length>0,undo:[],redo:[]};
      if(command==='undo_editor_edit'||command==='redo_editor_edit') {
        const from=command==='undo_editor_edit'?state.history:state.redo;
        const to=command==='undo_editor_edit'?state.redo:state.history;
        if(!from.length)return {ok:false,error:'No test history'};
        to.push(structuredClone(project));const previous=from.pop();
        for(const key of Object.keys(project))delete project[key];Object.assign(project,previous);
        return {ok:true,data:{project,can_undo:state.history.length>0,can_redo:state.redo.length>0}};
      }
      if (command === 'apply_editor_edit') {
        state.edits.push(args.operation);
        state.history.push(structuredClone(project));state.redo=[];
        if(args.operation.type==='link_clips')project.linked_clips=[args.operation.ids];
        else if(args.operation.type==='unlink_clips')project.linked_clips=[];
        else if(args.operation.type==='delete_selection') {
          const expected=['caption-segment:line','red-clip','voice-clip'];
          if(JSON.stringify([...args.operation.ids].sort())!==JSON.stringify(expected))return {ok:false,error:'Wrong test selection'};
          project.tracks=[{...project.tracks[0],clips:[project.tracks[0].clips.find(clip=>clip.id==='blue-clip')]}];
          project.transcripts=[];project.captions_enabled=false;project.linked_clips=[];
        }
        else return {ok:false,error:'Unexpected test operation'};
        return {ok:true,data:{project,can_undo:true,can_redo:false}};
      }
      if (command === 'list_editor_recordings') return {ok:true, data:state.created ? [{
        path:session.output_path, name:project.project_id, thumbnail_path:null,
        duration_s:0, track_count:1, size_bytes:0, load_error:null}] : []};
      if (command.startsWith('list_')) return [];
      if (command === 'take_completed_recording') return null;
      if (command === 'get_mic_level' || command === 'get_system_level') return 0;
      return {ok:true};
    };
    window.__TAURI__ = {core:{invoke, convertFileSrc:path => path},
      event:{listen:async () => () => {}}, window:{getCurrentWindow:() => ({label:'main'})}};
  });
  await page.goto(`http://127.0.0.1:${server.address().port}`, {waitUntil:'domcontentloaded'});
  await page.getByRole('button', {name:'Projects', exact:true}).click();
  await page.getByRole('button', {name:'New project', exact:true}).click();
  const ready = async () => {
    await page.locator('.editor-opening-shell').waitFor({state:'detached'});
    await page.getByRole('button', {name:'Import media', exact:true}).waitFor();
    assert.equal(await page.locator('.workspace-stage').getAttribute('inert'), null);
    // An actual click must reach the editor, and its state must change.
    await page.getByRole('button', {name:'Elements', exact:true}).click();
    await page.getByRole('button', {name:'Add blur region', exact:true}).waitFor();
    await page.getByRole('button', {name:'Media', exact:true}).click();
    await page.getByRole('button', {name:'Import media', exact:true}).waitFor();
  };
  await ready();
  assert.equal(await page.evaluate(() => window.openingTest.created), 1);
  const reads = await page.evaluate(() => window.openingTest.sessionReads);
  // Let real background session polling republish unchanged empty projects.
  await page.waitForFunction(previous => window.openingTest.sessionReads >= previous + 3, reads);
  await page.getByRole('button', {name:'Back to projects', exact:true}).click();
  await page.getByRole('button', {name:'Open Untitled project', exact:true}).click();
  await ready();
  assert.equal(await page.evaluate(() => window.openingTest.created), 1, 'Reopen must reuse the saved project');
  await page.getByRole('button', {name:'Back to projects', exact:true}).click();
  await page.getByRole('button', {name:'New project', exact:true}).waitFor();
  await page.evaluate(() => {window.openingTest.failOpen = true;});
  await page.getByRole('button', {name:'Open Untitled project', exact:true}).click();
  await page.getByText('The test project is unavailable.', {exact:true}).waitFor();
  assert.equal(await page.locator('.workspace-stage').getAttribute('inert'), null);
  await page.evaluate(() => {window.openingTest.failOpen = false;});
  await page.getByRole('button', {name:'Open Untitled project', exact:true}).click();
  await ready();
  assert.deepEqual(errors, [], 'The complete app must not panic or throw during opening');
  const output = fileURLToPath(new URL('../target/ui-qa/', import.meta.url));
  mkdirSync(output, {recursive:true});
  await page.screenshot({path:resolve(output, 'empty-project-opened.png')});
  console.log('PASS: full WASM new-project opening, clickable editor, unchanged-session polling, reopen, and failed-open recovery/retry. Native commands mocked; live desktop window behavior remains separate.');
  await page.evaluate(() => window.openingTest.seedClips());
  await page.locator('#timeline-clip-red-clip').waitFor();
  await page.locator('#timeline-clip-red-clip').click({modifiers:['Control']});
  await page.locator('#timeline-clip-voice-clip').click({modifiers:['Control']});
  await page.locator('[id="caption-segment:line"]').click({modifiers:['Control']});
  await page.locator('#timeline-clip-red-clip').click({button:'right'});
  await page.getByRole('menuitem',{name:'Link selected clips',exact:true}).click();
  await page.waitForFunction(()=>window.openingTest.edits.some(edit=>edit.type==='link_clips'));
  const ids=await page.evaluate(()=>window.openingTest.edits.find(edit=>edit.type==='link_clips').ids);
  assert.deepEqual(ids.sort(),['caption-segment:line','red-clip','voice-clip']);
  await page.locator('#editor-preview-content').click();
  await page.locator('#timeline-clip-voice-clip').click();
  await page.waitForFunction(()=>document.querySelectorAll('.timeline-clip.selected').length===3);
  await page.screenshot({path:resolve(output,'timeline-linked-selection.png')});
  await page.getByRole('button',{name:'Unlink selected clips',exact:true}).click();
  await page.waitForFunction(()=>document.querySelectorAll('.timeline-clip.selected').length===1);
  assert.equal(await page.evaluate(()=>window.openingTest.edits.at(-1).type),'unlink_clips');
  assert.deepEqual(errors,[]);
  await page.screenshot({path:resolve(output,'timeline-link-controls.png')});
  console.log('PASS: actual WASM Ctrl-selection of footage/audio/caption, right-click Link, persistent group selection from one member, and toolbar Unlink clearing the group selection. Edit persistence mocked; timing semantics have separate Rust tests.');
  const selectMixed=async()=>{
    await page.locator('#editor-preview-content').click();
    for(const selector of ['#timeline-clip-red-clip','#timeline-clip-voice-clip','[id="caption-segment:line"]']) {
      await page.locator(selector).click({modifiers:['Control']});
    }
    await page.waitForFunction(()=>document.querySelectorAll('.timeline-clip.selected').length===3);
  };
  // Unlink collapses the selected group while its animated menu is retained.
  // Exercise every menu owner, including forwarded caption/audio callbacks.
  for(const selector of ['#timeline-clip-red-clip','#timeline-clip-voice-clip','[id="caption-segment:line"]']) {
    await selectMixed();
    await page.locator(selector).click({button:'right'});
    const activeMenu=()=>page.getByRole('menu',{name:'Selection actions',exact:true}).and(page.locator('[data-bubble-closing="false"]'));
    await activeMenu().getByRole('menuitem',{name:'Link selected clips',exact:true}).click();
    await page.getByRole('button',{name:'Unlink selected clips',exact:true}).waitFor();
    await page.locator(selector).click({button:'right'});
    await activeMenu().getByRole('menuitem',{name:'Unlink selected clips',exact:true}).click();
    await page.waitForFunction(()=>document.querySelectorAll('.timeline-clip.selected').length===1).catch(error=>{
      assert.deepEqual(errors,[],`Link/Unlink from ${selector} must not panic`);throw error;
    });
    await page.locator('[role="menu"][data-bubble-closing="true"]').waitFor({state:'detached'});
    assert.deepEqual(errors,[],`Link/Unlink from ${selector} must not call a dropped callback`);
  }
  console.log('PASS: repeated right-click Link/Unlink from media, audio and caption menus survives selection collapse and animated menu teardown without a WASM panic.');
  await selectMixed();
  for(const selector of ['#timeline-clip-red-clip','#timeline-clip-voice-clip','[id="caption-segment:line"]']) {
    await page.locator(selector).click({button:'right'});
    const menu=page.getByRole('menu',{name:'Selection actions',exact:true}).and(page.locator('[data-bubble-closing="false"]'));await menu.waitFor();
    assert.deepEqual((await menu.getByRole('menuitem').allTextContents()).map(text=>text.trim()).sort(),['Delete','Link']);
    await menu.getByRole('button',{name:/^Close clip/}).click();
  }
  await page.locator('[id="caption-segment:line"]').click({button:'right'});
  await page.getByRole('menu',{name:'Selection actions',exact:true}).and(page.locator('[data-bubble-closing="false"]')).getByRole('menuitem',{name:'Delete selected clips',exact:true}).click();
  for(const selector of ['#timeline-clip-red-clip','#timeline-clip-voice-clip','[id="caption-segment:line"]'])await page.locator(selector).waitFor({state:'detached'});
  await page.locator('#timeline-clip-blue-clip').waitFor();
  assert.equal(await page.evaluate(()=>window.openingTest.edits.filter(edit=>edit.type==='delete_selection').length),1,'One bulk delete, not one edit per clip');
  await page.getByRole('button',{name:'Undo last edit',exact:true}).click();
  for(const selector of ['#timeline-clip-red-clip','#timeline-clip-voice-clip','[id="caption-segment:line"]'])await page.locator(selector).waitFor();
  await selectMixed();
  await page.getByRole('button',{name:'Delete selected clips',exact:true}).click();
  await page.locator('#timeline-clip-red-clip').waitFor({state:'detached'});
  await page.getByRole('button',{name:'Undo last edit',exact:true}).click();
  await page.locator('#timeline-clip-red-clip').waitFor();
  assert.deepEqual(errors,[]);
  console.log('PASS: media/audio/caption right-click menus expose only shared actions for mixed selections; caption-menu and toolbar deletion each submit one batch; Undo restores the full selection and leaves unselected footage intact. Native responses mocked.');
  const ruler=await page.locator('#editor-timeline-ruler').boundingBox();
  await page.mouse.click(ruler.x+ruler.width*.5,ruler.y+ruler.height*.5);
  await page.waitForFunction(()=>{
    const root=document.getElementById('editor-video-preview');
    return Number(root?.dataset.effectTime)>2.8&&Number(root?.dataset.effectTime)<3.2
      &&!document.querySelector('#editor-preview-content > img.editor-preview-media, video[data-editor-video-active="true"]');
  });
  assert.equal(await page.getByText('Your timeline is empty',{exact:true}).count(),0,'A gap must not show the empty-project prompt');
  await page.screenshot({path:resolve(output,'timeline-blank-gap.png')});
  await page.getByRole('button',{name:'Play preview',exact:true}).click();
  await page.locator('img.editor-preview-media[data-clip-id="blue-clip"]').waitFor({state:'visible'});
  await page.getByRole('button',{name:'Pause preview',exact:true}).click();
  assert.deepEqual(errors,[]);
  console.log('PASS: actual WASM seek into a blank main-track gap, no retained frame or empty-project prompt, and playback resumes the next image at its own start.');
} finally {
  if (browser) await browser.close();
  await new Promise(resolve => server.close(resolve));
}
