import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
const code=readFileSync(new URL('../assets/dropdown-positioning.js',import.meta.url),'utf8');
const AsyncFunction=Object.getPrototypeOf(async function(){}).constructor;
async function check(top,bottom,height,expected){
  let frame,finish,opened=false;
  const anchor={isConnected:true,getBoundingClientRect:()=>({top,bottom,width:180,height:bottom-top,left:84}),contains:()=>false};
  const root={querySelector:()=>anchor};
  const menu={isConnected:true,offsetWidth:180,get scrollHeight(){return opened?height:0;},style:{},classList:{contains:name=>name==='custom-picker-menu'},closest:selector=>selector==='.custom-picker'?root:null,
    setAttribute(){},matches:()=>opened,showPopover(){opened=true;},hidePopover(){},getBoundingClientRect(){return {height:Math.min(height,parseFloat(this.style.maxHeight)),left:84,right:264,top:0,bottom:height};}};
  const document={body:{},querySelectorAll:()=>[menu],addEventListener(){},removeEventListener(){}};
  const observer=class{observe(){}unobserve(){}disconnect(){}};
  const run=new AsyncFunction('document','window','innerWidth','innerHeight','requestAnimationFrame','cancelAnimationFrame','MutationObserver','ResizeObserver','getComputedStyle','dioxus',code)(
    document,{addEventListener(){},removeEventListener(){}},800,700,callback=>{frame=callback;return 1;},()=>{},observer,observer,()=>({maxHeight:'260'}),{recv:()=>new Promise(resolve=>finish=resolve)});
  frame();
  const actual=parseFloat(menu.style.top);
  if(expected==='below')assert.equal(actual,bottom+6);else assert.equal(actual,top-6-Math.min(height,parseFloat(menu.style.maxHeight)));
  assert(actual>=8&&actual+Math.min(height,parseFloat(menu.style.maxHeight))<=692);
  finish({stop:true});await run;
}
await check(103,141,150,'below'); // regression: 89px above previously forced upward
await check(12,50,260,'below');
await check(620,658,150,'above');
await check(300,338,600,'below'); // neither fits: roomier side, scroll constrained
await check(450,488,100,'below'); // full menu fits below, even with more room above
await check(450,488,180,'below'); // measure after opening: hidden popovers report zero height
console.log('PASS: dropdowns fit below, flip near bottom, and scroll only when needed.');
