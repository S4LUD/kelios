// Executable preview lifecycle/geometry checks; no desktop, user media or capture.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import vm from 'node:vm';
const read=path=>readFileSync(new URL('../'+path,import.meta.url),'utf8');
const source=read('assets/canvas-follow.js');
const root={isConnected:true,dataset:{projectOwner:'fixture',effectTime:'0'}};
const canvas={dataset:{canvasFit:'fill',canvasAspect:String(9/16),canvasPositionX:'25',canvasPositionY:'50'}};
const viewport={style:{width:'90px',height:'160px'}};
const content={style:{width:'320px',height:'160px',left:'-57.5px',top:'0px'}};
const elements={'editor-video-preview':root,'editor-preview-canvas':canvas,'editor-preview-viewport':viewport,'editor-preview-content':content};
let receive;
const context=vm.createContext({document:{getElementById:id=>elements[id]},dioxus:{recv:()=>new Promise(resolve=>{receive=resolve;})}});
const run=vm.runInContext(`(async()=>{${source}\n})()`,context);
const send=async config=>{assert(receive);const resolve=receive;receive=null;resolve(config);await new Promise(resolve=>setImmediate(resolve));};
const clip={id:'a',asset:'original',start:0,duration:4_000_000,source_start:0,source_duration:4_000_000,scale:1000,x:0,y:0,before:0,after:0};
const config={enabled:true,owner:'fixture',tps:1_000_000,view_aspect:9/16,clips:[clip],plan:{source_asset_id:'original',settings:{source_aspect_milli:2000},points:[
  {at_ticks:0,x:5000,y:5000},{at_ticks:1_000_000,x:2000,y:5000},{at_ticks:3_000_000,x:8000,y:5000}]}};
const origin=x=>Math.max(0,Math.min(1,(x-.140625)/.71875));
const panLeft=()=>parseFloat(content.style.left)+(parseFloat(content.style.translate)||0);
const check=(time,x)=>{root.keliosFollowAt(time);assert(Math.abs(panLeft()+230*origin(x))<1e-7);assert.equal(parseFloat(content.style.top),0);};
await send(config);
check(0,.5);check(1,.2);check(2,.5);check(3,.8);
const at3=panLeft();check(.5,.35);check(3,.8);assert.equal(panLeft(),at3,'Seeking/replay must be deterministic');
await send({...config,clips:[{...clip,duration:2_000_000}]});check(1.5,.8);
await send({...config,clips:[{...clip,duration:1_333_333,source_duration:3_999_999}]});check(1,.8);
await send({...config,clips:[{...clip,source_start:1_000_000,source_duration:2_000_000,duration:2_000_000}]});check(0,.2);check(1,.5);
await send({...config,clips:[{...clip,asset:'imported'}]});root.keliosFollowAt(1);assert.equal(panLeft(),-57.5,'Imports keep manual framing');
await send({...config,clips:[{...clip,duration:2_000_000,source_duration:2_000_000,before:500_000,after:500_000},
  {...clip,id:'b',asset:'imported',start:2_000_000,duration:2_000_000}]});
root.keliosFollowAt(2-.000001);const left=panLeft();
root.keliosFollowAt(2+.000001);assert(Math.abs(left-panLeft())<.001,'No crop jump at transition midpoint');
root.keliosFollowAt(2);assert(Math.abs(panLeft()+230*.375)<1e-7);
root.keliosFollowAt(2.5);assert.equal(panLeft(),-57.5);
// Version 2 follows an analytic trajectory at every requested refresh time,
// including 240 Hz. There is no ten-Hz motion grid or extra timer.
const continuous={...config,plan:{...config.plan,version:2,smoothing_ticks:250000,points:[
  {at_ticks:0,x:5000,y:5000,target:[5000,5000]},
  {at_ticks:1_003_000,x:5000,y:5000,target:[8000,5000]}]}};
