import test from 'node:test';
import assert from 'node:assert/strict';
import { database } from './database.mjs';
import SwaggerParser from '@apidevtools/swagger-parser';
import { licensingHandler } from '../functions/_shared/license_handler.ts';
import { adminHandler } from '../functions/_shared/admin_handler.ts';
import { base64url, decode64, digest, payloadHash, proofMessage, signerFromSeed, verificationKey, encoder, generateLicenseKey } from '../functions/_shared/license_protocol.ts';

function backend(db, signer) {
  return { issuer: 'https://test.invalid/functions/v1/kelios-license', signer: async () => signer,
    async rpc(operation, args) {
      return await db.transaction(async (tx) => {
        await tx.exec('set local role service_role');
        return (await tx.query('select public.kelios_license_backend($1,$2::jsonb) as result', [operation, JSON.stringify(args)])).rows[0].result;
      });
    } };
}
async function device() {
  const keys = await crypto.subtle.generateKey('Ed25519', true, ['sign', 'verify']);
  return { privateKey: keys.privateKey, publicKey: base64url(new Uint8Array(await crypto.subtle.exportKey('raw', keys.publicKey))) };
}
async function call(handler, route, body) {
  const response = await handler(new Request(`https://test.invalid/functions/v1/kelios-license/v1/${route}`, {
    method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body),
  }));
  assert.equal(response.headers.get('cache-control'), 'no-store');
  return { status: response.status, body: await response.json() };
}
async function signedRequest(handler, operation, dev, payload, requestId = crypto.randomUUID()) {
  const body = { protocol_version: 1, request_id: requestId, device_public_key: dev.publicKey, ...payload };
  const payload_hash = await payloadHash(operation, body);
  const challenge = await call(handler, 'challenges', { protocol_version: 1, operation, request_id: requestId, device_public_key: dev.publicKey, payload_hash });
  assert.equal(challenge.status, 201);
  return { ...body, challenge_id: challenge.body.challenge_id,
    signature: base64url(new Uint8Array(await crypto.subtle.sign('Ed25519', dev.privateKey,
      proofMessage(operation, challenge.body, dev.publicKey, requestId, payload_hash)))) };
}
async function fixtureLicense(db, kind = 'monthly', status = 'active', expires = 'now()+interval \'1 month\'') {
  const raw = generateLicenseKey();
  const key_hash = await digest(raw);
  const expiry = kind === 'lifetime' ? 'null' : expires;
  const row = (await db.query(`insert into licensing.licenses(key_hash,key_suffix,kind,plan_version,status,expires_at)
    values($1,$2,$3,1,$4,${expiry}) returning id`, [key_hash, raw.slice(-8), kind, status])).rows[0];
  return { raw, id: row.id };
}
function claims(receipt) { return JSON.parse(new TextDecoder().decode(decode64(receipt.split('.')[1]))); }

test('optional contact email preserves key-only activation and is never an ownership claim', async () => {
  const db = await database();
  try {
    const signer = await signerFromSeed(base64url(crypto.getRandomValues(new Uint8Array(32))));
    const handler = licensingHandler(backend(db,signer));
    const license = await fixtureLicense(db);
    const first = await device(), second = await device();
    const original = {license_key:license.raw,device_name:'Contact test',contact_email:'person+kelios@example.com'};
    const request = await signedRequest(handler,'activate',first,original);
    const response = await call(handler,'activate',request);
    assert.equal(response.status,200);
    assert.equal(response.body.contact_email,original.contact_email);
    assert.equal(Object.hasOwn(claims(response.body.receipt),'contact_email'),false);
    assert.equal((await db.query('select status from licensing.licenses where id=$1',[license.id])).rows[0].status,'active');
    const tampered = await signedRequest(handler,'activate',first,original);
    tampered.contact_email='attacker@example.com';
    assert.equal((await call(handler,'activate',tampered)).status,401);
    for (const contact_email of ['', 'not-email', 'a@.', 'a\n@example.com', null, 'a'.repeat(255)+'@example.com']) {
      const invalid = await signedRequest(handler,'activate',first,{...original,contact_email});
      assert.equal((await call(handler,'activate',invalid)).status,400);
    }
    const legacy = await signedRequest(handler,'activate',second,{license_key:license.raw,device_name:'Legacy test'});
    const oldClient = await call(handler,'activate',legacy);
    assert.equal(oldClient.status,200);
    assert.equal(oldClient.body.contact_email,null);
    const refresh = await signedRequest(handler,'refresh',first,{activation_id:claims(response.body.receipt).activation_id});
    assert.equal((await call(handler,'refresh',refresh)).body.contact_email,original.contact_email);
    const retry = await signedRequest(handler,'activate',first,{...original,contact_email:'different@example.com'});
    assert.equal((await call(handler,'activate',retry)).body.contact_email,original.contact_email);
    for (const role of ['anon','authenticated']) {
      await db.exec(`set role ${role}`);
      await assert.rejects(db.query('select contact_email from licensing.activations'),/permission denied/);
      await assert.rejects(db.query("select licensing.device_backend('rate','{}')"),/permission denied/);
      await db.exec('reset role');
    }
  } finally { await db.close(); }
});

