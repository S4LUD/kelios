import {readEditorCssSources} from './read-editor-css-sources.mjs';
import {readEditorPanelSources, readExportGraphSources} from './read-editor-panel-sources.mjs';
// Synthetic presentation/lifecycle checks. No user files or live decoder.
import assert from 'node:assert/strict';
import vm from 'node:vm';
import {readFileSync} from 'node:fs';
const read=p=>readFileSync(new URL('../'+p,import.meta.url),'utf8');
class Classes {constructor(){this.items=new Set();}contains(name){return this.items.has(name);}}
class Surface {
  constructor(id=''){this.id=id;this.width=320;this.height=180;this.style={visibility:'hidden',display:'none'};this.classList=new Classes();this.isConnected=true;this.draws=[];this.scales=[];this.gradients=[];}
  getContext(){return {createLinearGradient:()=>{const gradient={stops:[],addColorStop(at,color){this.stops.push([at,color]);}};this.gradients.push(gradient);return gradient;},fillRect(){},save(){},restore(){},translate(){},scale:(...args)=>this.scales.push(args),transform(){},beginPath(){},rect(){},clip(){},drawImage:(...args)=>this.draws.push(args)};}
}
const nodes=new Map(),created=[],callbacks=new Map(),errors=[];
let sequence=0,receive,bounds={width:400,height:700},pending=false;
const ambient=new Surface('editor-preview-ambient');ambient.parentElement={getBoundingClientRect:()=>bounds};nodes.set(ambient.id,ambient);
const media={id:'active',videoWidth:1920,videoHeight:1080,currentTime:0,readyState:2,seeking:false,src:'asset://main',getVideoPlaybackQuality:()=>({totalVideoFrames:7})};
const content={classList:new Classes(),getBoundingClientRect:()=>({width:400,height:225}),querySelector:selector=>selector.includes('data-editor-video-active')?media:null};
const root={dataset:{effectTime:'0'},hasAttribute:()=>pending};
nodes.set('editor-preview-content',content);nodes.set('editor-video-preview',root);
const filtered=new Surface('editor-preview-adjusted-frame');filtered.keliosAdjustments={config:{enabled:true}};nodes.set(filtered.id,filtered);
const transition=new Surface('editor-preview-transition');nodes.set(transition.id,transition);
const sandbox=vm.createContext({console,document:{hidden:false,getElementById:id=>nodes.get(id),createElement:type=>{assert.equal(type,'canvas','Ambient must never allocate video or audio');const surface=new Surface();created.push(surface);return surface;}},
  DOMMatrix:class {constructor(){this.a=this.d=1;this.b=this.c=this.e=this.f=0;}},
  devicePixelRatio:2,
  getComputedStyle:()=>({transform:'none',transformOrigin:'0px 0px',opacity:'1',clipPath:'none'}),
  requestAnimationFrame:callback=>{callbacks.set(++sequence,callback);return sequence;},cancelAnimationFrame:id=>callbacks.delete(id),
  dioxus:{recv:()=>new Promise(resolve=>{receive=resolve;}),send:message=>errors.push(message)}
});
const task=vm.runInContext('(async()=>{'+read('assets/canvas-ambient.js')+'})()',sandbox);
const send=async value=>{receive(value);await new Promise(resolve=>setImmediate(resolve));};
const tick=()=>{const batch=[...callbacks.values()];callbacks.clear();for(const callback of batch)callback();};
await send({mode:'blurred_video',blur_percent:40,dim_percent:25});tick();
assert.equal(created[0].draws.at(-1)[0],media);
assert.equal(ambient.style.visibility,'visible');
assert.equal(ambient.style.opacity,'1');assert.match(ambient.style.transition,/opacity 180ms/);
assert.match(created[1].gradients[0].stops[0][1],/rgba\(255,255,255,0\.04/,'Glass must include a subtle highlight, not blur alone');
assert.equal(ambient.width,800);assert.equal(ambient.height,1400,'Render at physical display resolution');
assert.equal(created[0].width,800);assert.equal(created[0].height,1400,'Picture resolution and framing must not change with blur padding');
assert.deepEqual(created[1].draws.at(-1).slice(1),[-12,-12],'Use a 1:1 padded intermediate, not an enlarged thumbnail');
const cover=created[0].scales.at(-1);
await send({mode:'blurred_video',blur_percent:100,dim_percent:25});tick();
assert.deepEqual(created[0].scales.at(-1),cover,'Increasing blur must not zoom the source');
assert.equal(created[0].height,1400);
assert.equal(created[2].draws.length,18,'Extend edges and corners rather than zooming for both blur levels');
await send({mode:'blurred_video',blur_percent:0,dim_percent:25});tick();
assert.deepEqual(created[0].scales.at(-1),cover,'Sharp and blurred fill share exactly the same framing');
assert.equal(created[0].height,1400,'Sharp fill retains the full output pixel height');
assert.deepEqual(created[1].draws.at(-1).slice(1).map(Math.abs),[0,0]);
const count=ambient.draws.length;tick();assert.equal(ambient.draws.length,count,'Paused identical frames should not be redrawn');
media.currentTime=.02;root.dataset.effectTime='.02';tick();assert.equal(ambient.draws.length,count,'Playback clock changes without a newly decoded frame must not rerender blur');
media.seeking=true;media.currentTime=2;tick();assert.equal(ambient.draws.length,count,'Hold the previous complete background during seeks');media.seeking=false;
filtered.style.display='block';content.classList.items.add('editor-filter-preview-active');tick();
assert.equal(created[0].draws.at(-1)[0],filtered,'Ambient must consume filtered pixels');
const beforeDecodedFrame=ambient.draws.length;
filtered.keliosAdjustments.presentationSerial=1;tick();
assert.equal(ambient.draws.length,beforeDecodedFrame+1,'New filtered pixels at the same paused timestamp must refresh ambient');
transition.style.display='block';root.dataset.effectTime='2';tick();
assert.equal(created[0].draws.at(-1)[0],transition,'Composited transition frame takes precedence');
pending=true;root.dataset.effectTime='0';const replayCount=ambient.draws.length;tick();assert.equal(ambient.draws.length,replayCount);pending=false;
bounds={width:4000,height:8000};root.dataset.effectTime='3';tick();assert(ambient.width<=4096&&ambient.height<=4096,'Bound background processing resolution without a low-resolution preview cap');
ambient.keliosAmbientUpdate({mode:'blurred_video',blur_percent:90,dim_percent:30},true);
await send({settings:{mode:'color',blur_percent:40,dim_percent:25},pending:true});tick();
assert.equal(ambient.style.visibility,'visible','Intermediate save replies must not erase a live draft');
await send({settings:{mode:'color',blur_percent:40,dim_percent:25},pending:false});tick();assert.equal(ambient.style.visibility,'hidden');
assert.equal(ambient.style.opacity,'0');assert.match(ambient.style.transition,/visibility 0s linear 180ms/,'Leave the previous backdrop composited during fade-out');
await send({stop:true});await task;
assert.equal(callbacks.size,0);assert.equal(ambient.keliosAmbientUpdate,undefined);assert.equal(errors.length,0);
const graph=readExportGraphSources();
assert.match(graph,/\[canvasambientinput\]scale=\{canvas_width\}:\{canvas_height\}[^\n]*crop=\{canvas_width\}:\{canvas_height\}\{blur\}/,'Export must keep framing independent of blur too');
assert.doesNotMatch(graph,/let overscan=/);
assert(graph.indexOf('split=2[canvasforeground][canvasambientinput]')<graph.search(/append_media_overlays\(\s*project/),'Do not repeat captions/elements/camera in ambient');
assert.doesNotMatch(read('src/app/components/color_wheel.rs'),/canvas-color-presets|Black background|White background/,'Black and white remain available through the picker, not duplicate buttons');
const controls=read('src/app/features/editor/canvas_background.rs');
assert.doesNotMatch(controls,/\(CanvasBackgroundMode::VideoFill,"Video Fill"\)/);
assert.match(controls,/Glass strength/);
assert.match(controls,/\(CanvasBackgroundMode::BlurredVideo,"Glass Video"\)/,'Visible name matches the glass effect without changing saved tags');
const colorPage=controls.split('class:"canvas-background-page canvas-color-slot"')[1].split('class:"canvas-background-page canvas-ambient-options"')[0];
const videoPage=controls.split('class:"canvas-background-page canvas-ambient-options"')[1].split('fn CanvasPaddingControl')[0];
for(const page of [colorPage,videoPage])assert.match(page,/CanvasPaddingControl \{value:padding_percent/,'Padding belongs inside both horizontally sliding pages and shares its value');
assert.doesNotMatch(readEditorPanelSources(),/Padding: \{shown_padding\}/,'Do not leave a stationary Padding control outside the sliding view');
assert.match(readEditorPanelSources(),/color_controls:rsx!/,'Keep the picker mounted in the shared sliding view');
assert.match(read('assets/canvas-ambient.js'),/opacity 180ms ease/,'Crossfade backgrounds without hiding the foreground components');
const css=readEditorCssSources();
const sections=css.match(/\.canvas-background-pages \{[^}]+\}/)?.[0];
assert.match(sections,/grid-template-columns:100% 100%/);
assert.match(sections,/transition:transform 220ms/,'Switch modes using horizontal page sliding');
assert.match(css,/\.canvas-background-pages\.show-video \{ transform:translateX\(-100%\)/);
assert.doesNotMatch(sections,/opacity|grid-template-rows/,'Do not fade or vertically collapse settings views');
assert.match(css,/\.canvas-background-page\[inert\] \{ height:0; min-height:0;/,'The inactive page must not reserve empty space above Padding');
assert.match(readEditorCssSources(),/\.editor-tools-body \.canvas-background-modes > button \{[^}]*background:transparent;[^}]*box-shadow:none;/,'Background modes must not inherit primary-action button styling');
assert.match(read('assets/native-editor-preview.js'),/canvasAmbient\s*===\s*['"]video['"]/,'Reject late native surface acknowledgements during ambient handoff');
console.log('PASS: shared decoded frames, filtered/transition priority, seek/replay retention, paused-frame reuse, bounded resolution, solid-color fallback and cleanup.');