for(const version of [2,3,4,5,6,7]){
await send({...continuous,plan:{...continuous.plan,version}});check(1.003,.5);
const positions=[];
for(let frame=1;frame<=24;frame++){
  const at=1.003+frame/240,ticks=Math.round(at*1e6);
  check(at,Math.round(8000+(5000-8000)*Math.exp(-(ticks-1003000)/250000))/10000);
  positions.push(panLeft());assert.equal(content.style.left,'-57.5px','Motion must not update layout offsets');
}
assert.equal(new Set(positions).size,24,'Every 240 Hz frame must advance rather than hold for 100 ms');
}
// Version 6 follows a linearly moving target analytically, then continues with
// an exponential tail. This matches Rust's first-order ramp response exactly.
const rampConfig={...config,plan:{...config.plan,version:6,smoothing_ticks:250000,caret_ramp_starts:[1_000_000],points:[
  {at_ticks:0,x:5000,y:5000,target:[5000,5000]},
  {at_ticks:1_000_000,x:5000,y:5000,target:[6000,5000]},
  {at_ticks:3_000_000,x:7750,y:5000,target:[8000,5000]}]}};
const rampX=ticks=>ticks<1_000_000?5000:ticks<3_000_000
  ?Math.round(6000+.001*(ticks-1_000_000-250000)+(-750)*Math.exp(-(ticks-1_000_000)/250000))
  :Math.round(8000-250*Math.exp(-(ticks-3_000_000)/250000));