test('OpenAPI is valid and no customer operation accepts plan/expiry/entitlements', async () => {
  const spec = await SwaggerParser.validate(new URL('../../docs/licensing.openapi.yaml',import.meta.url).pathname.slice(process.platform==='win32'?1:0));
  assert.equal(spec.openapi, '3.1.0');
  await SwaggerParser.validate(new URL('../../docs/licensing-admin.openapi.yaml',import.meta.url).pathname.slice(process.platform==='win32'?1:0));
  for (const name of ['ActivationRequest','DeviceRequest','ChallengeRequest']) {
    assert.equal(spec.components.schemas[name].additionalProperties, false);
    for (const field of ['kind','plan','expires_at','entitlements','device_limit']) assert(!spec.components.schemas[name].properties[field]);
  }
});

test('private tables and privileged RPCs deny anonymous/authenticated access', async () => {
  const db = await database();
  try {
    for (const role of ['anon','authenticated']) {
      await db.exec(`set role ${role}`);
      await assert.rejects(db.query('select * from licensing.licenses'), /permission denied/);
      await assert.rejects(db.query('select public.kelios_license_backend($1,$2)', ['rate','{}']), /permission denied/);
      await assert.rejects(db.query('select public.kelios_license_signer()'), /permission denied/);
      await db.exec('reset role');
    }
    const rls = (await db.query(`select count(*)::int as count from pg_tables where schemaname='licensing' and rowsecurity`)).rows[0].count;
    assert.equal(rls, 10);
    await assert.rejects(db.exec(`update licensing.plans set public_offer=true where kind='lifetime'`), /check constraint/);
    const term = await fixtureLicense(db);
    await assert.rejects(db.query('update licensing.licenses set expires_at=null where id=$1', [term.id]), /check constraint/);
    await db.exec('set role service_role');
    const limited = await db.query(`select public.kelios_license_backend('rate','{"bucket":"test","limit":1}') as data`);
    assert.equal(limited.rows[0].data.allowed, true);
    await db.exec('reset role');
  } finally { await db.close(); }
});

