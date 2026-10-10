// Offline event-bridge regression checks: no provider, HTTP calls or build.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
const source=readFileSync(new URL('../assets/editor-ai-stream.js',import.meta.url),'utf8');
const AsyncFunction=Object.getPrototypeOf(async function(){}).constructor;
async function fixture(deferred=false) {
  let handler, stop, subscribe, removed=0, nextFrame=0;
  const output=[], frames=new Map();
  const subscription=new Promise(resolve=>{subscribe=resolve;});
  const window={__TAURI__:{event:{listen:async (_name,callback,options)=>{
    assert.equal(options.target.label,'main');handler=callback;
    if (deferred) await subscription;
    return ()=>{removed++;};
  }}}};
  const dioxus={send:p=>output.push(p),recv:()=>new Promise(resolve=>{stop=resolve;})};
  const run=new AsyncFunction('window','dioxus','requestAnimationFrame','cancelAnimationFrame',source)(
    window,dioxus,cb=>{frames.set(++nextFrame,cb);return nextFrame;},id=>frames.delete(id));
  await Promise.resolve();await Promise.resolve();
  return {output,frames,run,get removed(){return removed;},subscribe,
    emit:p=>handler({payload:p}),stop:()=>stop({stop:true}),
    flush:()=>{for(const [id,cb]of frames){frames.delete(id);cb();}}};
}
const f=await fixture();
assert.equal(f.output[0].ready,true);
const update=(sequence,text)=>({request_id:'request',sequence:String(sequence),text,thinking:'Provided summary'});
f.emit(update(1,'a'));f.emit(update(2,'ab'));f.emit(update(1,'old'));
assert.equal(f.output.length,1); // No fabricated timer output before a paint.
f.flush();assert.equal(f.output[1].text,'ab');assert.equal(f.output[1].sequence,'2');
f.emit(update(3,'abc'));f.stop();await f.run;
assert.equal(f.removed,1);assert.equal(f.frames.size,0);assert.equal(f.output.length,2);
const early=await fixture(true);early.stop();early.subscribe();await early.run;
assert.equal(early.removed,1);assert.equal(early.output.length,0);
console.log('Chat stream bridge: coalescing, ordering and teardown checks passed.');
