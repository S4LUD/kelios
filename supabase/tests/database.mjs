import { readFile, readdir } from 'node:fs/promises';
import { PGlite } from '@electric-sql/pglite';
import { pgcrypto } from '@electric-sql/pglite/contrib/pgcrypto';

const migrationDir = new URL('../migrations/', import.meta.url);
const migration = (await Promise.all((await readdir(migrationDir)).filter(name => name.endsWith('.sql')).sort()
  .map(name => readFile(new URL(name, migrationDir), 'utf8')))).join('\n');
export async function database({skipPro = false} = {}) {
  const db = new PGlite({ extensions: { pgcrypto } });
  await db.exec(`create schema auth; create table auth.users(id uuid primary key);
    create role anon; create role authenticated; create role service_role bypassrls;
    create function auth.uid() returns uuid language sql as $$ select (nullif(current_setting('request.jwt.claims',true),'')::jsonb->>'sub')::uuid $$;
    create table auth.sessions(id uuid primary key,user_id uuid references auth.users(id),not_after timestamptz);
    create schema extensions; create extension pgcrypto schema extensions;
    create schema vault; create table vault.secrets(id uuid primary key default gen_random_uuid(),secret text,name text unique);
    create function vault.create_secret(secret text,name text,description text) returns uuid language sql as
      'insert into vault.secrets(secret,name) values(secret,name) returning id';
    create view vault.decrypted_secrets as select id,name,secret as decrypted_secret from vault.secrets;`);
  const selected = skipPro
    ? (await Promise.all((await readdir(migrationDir)).filter(name => name.endsWith('.sql') && !name.endsWith('_licensing_pro_entitlements.sql')).sort().map(name => readFile(new URL(name, migrationDir), 'utf8')))).join('\n')
    : migration;
  await db.exec(selected);
  return db;
}