test('proof-bound activation, two seats, replay, expiry, deactivation and lifetime', async () => {
  const db = await database();
  const signer = await signerFromSeed(base64url(crypto.getRandomValues(new Uint8Array(32))));
  const handler = licensingHandler(backend(db, signer));
  try {
    const license = await fixtureLicense(db); const a = await device(), b = await device(), c = await device();
    const request = await signedRequest(handler, 'activate', a, { license_key: license.raw, device_name: 'Test device' });
    const activated = await call(handler, 'activate', request);
    assert.equal(activated.status, 200, JSON.stringify(activated.body));
    const value = claims(activated.body.receipt);
    assert.equal(value.exp - value.iat, 259200); assert.equal(value.refresh_after - value.iat, 86400);
    assert.equal(value.device_public_key, a.publicKey); assert.deepEqual(value.entitlements, []);
    const publicJwk = await verificationKey(signer);
    assert.equal(signer.extractable,false);
    await assert.rejects(crypto.subtle.exportKey('jwk',signer));
    assert(!('d' in publicJwk));
    const verification = await crypto.subtle.importKey('jwk', publicJwk, 'Ed25519', false, ['verify']);
    const parts = activated.body.receipt.split('.');
    assert(await crypto.subtle.verify('Ed25519',verification,decode64(parts[2]),encoder.encode(`${parts[0]}.${parts[1]}`)));
    const replay = await call(handler, 'activate', request);
    assert.equal(replay.body.receipt, activated.body.receipt);
    assert.equal((await db.query('select count(*)::int n from licensing.activations')).rows[0].n, 1);
    const seat2 = await call(handler, 'activate', await signedRequest(handler,'activate',b,{license_key:license.raw,device_name:'Second'}));
    assert.equal(seat2.status,200);
    const seat3 = await call(handler, 'activate', await signedRequest(handler,'activate',c,{license_key:license.raw,device_name:'Third'}));
    assert.equal(seat3.body.code,'device_limit_reached');
    const tampered = {...request, device_name:'Different'};
    assert.equal((await call(handler,'activate',tampered)).body.code,'proof_invalid');
    const stolen = {...request, device_public_key:b.publicKey};
    assert.equal((await call(handler,'activate',stolen)).body.code,'proof_invalid');
    const badSignature = {...request, signature:'A'.repeat(86)};
    assert.equal((await call(handler,'activate',badSignature)).body.code,'proof_invalid');
    const injected = {...request, kind:'lifetime'};
    assert.equal((await call(handler,'activate',injected)).body.code,'invalid_request');
    const refreshed = await call(handler,'refresh',await signedRequest(handler,'refresh',a,{activation_id:value.activation_id}));
    assert.equal(refreshed.status,200);
    const release = await signedRequest(handler,'deactivate',a,{activation_id:value.activation_id});
    assert.equal((await call(handler,'deactivate',release)).body.deactivated,true);
    assert.equal((await call(handler,'deactivate',release)).body.deactivated,true);
    assert.equal((await call(handler,'activate',request)).body.code,'activation_revoked');
    assert.equal((await call(handler,'activate',await signedRequest(handler,'activate',c,{license_key:license.raw,device_name:'Third'}))).status,200);
    await db.query('update licensing.licenses set status=$1 where id=$2',['revoked',license.id]);
    assert.equal((await call(handler,'activate',await signedRequest(handler,'activate',b,{license_key:license.raw,device_name:'Second'}))).body.code,'license_revoked');
    const lifetime = await fixtureLicense(db,'lifetime'); const d = await device();
    const lifetimeReply = await call(handler,'activate',await signedRequest(handler,'activate',d,{license_key:lifetime.raw,device_name:'Supporter'}));
    assert.equal(claims(lifetimeReply.body.receipt).license_expires_at,null);
    assert.equal(claims(lifetimeReply.body.receipt).exp - claims(lifetimeReply.body.receipt).iat,259200);
  } finally { await db.close(); }
});

test('commercial expiry caps offline receipts; expired challenges and atomic rate limits reject safely', async () => {
  const db = await database();
  const signer = await signerFromSeed(base64url(crypto.getRandomValues(new Uint8Array(32))));
  const handler = licensingHandler(backend(db,signer));
  try {
    const license = await fixtureLicense(db,'yearly','active',"now()+interval '5 minutes'");
    const dev = await device();
    const request = await signedRequest(handler,'activate',dev,{license_key:license.raw,device_name:'Expiry test'});
    const activated = await call(handler,'activate',request);
    assert.equal(activated.status,200);
    const value = claims(activated.body.receipt);
    assert.equal(value.exp,value.license_expires_at); assert.equal(value.refresh_after,value.exp);
    await db.query("update licensing.licenses set expires_at=clock_timestamp()-interval '1 minute',created_at=clock_timestamp()-interval '1 day' where id=$1",[license.id]);
    assert.equal((await call(handler,'refresh',await signedRequest(handler,'refresh',dev,{activation_id:value.activation_id}))).body.code,'license_expired');
    const expired = await signedRequest(handler,'activate',dev,{license_key:license.raw,device_name:'Expiry test'});
    await db.query("update licensing.challenges set expires_at=clock_timestamp()-interval '1 minute' where id=$1",[expired.challenge_id]);
    assert.equal((await call(handler,'activate',expired)).body.code,'challenge_expired');
    const rate = backend(db,signer);
    assert.equal((await rate.rpc('rate',{bucket:'test-bucket',limit:1})).allowed,true);
    assert.equal((await rate.rpc('rate',{bucket:'test-bucket',limit:1})).allowed,false);
  } finally { await db.close(); }
});

