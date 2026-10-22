import test from 'node:test';
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {database} from './database.mjs';

test('licensing retirement is idempotent and preserves feedback, auth and unrelated secrets', async () => {
  const db=await database();
  try {
    const user='11111111-1111-4111-8111-111111111111';
    await db.query('insert into auth.users(id) values($1)',[user]);
    await db.exec("insert into vault.secrets(name,secret) values('kelios-license-signing-v1','synthetic-retired'),('kelios-feedback-discord-v1','synthetic-preserved'),('unrelated','synthetic-preserved')");
    await db.exec(await readFile(new URL('../migrations/20261022054835_remove_licensing.sql',import.meta.url),'utf8'));
    assert.equal((await db.query("select 1 from pg_namespace where nspname='licensing'")).rows.length,0);
    assert.equal((await db.query("select 1 from pg_proc p join pg_namespace n on n.oid=p.pronamespace where n.nspname='public' and p.proname like 'kelios_license_%'")).rows.length,0);
    assert.deepEqual((await db.query('select name from vault.secrets order by name')).rows.map(r=>r.name),['kelios-feedback-discord-v1','unrelated']);
    assert.equal((await db.query('select id from auth.users')).rows[0].id,user);
    assert.equal((await db.query("select count(*)::int as count from information_schema.tables where table_schema='app_feedback'")).rows[0].count,2);
  } finally { await db.close(); }
});
