import test from 'node:test';
import assert from 'node:assert/strict';
import SwaggerParser from '@apidevtools/swagger-parser';
import { database } from './database.mjs';
import { feedbackHandler, feedbackProof } from '../functions/_shared/feedback_handler.ts';
import { base64url } from '../functions/_shared/license_protocol.ts';
const fixtureEndpoint=`https://discord.com/api/webhooks/100000000000000000/${'x'.repeat(68)}`;
async function device(){const pair=await crypto.subtle.generateKey('Ed25519',false,['sign','verify']);return {pair,pub:base64url(new Uint8Array(await crypto.subtle.exportKey('raw',pair.publicKey)))};}
async function body(dev,message='Synthetic feedback @everyone',request_id=crypto.randomUUID()){
  const b={protocol_version:1,request_id,device_public_key:dev.pub,category:'bug',message,timestamp:Math.floor(Date.now()/1000)};
  return {...b,signature:base64url(new Uint8Array(await crypto.subtle.sign('Ed25519',dev.pair.privateKey,feedbackProof(b))))};
}
async function invoke(handler,b){const r=await handler(new Request('https://test.invalid/functions/v1/kelios-feedback/v1/messages',{
  method:'POST',headers:{'content-type':'application/json'},body:JSON.stringify(b)}));
  assert.equal(r.headers.get('cache-control'),'no-store');return {status:r.status,body:await r.json()};}
function rpc(db){return async(op,args)=>db.transaction(async tx=>{await tx.exec('set local role service_role');
  return(await tx.query('select public.kelios_feedback_backend($1,$2::jsonb) as result',[op,JSON.stringify(args)])).rows[0].result;});}
test('feedback contract is valid and does not accept attachments or a destination',async()=>{
  const spec=await SwaggerParser.validate(new URL('../../docs/feedback.openapi.yaml',import.meta.url).pathname.slice(process.platform==='win32'?1:0));
  const schema=spec.paths['/kelios-feedback/v1/messages'].post.requestBody.content['application/json'].schema;
  assert.equal(schema.additionalProperties,false);assert(!schema.properties.webhook);assert(!schema.properties.attachments);
});
test('feedback tables and secret bridge reject anonymous/customer roles',async()=>{
  const db=await database();try{for(const role of ['anon','authenticated']){
    await db.exec(`set role ${role}`);await assert.rejects(db.query('select * from app_feedback.requests'),/permission denied/);
    await assert.rejects(db.query('select public.kelios_feedback_hook()'),/permission denied/);
    await assert.rejects(db.query("select public.kelios_feedback_backend('begin','{}')"),/permission denied/);await db.exec('reset role');
  }}finally{await db.close();}
});
test('confirmed feedback is posted once, mention-safe, and text is not stored',async()=>{
  const db=await database();const dev=await device();let sends=0;const b=await body(dev);
  const handler=feedbackHandler({rpc:rpc(db),endpoint:async()=>fixtureEndpoint,send:async(url,payload)=>{
    sends++;assert.equal(new URL(url).search,'?wait=true');assert.deepEqual(payload.allowed_mentions.parse,[]);assert.equal(payload.flags,4);
    assert(payload.content.includes(b.message));return Response.json({id:'100000000000000001'});
  }});
  try{
    assert.deepEqual(await invoke(handler,b),{status:200,body:{sent:true}});
    assert.deepEqual(await invoke(handler,b),{status:200,body:{sent:true}});assert.equal(sends,1);
    assert.equal((await invoke(handler,{...b,message:'Tampered'})).status,401);
    const changed=await body(dev,'Another message',b.request_id);assert.equal((await invoke(handler,changed)).status,409);
    const row=(await db.query('select * from app_feedback.requests where request_id=$1',[b.request_id])).rows[0];
    assert.equal(row.status,'sent');assert(!JSON.stringify(row).includes(b.message));assert.equal(sends,1);
  }finally{await db.close();}
});
test('timeouts remain uncertain and are not automatically sent again',async()=>{
  const db=await database();const dev=await device();const b=await body(dev);let sends=0;
  const handler=feedbackHandler({rpc:rpc(db),endpoint:async()=>fixtureEndpoint,send:async()=>{sends++;throw Error('secret URL must not appear');}});
  try{assert.equal((await invoke(handler,b)).status,202);const retry=await invoke(handler,b);
    assert.equal(retry.status,202);assert.equal(retry.body.sent,false);assert.equal(sends,1);
    assert(!JSON.stringify(retry).includes('secret URL'));}finally{await db.close();}
});
test('definitive Discord rate limits preserve retry safety and device quotas apply',async()=>{
  const db=await database();const dev=await device();let calls=0;const b=await body(dev);
  const handler=feedbackHandler({rpc:rpc(db),endpoint:async()=>fixtureEndpoint,send:async()=>{
    calls++;return calls===1?new Response(null,{status:429}):Response.json({id:'100000000000000001'});
  }});
  try{assert.equal((await invoke(handler,b)).status,429);assert.equal((await invoke(handler,b)).status,200);
    assert.equal((await invoke(handler,await body(dev,'Second feedback'))).status,200);
    assert.equal((await invoke(handler,await body(dev,'Fourth limited attempt'))).status,429);
    assert.equal(calls,3);}finally{await db.close();}
});
test('malformed inputs, invalid clock and foreign endpoints fail before delivery',async()=>{
  const dev=await device();const b=await body(dev);let sends=0;
  const handler=feedbackHandler({rpc:async()=>({claimed:true}),endpoint:async()=>fixtureEndpoint,send:async()=>{sends++;return Response.json({id:'100000000000000001'});}});
  for(const invalid of [{...b,attachments:[]},{...b,message:''},{...b,message:'x'.repeat(1601)},
    {...b,category:['bug']},{...b,timestamp:1},{...b,signature:'A'.repeat(86)}])assert((await invoke(handler,invalid)).status>=400);
  assert.equal(sends,0);
  const foreign=feedbackHandler({rpc:async()=>({claimed:true}),endpoint:async()=> 'https://evil.invalid/private-token',send:async()=>{sends++;throw Error('secret');}});
  const result=await invoke(foreign,b);assert.equal(result.status,503);assert(!JSON.stringify(result).includes('private-token'));assert.equal(sends,0);
});