test('mixed-case request UUIDs retain proof binding and idempotency', async () => {
  const db = await database();
  const signer = await signerFromSeed(base64url(crypto.getRandomValues(new Uint8Array(32))));
  const handler = licensingHandler(backend(db,signer));
  try {
    const license = await fixtureLicense(db); const dev = await device();
    const request = await signedRequest(handler,'activate',dev,{license_key:license.raw,device_name:'UUID casing'},crypto.randomUUID().toUpperCase());
    const first = await call(handler,'activate',request);
    assert.equal(first.status,200);
    assert.deepEqual(await call(handler,'activate',request),first);
  } finally { await db.close(); }
});

test('malformed bodies, missing dependencies and unsigned requests never grant access', async () => {
  const handler = licensingHandler({issuer:'https://test.invalid',rpc:async()=>{throw new Error('private-secret-must-not-leak');},signer:async()=>{throw new Error('secret');}});
  const invalid = await call(handler,'activate',{protocol_version:1});
  assert.equal(invalid.status,400);
  const oversized = await call(handler,'activate',{junk:'x'.repeat(9000)});
  assert.equal(oversized.status,400);
  const keys = await handler(new Request('https://test.invalid/functions/v1/kelios-license/v1/keys'));
  assert.equal(keys.status,503); assert(!(await keys.text()).includes('private-secret'));
});

test('admin password-session/grants, issuance retries, renewal, revocation and key rotation', async () => {
  const db=await database(); const owner=crypto.randomUUID(); const session=crypto.randomUUID();
  const outsider=crypto.randomUUID();
  await db.query('insert into auth.users(id) values($1),($2)',[owner,outsider]);
  await db.query('insert into auth.sessions(id,user_id) values($1,$2)',[session,owner]);
  await db.query('insert into licensing.admins(user_id) values($1)',[owner]);
  let jwt={sub:outsider,role:'authenticated',aal:'aal1',session_id:session};
  const rpc=async (operation,args)=>db.transaction(async tx=>{
    await tx.query("select set_config('request.jwt.claims',$1,true)",[JSON.stringify(jwt)]);
    await tx.exec('set local role authenticated');
    return (await tx.query('select public.kelios_license_admin($1,$2::jsonb) as result',[operation,JSON.stringify(args)])).rows[0].result;
  });
  const handler=adminHandler({authorize:async()=>true,rpc:async(_,op,args)=>rpc(op,args)});
  const invoke=async b=>{
    const r=await handler(new Request('https://test.invalid/functions/v1/kelios-license-admin/v1/operations',{
      method:'POST',headers:{authorization:'Bearer '+'a'.repeat(30),'content-type':'application/json'},body:JSON.stringify(b)}));
    assert.equal(r.headers.get('cache-control'),'no-store');return {status:r.status,body:await r.json()};
  };
  try {
    assert.equal((await invoke({operation:'list'})).body.code,'admin_required');
    jwt.sub=outsider;
    assert.equal((await invoke({operation:'list'})).body.code,'admin_required');
    jwt.sub=owner;
    assert.equal((await invoke({operation:'list'})).status,200);
    const grant={operation:'create',request_id:crypto.randomUUID(),kind:'monthly',expires_at:new Date(Date.now()+86400000).toISOString(),customer_ref:'Synthetic owner test'};
    const issued=await invoke(grant); assert.equal(issued.status,200); assert.match(issued.body.license_key,/^KEL-[A-F0-9]{48}$/);
    const row=(await db.query('select * from licensing.licenses where id=$1',[issued.body.id])).rows[0];
    assert.equal(row.key_hash,await digest(issued.body.license_key));assert.deepEqual([...row.entitlements].sort(),['advanced_camera','advanced_cursor','ai_editing','high_export','smart_zoom','source_export']);
    const retry=await invoke(grant);assert.equal(retry.status,409);assert.equal(retry.body.code,'key_already_issued');assert(!retry.body.license_key);
    assert.equal((await invoke({...grant,customer_ref:'Changed'})).body.code,'idempotency_conflict');
    assert.equal((await invoke({...grant,request_id:crypto.randomUUID(),entitlements:['anything']})).status,400);
    const lifetime={...grant,request_id:crypto.randomUUID(),kind:'lifetime',expires_at:null};
    assert.equal((await invoke(lifetime)).body.code,'lifetime_forbidden');
    await db.query('update licensing.admins set can_issue_lifetime=true where user_id=$1',[owner]);
    assert.equal((await invoke(lifetime)).status,200);
    const renew={operation:'renew',request_id:crypto.randomUUID(),id:row.id,expires_at:new Date(Date.now()+172800000).toISOString()};
    assert.equal((await invoke(renew)).status,200);assert.equal((await invoke(renew)).body.duplicate,true);
    const customerSigner=await signerFromSeed(base64url(crypto.getRandomValues(new Uint8Array(32))));
    const customerHandler=licensingHandler(backend(db,customerSigner));const installation=await device();
    const firstActivation=await call(customerHandler,'activate',await signedRequest(customerHandler,'activate',installation,{license_key:issued.body.license_key,device_name:'Rotation test'}));
    assert.equal(firstActivation.status,200);const activationId=claims(firstActivation.body.receipt).activation_id;
    const rotated=await invoke({operation:'rotate',request_id:crypto.randomUUID(),id:row.id,revoke_devices:true});
    assert.equal(rotated.status,200);assert.notEqual(rotated.body.license_key,issued.body.license_key);
    assert.equal((await invoke({operation:'detail',id:row.id})).body.devices.length,1);
    assert.equal((await call(customerHandler,'refresh',await signedRequest(customerHandler,'refresh',installation,{activation_id:activationId}))).body.code,'activation_revoked');
    assert.equal((await call(customerHandler,'activate',await signedRequest(customerHandler,'activate',installation,{license_key:issued.body.license_key,device_name:'Rotation test'}))).body.code,'invalid_license');
    assert.equal((await call(customerHandler,'activate',await signedRequest(customerHandler,'activate',installation,{license_key:rotated.body.license_key,device_name:'Rotation test'}))).status,200);
    assert.equal((await invoke({operation:'revoke_device',request_id:crypto.randomUUID(),id:activationId})).status,200);
    assert.equal((await call(customerHandler,'activate',await signedRequest(customerHandler,'activate',installation,{license_key:rotated.body.license_key,device_name:'Rotation test'}))).body.code,'activation_revoked');
    assert.equal((await invoke({operation:'revoke',request_id:crypto.randomUUID(),id:row.id})).status,200);
    assert.equal((await db.query('select status from licensing.licenses where id=$1',[row.id])).rows[0].status,'revoked');
    assert.equal((await db.query("select count(*)::int as n from licensing.audit_events where actor_user_id=$1 and action='admin_create'",[owner])).rows[0].n,2);
    await db.query('delete from auth.sessions where id=$1',[session]);
    assert.equal((await invoke({operation:'list'})).body.code,'admin_required');
  } finally {await db.close();}
});

