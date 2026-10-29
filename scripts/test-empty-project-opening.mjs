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
const guidesOnly=process.argv.includes('--guides-only');
const captionsOnly=process.argv.includes('--caption-scrub-only');
const mediaOnly=process.argv.includes('--media-library-only');
const transitionsOnly=process.argv.includes('--transition-selection-only');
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
    const project = {schema_version:32, project_id:'Untitled project',
      timebase:{ticks_per_second:1_000_000}, duration_ticks:0,
      timeline_speed_milli:1000, frame_rate:{numerator:30, denominator:1}, assets:[],
      tracks:[{id:'track-screen', kind:'screen', name:'Video', muted:false, clips:[]}]};
    const session = {output_path:'C:/kelios-test/project', project, asset_paths:[],
      source_aspect_ratio:null, edit_revision:{session_id:'test', revision:'0'}, recovery_notice:null};
    window.openingTest = {created:0, opened:0, sessionReads:0, failOpen:false, edits:[],history:[],redo:[],storyRuntime:false,gpuRuntime:false,packRequests:[],voiceJob:null,voiceRequests:[],voiceCanceled:0,voiceApplied:0};
    window.openingTest.seedClips = (scrubCaptions=false) => {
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
      if(scrubCaptions)project.transcripts[0].segments=[
        {id:'first',start_ticks:0,end_ticks:1_000_000,linked_media:false,words:[{id:'first-word',text:'First caption',start_ticks:0,end_ticks:1_000_000}]},
        {id:'second',start_ticks:1_000_000,end_ticks:2_000_000,linked_media:false,words:[{id:'second-word',text:'Second caption',start_ticks:1_000_000,end_ticks:2_000_000}]},
        {id:'third',start_ticks:4_000_000,end_ticks:6_000_000,linked_media:false,words:[{id:'third-word',text:'Third caption',start_ticks:4_000_000,end_ticks:6_000_000}]}];
      session.asset_paths=[{asset_id:'red',path:red},{asset_id:'blue',path:blue}];
      project.narration_guides={'voice':[{text:'First sentence.',start_ticks:0,end_ticks:1_000_000},
        {text:'Second sentence.',start_ticks:1_000_000,end_ticks:2_000_000}]};
    };
    window.openingTest.retimeVoice=()=>{
      const clip=project.tracks.find(track=>track.id==='voice-track').clips[0];
      Object.assign(clip,{timeline_start_ticks:2_000_000,source_start_ticks:500_000,
        source_duration_ticks:1_500_000,duration_ticks:1_000_000,speed_milli:1500});
    };
    window.openingTest.seedMediaLibrary=()=>{
      const canvas=document.createElement('canvas');canvas.width=320;canvas.height=480;
      const ctx=canvas.getContext('2d');ctx.fillStyle='#35756a';ctx.fillRect(0,0,320,480);
      ctx.fillStyle='#f3cc79';ctx.beginPath();ctx.arc(160,150,70,0,Math.PI*2);ctx.fill();
      ctx.fillStyle='#fff';ctx.font='26px sans-serif';ctx.fillText('Portrait image',70,350);
      project.assets[0].display_name='Chapter 1 — Nico’s Little Secret, a very long imported image filename.png';
      project.assets[1].display_name='Nico’s Golden Village Day.png';
      session.asset_paths[0].path=canvas.toDataURL(); // no thumbnail: original-image fallback
      session.asset_paths[1].thumbnail_path=session.asset_paths[1].path;
      project.assets.push({id:'video',kind:'video',display_name:'Village scene.mp4',relative_path:'scene.mp4',duration_ticks:8_000_000});
      session.asset_paths.push({asset_id:'video',path:'missing-test-video.mp4',thumbnail_path:session.asset_paths[1].path});
    };
    window.openingTest.seedTransitionCut=()=>{
      project.duration_ticks=4_000_000;project.tracks[0].clips[1].timeline_start_ticks=2_000_000;
    };
    const invoke = async (command, args) => {
      const plain=value=>value instanceof Map?Object.fromEntries([...value].map(([key,v])=>[key,plain(v)])):
        Array.isArray(value)?value.map(plain):value&&typeof value==='object'?Object.fromEntries(Object.entries(value).map(([key,v])=>[key,plain(v)])):value;
      args=plain(args);
      const state = window.openingTest;
      if(command==='get_editor_offline_pack_status'){state.packRequests.push(args);return {ok:true,data:{installed:args.packId==='voxcpm2-story'?state.storyRuntime:args.packId==='voxcpm2-gpu'?state.gpuRuntime:true,supported:true,download_bytes_hint:270000000,job:null}};}
      if(command==='get_editor_voice_devices')return {ok:true,data:[{index:0,name:'NVIDIA GeForce GTX 1660 Ti',total_mb:6144,free_mb:3000}]};
      if(command==='get_editor_narration_activity'){
        const request=state.voiceRequests.at(-1);
        const recipe=request?{text:request.text,start_ticks:request.startTicks,caption_track:request.captionTrackId,
          caption_segment:request.captionSegmentId,story:request.story,create_captions:request.createCaptions,voice:request.voice,voxcpm2:request.voxcpm2,reference_name:null}:null;
        return {ok:true,data:state.voiceJob?[{id:'voice-job',output_path:session.output_path,elapsed_seconds:12,status:state.voiceJob,recipe}]:[]};
      }
      if(command==='begin_editor_narration'){
        state.voiceRequests.push(args);state.voiceJob={state:'running',device:args.voxcpm2?.execution.device==='cpu'?'CPU':'CPU + NVIDIA GeForce GTX 1660 Ti · FP16',phase:'generating',section_total:2,section_completed:0,total:1,completed:0,error:null};
        return {ok:true,data:'voice-job'};
      }
      if(command==='get_editor_narration_status')return {ok:true,data:state.voiceJob};
      if(command==='cancel_editor_narration'){state.voiceCanceled++;state.voiceJob=null;return {ok:true,data:null};}
      if(command==='apply_editor_narration'){
        if(state.voiceApplyError)return {ok:false,error:'The target captions changed. Your finished audio was kept.'};
        state.voiceApplied++;state.voiceJob=null;
        project.assets.push({id:'generated',kind:'audio',generated:true,relative_path:'generated.wav',duration_ticks:2_000_000});
        project.tracks.push({id:'generated-track',kind:'audio',name:'Voiceover',muted:false,clips:[{id:'generated-clip',asset_id:'generated',timeline_start_ticks:0,source_start_ticks:0,duration_ticks:2_000_000}]});
        return {ok:true,data:{project,can_undo:true,can_redo:false}};
      }
      if(command==='get_editor_voxcpm_install_status')return {ok:true,data:{state:'ready',completed:0,total:0,elapsed_seconds:0,error:null,pack_id:'voxcpm2',file_index:0,file_count:0,bytes_per_second:0}};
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
        else if(args.operation.type==='set_transitions'){
          project.tracks[0].clips.find(clip=>clip.id===args.operation.scope.from_clip_id).transition_out=args.operation.transition;
        }
        else if(args.operation.type==='append_asset_to_video_track'){
          project.tracks[0].clips.push({id:'library-added',asset_id:args.operation.asset_id,timeline_start_ticks:6_000_000,source_start_ticks:0,duration_ticks:2_000_000});
          project.duration_ticks=8_000_000;
        }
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
  await page.getByRole('button', {name:'Projects', exact:true}).click().catch(async error=>{
    console.error('Startup errors:',errors,'Body:',(await page.locator('body').innerText()).slice(0,1000));throw error;
  });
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
  const output = fileURLToPath(new URL('../target/ui-qa/', import.meta.url));
  mkdirSync(output, {recursive:true});
  if(!guidesOnly&&!captionsOnly&&!mediaOnly&&!transitionsOnly) {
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
  await page.screenshot({path:resolve(output, 'empty-project-opened.png')});
  console.log('PASS: full WASM new-project opening, clickable editor, unchanged-session polling, reopen, and failed-open recovery/retry. Native commands mocked; live desktop window behavior remains separate.');
  }
  await page.evaluate(flag => window.openingTest.seedClips(flag),captionsOnly);
  if(mediaOnly)await page.evaluate(()=>window.openingTest.seedMediaLibrary());
  if(transitionsOnly)await page.evaluate(()=>window.openingTest.seedTransitionCut());
  await page.locator('#timeline-clip-red-clip').waitFor();
  if(transitionsOnly) {
    await page.locator('#timeline-clip-red-clip').click({modifiers:['Control']});
    await page.locator('#timeline-clip-voice-clip').click({modifiers:['Control']});
    await page.waitForFunction(()=>document.querySelectorAll('.timeline-clip.selected').length===2);
    await page.getByRole('button',{name:'Add transition',exact:true}).click();
    await page.waitForFunction(()=>document.querySelectorAll('.timeline-clip.selected').length===0);
    const panel=page.getByRole('region',{name:'Transitions',exact:true});
    const fade=panel.locator('.editor-transition-card:has(canvas[data-transition-kind="fade"])');
    await fade.click();
    await page.waitForFunction(()=>window.openingTest.edits.some(edit=>edit.type==='set_transitions'));
    assert.equal(await page.evaluate(()=>window.openingTest.edits.at(-1).scope.from_clip_id),'red-clip');
    assert.equal(await page.locator('.timeline-clip.selected').count(),0,'Applying a transition must not reselect its source clip');
    await page.locator('#timeline-clip-blue-clip').click();
    await page.locator('.timeline-transition-marker.active').click();
    await page.waitForFunction(()=>document.querySelectorAll('.timeline-clip.selected').length===0);
    await panel.locator('.editor-transition-card:has(canvas[data-transition-kind="none"])').click();
    await page.waitForFunction(()=>window.openingTest.edits.filter(edit=>edit.type==='set_transitions').length===2);
    assert.equal(await page.evaluate(()=>window.openingTest.edits.at(-1).scope.from_clip_id),'red-clip');
    assert.equal(await page.evaluate(()=>window.openingTest.edits.at(-1).transition??null),null);
    assert.deepEqual(errors,[]);
    console.log('PASS: transition + clears mixed clip selection; applying/reopening/removing a transition retains the correct cut without selecting footage. Actual WASM; native persistence mocked.');
  } else if(mediaOnly) {
    const library=page.locator('.editor-media-library');
    await library.locator('.editor-asset-card').nth(2).waitFor();
    assert.equal(await library.locator('button.app-primary-action').count(),1,'Media import has one primary action');
    assert.equal(await library.locator('.editor-media-import-alternate button.app-primary-action').count(),0);
    assert(await library.locator('.editor-asset-card').first().evaluate(el=>getComputedStyle(el).borderTopWidth==='0px'));
    assert(await library.locator('.editor-asset-add').first().evaluate(el=>{
      const style=getComputedStyle(el);return style.borderTopWidth==='0px'&&style.backgroundColor==='rgba(0, 0, 0, 0)';
    }),'Add is a plain action without a border or background');
    const first=library.locator('.editor-media-thumbnail').first();
    assert((await first.boundingBox()).width>=200,'Thumbnails must be large enough to recognize');
    assert.equal(await first.locator('img').evaluate(img=>getComputedStyle(img).objectFit),'contain');
    await first.locator('img').evaluate(img=>img.decode());
    assert(await first.evaluate(el=>el.querySelector('img').getBoundingClientRect().height<=el.clientHeight+1),'Portrait thumbnails must fit within the preview, without hidden cropping');
    await first.click();
    const preview=page.locator('#media-asset-preview-dialog');
    await preview.waitFor({state:'visible'});
    await preview.locator('img').evaluate(img=>img.decode());
    assert.equal(await preview.locator('img').evaluate(img=>img.naturalHeight),480,'Enlarged preview uses the original image');
    assert.equal(await preview.locator('header').count(),0,'Media preview has no app header');
    assert.equal(await preview.evaluate(el=>getComputedStyle(el).padding),'0px');
    assert(await preview.evaluate(el=>{
      const bounds=el.getBoundingClientRect(),close=el.querySelector('button').getBoundingClientRect();
      return close.left>=bounds.left&&close.right<=bounds.right&&close.top>=bounds.top&&close.bottom<=bounds.bottom;
    }),'Close control stays inside the frameless preview');
    await page.screenshot({path:resolve(output,'media-enlarged-preview.png')});
    await preview.getByRole('button',{name:'Close dialog',exact:true}).click();
    await preview.waitFor({state:'detached'});
    await first.click();await preview.waitFor({state:'visible'});
    await page.mouse.click(10,10);await preview.waitFor({state:'detached'});
    await first.click();await preview.waitFor({state:'visible'});
    await page.keyboard.press('Escape');await preview.waitFor({state:'detached'});
    for(const width of [1920,1280,900]) {
      await page.setViewportSize({width,height:900});
      await library.locator('.editor-media-imports').scrollIntoViewIfNeeded();
      await page.screenshot({path:resolve(output,`media-library-${width}.png`)});
      const geometry=await library.evaluate(el=>({width:el.clientWidth,scroll:el.scrollWidth,children:[...el.querySelectorAll('button,.editor-asset-card')].map(node=>({class:node.className,width:node.getBoundingClientRect().width}))}));
      assert(geometry.scroll<=geometry.width+1,`Media controls must not overflow: ${JSON.stringify(geometry)}`);
    }
    await library.locator('.editor-asset-add').first().click();
    await page.waitForFunction(()=>window.openingTest.edits.some(edit=>edit.type==='append_asset_to_video_track'));
    assert.equal(await page.evaluate(()=>window.openingTest.edits.at(-1).asset_id),'red');
    assert.deepEqual(errors,[]);
    console.log('PASS: large uncropped thumbnails, borderless items/plain Add actions, frameless preview/inside close/outside dismissal/Escape, one primary import action, responsive layout, and timeline insertion. Actual WASM; native persistence mocked.');
  } else if(captionsOnly) {
    const ruler=await page.locator('#editor-timeline-ruler').boundingBox();
    const caption=page.locator('#editor-preview-caption');
    const moveTo=async seconds=>{
      await page.mouse.move(ruler.x+ruler.width*seconds/6,ruler.y+ruler.height*.5,{steps:4});
    };
    const shows=async text=>{
      await page.waitForFunction(expected=>{
        const caption=document.getElementById('editor-preview-caption');
        return caption?.textContent===expected&&getComputedStyle(caption).display!=='none';
      },text);
    };
    await moveTo(.5);await page.mouse.down();
    await shows('First caption');
    await moveTo(1.5);await shows('Second caption');
    await moveTo(3);await caption.waitFor({state:'hidden'});
    await moveTo(4.5);await shows('Third caption');
    await moveTo(1.5);await shows('Second caption');
    await moveTo(.5);await shows('First caption');
    await moveTo(1);await shows('Second caption');
    await page.mouse.up();await shows('Second caption');
    // Delay the decoder without changing the requested timeline clock.
    await page.evaluate(()=>{
      const video=document.createElement('video');video.id='scrub-busy-decoder';
      Object.assign(video.dataset,{editorVideoActive:'true',timelineStart:'0',timelineEnd:'6',sourceStart:'0'});
      Object.defineProperty(video,'seeking',{get:()=>true});
      video.hidden=true;document.body.append(video);
    });
    await moveTo(.5);await page.mouse.down();await shows('First caption');
    await moveTo(1.5);await shows('Second caption');
    assert(await page.locator('#scrub-busy-decoder').evaluate(video=>video.seeking));
    await page.mouse.up();await shows('Second caption');
    await page.locator('#scrub-busy-decoder').evaluate(video=>video.remove());
    await page.screenshot({path:resolve(output,'caption-scrub-preview.png')});
    assert.deepEqual(errors,[]);
    console.log('PASS: held-pointer scrubbing updates captions forward/backward over images and a busy decoder, clears caption/media gaps, respects exact boundaries, and retains the final caption on release. Actual WASM; native commands and decoder delay mocked.');
  } else {
  let selectMixed;
  if(!guidesOnly) {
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
  selectMixed=async()=>{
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
  }
  const ruler=await page.locator('#editor-timeline-ruler').boundingBox();
  if(!guidesOnly) {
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
  }
  const secondCue=page.getByRole('button',{name:'Sentence 2: Second sentence.',exact:true});
  await secondCue.click();
  await page.waitForFunction(()=>document.querySelector('.timeline-story-cue.active')?.getAttribute('data-cue-start')==='1000000');
  const guideRow=page.locator('.timeline-story-guide-row');
  assert.equal(await guideRow.locator('.timeline-playhead-segment').count(),1,'Guide strip must not break the playhead line');
  const dragVoicePreview=async()=>{
    await page.locator('#editor-preview-content').click();
    const voice=page.locator('#timeline-clip-voice-clip');
    const box=await voice.boundingBox();
    const edits=await page.evaluate(()=>window.openingTest.edits.length);
    await page.keyboard.down('Alt');
    await page.mouse.move(box.x+box.width*.5,box.y+box.height*.5);
    await page.mouse.down();
    await page.mouse.move(box.x+box.width*.5+ruler.width/6,box.y+box.height*.5,{steps:6});
    await page.waitForFunction(()=>document.querySelector('.timeline-story-cue')?.getAttribute('data-cue-start')==='1000000');
    const cueBox=await page.locator('.timeline-story-cue').first().boundingBox();
    const movedBox=await voice.boundingBox();
    assert(Math.abs(cueBox.x-movedBox.x)<2,'Sentence guide must move with the audio before mouse release');
    assert.equal(await page.evaluate(()=>window.openingTest.edits.length),edits,'Live preview must not submit intermediate edits');
    await page.keyboard.up('Alt');
    await voice.dispatchEvent('pointercancel',{pointerId:1,pointerType:'mouse',isPrimary:true});
    await page.mouse.up();
    await page.waitForFunction(()=>document.querySelector('.timeline-story-cue')?.getAttribute('data-cue-start')==='0');
    assert.deepEqual(await page.evaluate(start=>window.openingTest.edits.slice(start),edits),[],'Canceled drag must not save an edit');
  };
  await dragVoicePreview();
  await guideRow.getByRole('button',{name:'Collapse sentence guides',exact:true}).click();
  await page.waitForFunction(()=>document.querySelector('.timeline-story-guide-row')?.classList.contains('collapsed'));
  assert((await guideRow.boundingBox()).height<=10,'Collapsed guides remain as a thin boundary strip');
  assert.equal(await guideRow.locator('.timeline-story-cue').count(),2,'Collapse preserves every sentence boundary');
  assert.equal(await guideRow.locator('.timeline-playhead-segment').count(),1);
  await dragVoicePreview();
  await page.screenshot({path:resolve(output,'sentence-guides-collapsed.png')});
  await page.locator('#timeline-clip-voice-clip').click({button:'right'});
  await page.getByRole('menu',{name:'Audio clip actions',exact:true}).getByRole('menuitem',{name:'Expand sentence guides',exact:true}).click();
  await page.waitForFunction(()=>!document.querySelector('.timeline-story-guide-row')?.classList.contains('collapsed'));
  assert((await guideRow.boundingBox()).height>=25);
  await page.screenshot({path:resolve(output,'sentence-guides-expanded.png')});
  assert.deepEqual(errors,[]);
  console.log('PASS: continuous playhead through sentence guides; real-time expanded/collapsed audio drag previews, cancellation, and audio-menu expansion.');
  await page.evaluate(()=>window.openingTest.retimeVoice());
  await page.waitForFunction(()=>document.querySelector('.timeline-story-cue')?.getAttribute('data-cue-start')==='2000000');
  assert.equal(await secondCue.getAttribute('data-cue-start'),'2333333');
  assert.equal(await secondCue.getAttribute('data-cue-end'),'3000000');
  await secondCue.click();
  await page.waitForFunction(()=>document.querySelector('.timeline-story-cue.active')?.getAttribute('data-cue-start')==='2333333');
  assert.deepEqual(errors,[]);
  console.log('PASS: real sentence-guide rendering, click-to-seek/current-sentence highlight, and source-clock guide projection after audio move, trim and speed changes.');
  if(!guidesOnly) {
  await page.getByRole('button',{name:'Audio',exact:true}).click();
  await page.getByRole('button',{name:'Create voiceover',exact:true}).click();
  const dialog=page.locator('#create-voice-dialog');
  await dialog.getByRole('button',{name:'Voice engine',exact:true}).click();
  await dialog.getByRole('option',{name:'VoxCPM2 · Multilingual',exact:true}).click();
  await dialog.getByRole('button',{name:'Write text instead',exact:true}).click();
  const story=dialog.getByRole('checkbox',{name:'Story narration',exact:true});
  await story.waitFor();assert(await story.isChecked());
  assert(await dialog.getByRole('checkbox',{name:'Create captions',exact:true}).isChecked());
  await dialog.getByRole('textbox',{name:'Voiceover text',exact:true}).fill('A quiet evening. A gentle story.');
  await dialog.getByRole('region',{name:'Voiceover content',exact:true}).getByText('Runtime update only · Reuses your VoxCPM2 model',{exact:true}).waitFor().catch(async error=>{
    console.log('Voice dialog state:',await dialog.innerText(),await page.evaluate(()=>window.openingTest.packRequests));assert.deepEqual(errors,[]);throw error;
  });
  assert(await dialog.getByRole('button',{name:'Create voiceover',exact:true}).isDisabled(),'Story must require the updated runtime, not silently use the old worker');
  await story.uncheck();
  assert(await dialog.getByRole('button',{name:'Create voiceover',exact:true}).isDisabled(),'Turning off story mode must not bypass the corrected worker requirement');
  await story.check();
  await page.evaluate(()=>{window.openingTest.storyRuntime=true;});
  await page.waitForFunction(()=>!document.querySelector('#create-voice-dialog .app-primary-action[disabled]'));
  await dialog.getByRole('button',{name:'Close',exact:true}).click();
  await dialog.waitFor({state:'hidden'});
  assert.deepEqual(errors,[]);
  console.log('PASS: story defaults on and the corrected worker is required for story and independent narration.');
  await page.evaluate(()=>{window.openingTest.gpuRuntime=true;});
  await page.getByRole('button',{name:'Create voiceover',exact:true}).click();
  await dialog.getByRole('button',{name:'Voice processing device',exact:true}).click();
  await dialog.getByRole('option',{name:'GPU',exact:true}).click();
  await dialog.getByRole('button',{name:'Write text instead',exact:true}).click();
  await dialog.getByRole('button',{name:'Voice generation GPU',exact:true}).getByText(/GTX 1660 Ti/).waitFor();
  assert(await dialog.getByRole('checkbox',{name:'Lower VRAM usage',exact:true}).isChecked());
  assert(await dialog.getByRole('button',{name:'Create voiceover',exact:true}).isEnabled(),'A 6 GB GPU must remain selectable');
  await page.screenshot({path:resolve(output,'voice-device-controls.png')});
  await dialog.getByRole('button',{name:'Create voiceover',exact:true}).click();
  const notice=page.getByRole('complementary',{name:'Background voice generation',exact:true});
  await page.waitForFunction(()=>window.openingTest.voiceRequests.length===1);
  await dialog.getByRole('button',{name:'Continue editing',exact:true}).waitFor({state:'visible'});
  assert.equal(await dialog.evaluate(d=>d.open),true,'Starting generation must keep its progress dialog open');
  await dialog.getByRole('button',{name:'Continue editing',exact:true}).click();
  await notice.waitFor();assert.equal(await dialog.evaluate(d=>d.open),false);
  await page.screenshot({path:resolve(output,'voice-background-progress.png')});
  assert.equal(await page.evaluate(()=>window.openingTest.voiceRequests.at(-1).voxcpm2.execution.device),'gpu');
  assert.equal(await page.evaluate(()=>window.openingTest.voiceRequests.at(-1).story),true);
  assert.equal(await page.evaluate(()=>window.openingTest.voiceRequests.at(-1).createCaptions),true);
  await page.getByRole('button',{name:'Elements',exact:true}).click();
  await page.getByRole('button',{name:'Add blur region',exact:true}).waitFor();
  await notice.getByRole('button',{name:'Details',exact:true}).click();
  await dialog.getByRole('button',{name:'Continue editing',exact:true}).click();
  assert.equal(await page.evaluate(()=>window.openingTest.voiceCanceled),0);
  await selectMixed();
  await page.getByRole('button',{name:'Link selected clips',exact:true}).click();
  await page.getByRole('button',{name:'Unlink selected clips',exact:true}).waitFor();
  assert.equal(await page.evaluate(()=>window.openingTest.voiceCanceled),0,'Editing must not cancel inference');
  await page.getByRole('button',{name:'Back to projects',exact:true}).click();
  await notice.getByRole('button',{name:'Open project',exact:true}).waitFor();
  assert.equal(await page.evaluate(()=>window.openingTest.voiceCanceled),0,'Navigation must not cancel inference');
  await page.evaluate(()=>{window.openingTest.voiceApplyError=true;window.openingTest.voiceJob.state='ready';});
  await notice.getByText('Voiceover ready',{exact:true}).waitFor();
  await notice.getByRole('button',{name:'Open project',exact:true}).click();
  await notice.getByRole('button',{name:'Add voiceover',exact:true}).waitFor();
  assert.equal(await page.evaluate(()=>window.openingTest.voiceApplied),0,'An application conflict must keep the finished job');
  await notice.getByRole('button',{name:'Details',exact:true}).click();
  await dialog.getByRole('button',{name:'Add voiceover',exact:true}).waitFor();
  assert.equal(await dialog.getByRole('textbox',{name:'Voiceover text',exact:true}).inputValue(),'A quiet evening. A gentle story.');
  assert.match(await dialog.getByRole('button',{name:'Voice engine',exact:true}).innerText(),/VoxCPM2/);
  assert(await dialog.getByRole('checkbox',{name:'Create captions',exact:true}).isChecked(),'Reattaching a background job restores its caption choice');
  await page.evaluate(()=>{window.openingTest.voiceApplyError=false;});
  await dialog.getByRole('button',{name:'Add voiceover',exact:true}).click();
  await page.locator('#timeline-clip-generated-clip').waitFor();
  assert.equal(await page.evaluate(()=>window.openingTest.voiceApplied),1);
  assert.equal(await page.evaluate(()=>window.openingTest.voiceCanceled),0);
  assert(await page.evaluate(()=>window.openingTest.edits.at(-1).type==='link_clips'));
  await page.getByRole('button',{name:'Audio',exact:true}).click();
  await page.getByRole('button',{name:'Create voiceover',exact:true}).click();
  await dialog.getByRole('button',{name:'Voice engine',exact:true}).click();
  await dialog.getByRole('option',{name:'VoxCPM2 · Multilingual',exact:true}).click();
  await dialog.getByRole('button',{name:'Write text instead',exact:true}).click();
  await dialog.getByRole('textbox',{name:'Voiceover text',exact:true}).fill('Retry this story.');
  await dialog.getByRole('button',{name:'Create voiceover',exact:true}).click();
  await dialog.getByRole('button',{name:'Continue editing',exact:true}).click();
  await notice.waitFor();
  await page.evaluate(()=>{Object.assign(window.openingTest.voiceJob,{state:'failed',error:'GPU ran out of memory.'});});
  await notice.getByRole('button',{name:'Retry on CPU',exact:true}).click();
  await page.waitForFunction(()=>window.openingTest.voiceRequests.at(-1).voxcpm2.execution.device==='cpu');
  await notice.getByRole('button',{name:'Cancel',exact:true}).click();
  await notice.waitFor({state:'detached'});
  assert.equal(await page.evaluate(()=>window.openingTest.voiceCanceled),1);
  assert.deepEqual(errors,[]);
  console.log('PASS: 6 GB GPU selection, background editing/linking, dialog hide/reopen, navigation and ready-job reattachment, one additive application, explicit CPU retry and cancel. Native lifecycle mocked.');
  }
  }
} finally {
  if (browser) await browser.close();
  await new Promise(resolve => server.close(resolve));
}