for(const version of [6,7]) {
await send({...rampConfig,plan:{...rampConfig.plan,version}});
for(const seconds of [0,.999999,1,1.5,2.5,2.9,2.999999,3,3.1,3.8,1.5,2.9]) check(seconds,rampX(Math.round(seconds*1e6))/10000);
const rampPositions=[];
for(let frame=0;frame<24;frame++){
  const seconds=2.8+frame/240;check(seconds,rampX(Math.round(seconds*1e6))/10000);rampPositions.push(panLeft());
}
assert.equal(new Set(rampPositions).size,24,'Sparse typing must keep moving late in the gap at 240 Hz');
await send({...rampConfig,plan:{...rampConfig.plan,version},clips:[{...clip,duration:1_333_333,source_duration:3_999_999}]});
for(const seconds of [.5,.8,1,1.1]) check(seconds,rampX(Math.floor(seconds*3e6))/10000);
}
await send(config);root.keliosFollowAt(3);
await send({...config,enabled:false});assert.equal(content.style.left,'-57.5px','Off restores saved manual position');assert.equal(content.style.translate,'');assert.equal(content.style.willChange,'');
await send(config);root.keliosFollowAt(3);
canvas.dataset.canvasFit='fit';content.style.left='0px';root.keliosFollowAt(1);assert.equal(content.style.left,'0px');assert.equal(content.style.translate,'','Fit removes compositor pan');
canvas.dataset.canvasFit='fill';root.dataset.projectOwner='new-project';root.keliosFollowAt(1);assert.equal(content.style.left,'0px','Stale project cannot alter new project layout');
root.dataset.projectOwner='fixture';
const replacement=()=>{};root.keliosFollowAt=replacement;await send({stop:true});await run;
assert.equal(root.keliosFollowAt,replacement,'Old cleanup must not delete a replacement runtime');
assert(!/requestAnimationFrame|setInterval|setTimeout|addEventListener|\.play\(|\.pause\(|currentTime\s*=/.test(source),'Reuse the existing clock without capture or playback mutations');
const controls=read('src/app/features/editor/canvas_follow.rs');
assert(controls.includes('OutputAspect::Portrait')&&controls.includes('CanvasFit::Fill'));
assert(controls.includes('canvas_follow_supported(value)'));
assert(controls.includes('typing_tracking_note(&active.project)'));
assert(controls.includes('stationary mouse cannot follow moving text'));
const caretReader=read('crates/kelios-capture/src/windows/caret.rs');
const accessibility=read('crates/kelios-capture/src/windows/caret/accessibility.rs');
const caretWorker=read('crates/kelios-capture/src/windows/caret/caret_worker.rs');
const caretSelection=read('crates/kelios-capture/src/windows/caret/selection.rs');
const cursorCapture=read('crates/kelios-capture/src/windows/cursor.rs');
assert(cursorCapture.includes('caret_reader.query(&target, bounds)'));
assert(cursorCapture.includes('if !allowed { caret_reader.clear(); }'));
const queryBody=caretReader.split('pub(super) fn query(')[1].split('#[derive(Default)]')[0];
assert(queryBody.includes('let native = foreground_caret(target, bounds);'));
assert(queryBody.includes('let accessible = self.fallback.query(key);'),
  'Accessibility must keep running when native geometry reports an internal anchor');
assert(queryBody.includes('self.selection.select(key, native, accessible, Instant::now())'));
assert(!queryBody.includes('return Some(position)'), 'A native caret must not bypass source arbitration');
assert(caretSelection.includes('sample.sampled_at')&&caretSelection.includes('TYPING_RECENCY_MS'));
assert(caretWorker.includes('sampled_at: reply.request.started'),
  'Polling cached geometry must not renew its timestamp');
assert(caretWorker.includes('bounded::<Request>(1)')&&caretWorker.includes('reply.try_lock()'));
assert(caretWorker.includes('generation.fetch_add')&&caretWorker.includes('valid_reply('));
assert(accessibility.includes('COINIT_MULTITHREADED')&&accessibility.includes('CoUninitialize()'));
assert(accessibility.includes('SetConnectionTimeout(100)')&&accessibility.includes('SetTransactionTimeout(100)'));
assert(accessibility.includes('GetCaretRange(')&&accessibility.includes('GetBoundingRectangles()'));
assert(accessibility.includes('CurrentIsPassword()')&&accessibility.includes('CurrentHasKeyboardFocus()'));
assert(accessibility.includes('validate_insertion_range(range)'),
  'TextPattern2 ranges must also be checked for collapsed insertion endpoints');
assert(accessibility.includes('CaretFailure')&&/hresult:\s*Some/.test(accessibility),
  'Provider failures must retain diagnostic context rather than becoming indistinguishable missing geometry');
const diagnostic=read('crates/kelios-capture/src/windows/caret/diagnostics.rs');
assert(diagnostic.includes('bounded::<String>(32)')&&diagnostic.includes('(1..=30).contains'));
assert(diagnostic.includes('recv_timeout')&&!/\.join\(/.test(diagnostic));
assert(!/\.(?:GetText|CurrentName|CurrentValue|SetFocus|Select|ScrollIntoView)\(/.test(diagnostic));
assert(read('crates/kelios-capture/Cargo.toml').includes('required-features = ["caret-diagnostics"]'));
assert(!/\.(?:GetText|CurrentName|CurrentValue|FindAll|FindFirst|SetFocus|Select|ScrollIntoView)\(/.test(accessibility),
  'Caret fallback must not read content, walk the tree or mutate the target app');
assert(read('src/app/features/editor/editor_tools_panel.rs').includes('canvas_follow::FollowControls'));
assert(read('src/app/features/editor/editor_playback.rs').includes('update_follow_preview(current)'));
assert(read('crates/kelios-project/src/schema/recording.rs').includes('canvas_owns_motion()'));
assert(read('src/app/features/editor/canvas_follow.rs').includes('including when Off is selected'));
assert(read('crates/kelios-project/src/canvas_follow.rs').includes('ALGORITHM_VERSION:u32=7'));
assert(read('crates/kelios-project/src/canvas_follow/generate.rs').includes('repaired.accepts(event)'));
assert(read('crates/kelios-project/src/canvas_follow/generate.rs').includes('caret_activity_at=Some(event.at_ticks)'),
  'Rejected anchor coordinates still count as typing activity for Smart priority');
console.log('PASS: activity crop interpolation, trims/speed, deterministic scrubbing, transition continuity, imported isolation, Off/Fit, owner/unmount guards and existing-clock wiring.');