test('device restore is authorized, audited, retry-safe and requires fresh bounded activation', async()=>{
  const db=await database();const owner=crypto.randomUUID(),session=crypto.randomUUID();
  let jwt={sub:owner,role:'authenticated',session_id:session};
  await db.query('insert into auth.users(id) values($1)',[owner]);
  await db.query('insert into auth.sessions(id,user_id) values($1,$2)',[session,owner]);
  await db.query('insert into licensing.admins(user_id) values($1)',[owner]);
  const handler=adminHandler({authorize:async()=>true,rpc:async(_,operation,args)=>db.transaction(async tx=>{
    await tx.query("select set_config('request.jwt.claims',$1,true)",[JSON.stringify(jwt)]);
    await tx.exec('set local role authenticated');
    return (await tx.query('select public.kelios_license_admin($1,$2::jsonb) as result',[operation,JSON.stringify(args)])).rows[0].result;
  })});
  const invoke=async(body)=>{
    const response=await handler(new Request('https://test.invalid/functions/v1/kelios-license-admin/v1/operations',{
      method:'POST',headers:{authorization:'Bearer '+'a'.repeat(30),'content-type':'application/json'},body:JSON.stringify(body)}));
    return {status:response.status,body:await response.json()};
  };
  const change=(operation,id,request_id=crypto.randomUUID())=>invoke({operation,id,request_id});
  try{
    const license=await fixtureLicense(db);
    const customer=licensingHandler(backend(db,await signerFromSeed(base64url(crypto.getRandomValues(new Uint8Array(32))))));
    const dev=await device();
    const activate=async(d)=>call(customer,'activate',await signedRequest(customer,'activate',d,{license_key:license.raw,device_name:'Restore fixture'}));
    const activated=await activate(dev);assert.equal(activated.status,200);
    const id=claims(activated.body.receipt).activation_id;
    const status=async()=>(await db.query('select status from licensing.activations where id=$1',[id])).rows[0].status;
    assert.equal((await change('restore_device',id)).body.code,'device_not_revoked');
    const revoked=crypto.randomUUID();assert.equal((await change('revoke_device',id,revoked)).status,200);
    assert.equal((await change('restore_device',id,revoked)).body.code,'idempotency_conflict');
    await db.query('update licensing.admins set active=false where user_id=$1',[owner]);
    assert.equal((await change('restore_device',id)).body.code,'admin_required');
    await db.query('update licensing.admins set active=true where user_id=$1',[owner]);
    const restoration={operation:'restore_device',id,request_id:crypto.randomUUID()};
    assert.equal((await invoke(restoration)).status,200);assert.equal(await status(),'deactivated');
    assert.equal((await invoke(restoration)).body.duplicate,true);
    assert.equal((await db.query("select count(*)::int as n from licensing.audit_events where activation_id=$1 and action='admin_restore_device'",[id])).rows[0].n,1);
    assert.equal((await call(customer,'refresh',await signedRequest(customer,'refresh',dev,{activation_id:id}))).body.code,'activation_revoked');
    const second=await device(),third=await device();
    assert.equal((await activate(second)).status,200);assert.equal((await activate(third)).status,200);
    assert.equal((await activate(dev)).body.code,'device_limit_reached');
    const seat=(await db.query("select id from licensing.activations where license_id=$1 and status='active' limit 1",[license.id])).rows[0].id;
    assert.equal((await change('revoke_device',seat)).status,200);
    assert.equal((await activate(dev)).status,200);assert.equal(await status(),'active');
    assert.equal((await change('revoke_device',id)).status,200);
    assert.equal((await invoke(restoration)).body.duplicate,true);assert.equal(await status(),'revoked');
    await db.query("update licensing.licenses set status='revoked' where id=$1",[license.id]);
    assert.equal((await change('restore_device',id)).body.code,'license_unavailable');assert.equal(await status(),'revoked');
    await db.query("update licensing.licenses set status='active',created_at=now()-interval '2 days',expires_at=now()-interval '1 day' where id=$1",[license.id]);
    assert.equal((await change('restore_device',id)).body.code,'license_unavailable');
    assert.equal((await change('restore_device',crypto.randomUUID())).status,404);
    assert.equal((await invoke({...restoration,request_id:crypto.randomUUID(),status:'active'})).status,400);
    await db.query('delete from auth.sessions where id=$1',[session]);
    assert.equal((await change('restore_device',id)).body.code,'admin_required');
  }finally{await db.close();}
});

