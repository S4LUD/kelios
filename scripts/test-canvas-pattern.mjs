// Synthetic DOM/lifecycle coverage; no desktop app or user media is accessed.
import assert from 'node:assert/strict';
import vm from 'node:vm';
import {readFileSync} from 'node:fs';
const read=path=>readFileSync(new URL('../'+path,import.meta.url),'utf8');
const created=[],images=[],errors=[];
class Surface {
  constructor(){this.style={display:'none'};this.isConnected=true;this.width=300;this.height=150;this.draws=[];this.fills=[];}
  getBoundingClientRect(){return {width:400,height:800};}
  getContext(){return {fillRect:(...args)=>this.fills.push(args),drawImage:(...args)=>this.draws.push(args),createPattern:(tile,repeat)=>({tile,repeat})};}
}
const canvas=new Surface();let resize;
class Image {constructor(){images.push(this);}set src(value){this.url=value;}}
let resolve;
const messages=[];
const send=async message=>{if(resolve){const callback=resolve;resolve=null;callback(message);}else messages.push(message);await new Promise(done=>setImmediate(done));};
const scope=vm.createContext({devicePixelRatio:1,Image,
  document:{getElementById:id=>id==='editor-preview-pattern'?canvas:null,createElement:()=>{const surface=new Surface();created.push(surface);return surface;}},
  ResizeObserver:class {constructor(callback){resize=this;this.callback=callback;}observe(){this.observing=true;}disconnect(){this.disconnected=true;}},
  requestAnimationFrame(){throw Error('Static patterns must not schedule per-frame work');},
  dioxus:{recv:()=>messages.length?Promise.resolve(messages.shift()):new Promise(done=>resolve=done),send:value=>errors.push(value)},
});
const task=vm.runInContext(`(async()=>{${read('assets/canvas-pattern.js')}\n})()`,scope);
const config={enabled:true,source:'owned-logo.png',color:0,settings:{asset_id:'logo',size_percent:12,spacing_percent:50}};
await send(config);assert.equal(images.length,1);images[0].onload();
let tile=created.at(-1);assert.equal(tile.width,72);assert.equal(tile.height,72);
assert.deepEqual(tile.draws[0].slice(1),[12,12,48,48]);
assert.equal(canvas.style.display,'block');
const previousDraws=canvas.fills.length;
await send({...config,color:0x123456});assert.equal(images.length,1,'Color changes reuse the decoded image');
assert(canvas.fills.length>previousDraws);
canvas.keliosPatternUpdate({...config.settings,size_percent:20});
assert.equal(created.at(-1).width,120);
await send({...config,pending:true});assert.equal(created.at(-1).width,120,'Intermediate acknowledgements retain the newer draft');
await send({...config,pending:false});assert.equal(created.at(-1).width,72,'Undo/final state restores persisted geometry');
resize.callback();assert.equal(images.length,1,'Resizing does not reload the image');
await send({...config,source:'replacement.png'});assert.equal(images.length,2);
assert.equal(created.at(-1).draws[0][0],images[0],'Keep valid pixels while replacement loads');
const obsolete=images[1].onload;
await send({...config,source:'latest.png'});obsolete();
assert.equal(created.at(-1).draws[0][0],images[0],'A stale load must not replace the latest selection');
images[2].onload();assert.equal(created.at(-1).draws[0][0],images[2]);
await send({...config,source:'missing.png'});images[3].onerror();assert.equal(errors.length,1);
await send({...config,enabled:false});assert.equal(canvas.style.display,'none');
await send({stop:true});await task;assert(resize.disconnected);assert.equal(canvas.keliosPatternUpdate,undefined);
const controls=read('src/app/features/editor/canvas_background.rs');
assert(controls.includes('(CanvasBackgroundMode::ImagePattern,"Image Pattern")'));
assert(controls.includes('canvas-background-pages show-pattern'));
const css=read('assets/editor/06-preview.css');
assert.match(css,/grid-template-columns:100% 100% 100%/);
assert.match(css,/\.canvas-background-pages\.show-pattern \{ transform:translateX\(-200%\)/);
assert(read('src/app/features/editor/canvas_pattern.rs').includes('EditOperation::SetCanvasPattern {settings:None}'));
assert(read('src/app/features/editor/editor_preview.rs').includes('canvas_background::PatternPreview'));
assert(read('crates/kelios-encode/src/editor_export_graph.rs').includes('canvas::append_canvas_output'));
assert(read('crates/kelios-encode/src/export_graph/canvas.rs').includes('prepare_pattern_background'));
console.log('PASS: static pattern geometry, shared image reuse, resize, drafts, replacement/cancellation, mode switching, errors and cleanup.');
