import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { database } from './database.mjs';
const migration = await readFile(new URL('../migrations/20261013101519_licensing_pro_entitlements.sql', import.meta.url), 'utf8');
const pro = ['advanced_camera','advanced_cursor','ai_editing','high_export','smart_zoom','source_export'];
test('approved grants preserve keys, expiry, device slots and revoked history', async () => {
  const db = await database({skipPro:true});
  try {
    await db.exec(`insert into licensing.licenses(id,key_hash,key_suffix,kind,plan_version,entitlement_revision,expires_at)
      values ('11111111-1111-4111-8111-111111111111',repeat('a',64),'AAAA1111','monthly',1,6,clock_timestamp()+interval '1 month');
      insert into licensing.licenses(id,key_hash,key_suffix,kind,plan_version,status,expires_at)
      values ('22222222-2222-4222-8222-222222222222',repeat('b',64),'BBBB2222','lifetime',1,'revoked',null);
      insert into licensing.licenses(id,key_hash,key_suffix,kind,plan_version,created_at,expires_at)
      values ('33333333-3333-4333-8333-333333333333',repeat('c',64),'CCCC3333','yearly',1,clock_timestamp()-interval '2 years',clock_timestamp()-interval '1 year');`);
    const before = (await db.query('select id,key_hash,key_suffix,status,expires_at,device_limit from licensing.licenses order by id')).rows;
    await db.exec(migration);
    assert.deepEqual((await db.query('select id,key_hash,key_suffix,status,expires_at,device_limit from licensing.licenses order by id')).rows, before);
    const grants = (await db.query('select entitlements,entitlement_revision from licensing.licenses order by id')).rows;
    assert.deepEqual(grants[0].entitlements, pro); assert.equal(grants[0].entitlement_revision, 7);
    assert.deepEqual(grants[1].entitlements, []); assert.deepEqual(grants[2].entitlements, []);
    assert.equal((await db.query("select count(*)::int as count from licensing.audit_events where action='pro_entitlements_granted'")).rows[0].count, 1);
    assert((await db.query('select entitlements from licensing.plans')).rows.every(plan => plan.entitlements.length === 6));
    await db.exec("update licensing.licenses set expires_at=clock_timestamp()+interval '1 year' where id='33333333-3333-4333-8333-333333333333'");
    assert.deepEqual((await db.query("select entitlements from licensing.licenses where id='33333333-3333-4333-8333-333333333333'")).rows[0].entitlements, pro);
    await db.exec('set role anon');
    await assert.rejects(db.query('select * from licensing.plans'), /permission denied/);
  } finally { await db.close(); }
});