test('admin origin, authentication and malformed body failures never disclose secrets', async()=>{
  const handler=adminHandler({authorize:async()=>false,rpc:async()=>{throw Error('private secret');}});
  const url='https://test.invalid/functions/v1/kelios-license-admin/v1/operations';
  assert.equal((await handler(new Request(url,{method:'POST'}))).status,401);
  const foreign=await handler(new Request(url,{method:'OPTIONS',headers:{origin:'https://evil.invalid'}}));
  assert.equal(foreign.status,403);assert.equal(foreign.headers.get('Access-Control-Allow-Origin'),null);
  const local=await handler(new Request(url,{method:'OPTIONS',headers:{origin:'http://localhost:3000'}}));
  assert.equal(local.status,204);assert.equal(local.headers.get('Access-Control-Allow-Origin'),'http://localhost:3000');
});

test('UTC duration arithmetic clamps month/leap dates and rejects invalid quantities', async()=>{
  const db=await database();
  try{
    await db.exec("set time zone 'America/New_York'");
    for(const [base,unit,count,end] of [
      ['2025-01-31T12:00:00Z','months',1,'2025-02-28T12:00:00Z'],
      ['2024-01-31T12:00:00Z','months',1,'2024-02-29T12:00:00Z'],
      ['2024-02-29T12:00:00Z','years',1,'2025-02-28T12:00:00Z'],
      ['2025-01-31T12:00:00Z','months',2,'2025-03-31T12:00:00Z'],
      ['2024-03-10T06:30:00Z','days',1,'2024-03-11T06:30:00Z'],
    ]){
      const row=(await db.query('select licensing.duration_expiry($1::timestamptz,$2,$3)=$4::timestamptz as correct',[base,unit,count,end])).rows[0];
      assert.equal(row.correct,true,`${base} ${count} ${unit}`);
    }
    for(const [unit,count] of [['days',0],['years',-1],['invalid',1]])
      assert.equal((await db.query('select licensing.duration_expiry(now(),$1,$2) as result',[unit,count])).rows[0].result,null);
  } finally{await db.close();}
});

test('duration grants and extensions use database time, remain idempotent, and support days',async()=>{
  const db=await database();const owner=crypto.randomUUID(),session=crypto.randomUUID();
  await db.query('insert into auth.users(id) values($1)',[owner]);
  await db.query('insert into auth.sessions(id,user_id) values($1,$2)',[session,owner]);
  await db.query('insert into licensing.admins(user_id,can_issue_lifetime) values($1,true)',[owner]);
  const handler=adminHandler({authorize:async()=>true,rpc:async(_,op,args)=>db.transaction(async tx=>{
    await tx.query("select set_config('request.jwt.claims',$1,true)",[JSON.stringify({sub:owner,role:'authenticated',session_id:session})]);
    await tx.exec('set local role authenticated');
    return(await tx.query('select public.kelios_license_admin($1,$2::jsonb) as result',[op,JSON.stringify(args)])).rows[0].result;
  })});
  const invoke=async body=>{
    const r=await handler(new Request('https://test.invalid/functions/v1/kelios-license-admin/v1/operations',{
      method:'POST',headers:{authorization:'Bearer '+'a'.repeat(30),'content-type':'application/json'},body:JSON.stringify(body)}));
    return{status:r.status,body:await r.json()};
  };
  try{
    for(const [kind,unit]of[['daily','days'],['monthly','months'],['yearly','years']]){
      const grant={operation:'create',request_id:crypto.randomUUID(),kind,customer_ref:'Duration test',duration_unit:unit,duration_count:2};
      const created=await invoke(grant);assert.equal(created.status,200);
      const id=created.body.id;
      const row=(await db.query('select *,expires_at>clock_timestamp() as future from licensing.licenses where id=$1',[id])).rows[0];
      assert.equal(row.kind,kind);assert.equal(row.future,true);
      const original=row.expires_at;
      assert.equal((await invoke(grant)).body.code,'key_already_issued');
      assert.equal((await invoke({...grant,duration_count:3})).body.code,'idempotency_conflict');
      const renew={operation:'renew',request_id:crypto.randomUUID(),id,duration_unit:unit,duration_count:1};
      assert.equal((await invoke(renew)).status,200);
      assert.equal((await db.query('select expires_at=licensing.duration_expiry($1::timestamptz,$2,1) as correct from licensing.licenses where id=$3',[original,unit,id])).rows[0].correct,true);
      assert.equal((await invoke(renew)).body.duplicate,true);
      const before=(await db.query('select expires_at from licensing.licenses where id=$1',[id])).rows[0].expires_at;
      assert.equal((await invoke(renew)).body.duplicate,true);
      assert.equal((await db.query('select expires_at from licensing.licenses where id=$1',[id])).rows[0].expires_at.toISOString(),before.toISOString());
      await db.query("update licensing.licenses set created_at=now()-interval '2 days',expires_at=now()-interval '1 day' where id=$1",[id]);
      assert.equal((await invoke({...renew,request_id:crypto.randomUUID()})).status,200);
      assert.equal((await db.query('select expires_at>now() as future from licensing.licenses where id=$1',[id])).rows[0].future,true);
    }
    for(const fields of [{duration_count:0},{duration_count:1.5},{duration_count:'2'},{duration_count:2147483648},{duration_unit:'years'},{expires_at:new Date(Date.now()+86400000).toISOString()}]){
      assert.equal((await invoke({operation:'create',request_id:crypto.randomUUID(),kind:'daily',customer_ref:null,duration_unit:'days',duration_count:1,...fields})).status,400);
    }
    assert.equal((await invoke({operation:'create',request_id:crypto.randomUUID(),kind:'lifetime',customer_ref:null,expires_at:null,duration_unit:'days',duration_count:1})).status,400);
  }finally{await db.close();}
});
