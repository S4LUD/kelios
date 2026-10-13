-- Isolated licensing storage. No anon/authenticated table or RPC grants.
create schema licensing;
revoke all on schema licensing from public, anon, authenticated;
alter default privileges in schema licensing revoke execute on functions from public;

create table licensing.plans (
  kind text primary key check (kind in ('monthly','yearly','lifetime')),
  version integer not null default 1 check (version > 0),
  public_offer boolean not null,
  entitlements text[] not null default '{}',
  check (kind <> 'lifetime' or public_offer = false)
);
-- Feature gates have not been approved. Do not silently seed paid capabilities.
insert into licensing.plans(kind,public_offer) values ('monthly',true),('yearly',true),('lifetime',false);
create table licensing.admins (
  user_id uuid primary key references auth.users(id),
  can_issue_lifetime boolean not null default false,
  active boolean not null default true
);
create table licensing.licenses (
  id uuid primary key default gen_random_uuid(),
  key_hash text not null unique check (key_hash ~ '^[a-f0-9]{64}$'),
  key_suffix text not null check (key_suffix ~ '^[A-F0-9]{8}$'),
  kind text not null references licensing.plans(kind),
  plan_version integer not null check (plan_version > 0),
  entitlements text[] not null default '{}',
  entitlement_revision integer not null default 1 check (entitlement_revision > 0),
  status text not null default 'active' check (status in ('active','suspended','revoked')),
  expires_at timestamptz,
  device_limit smallint not null default 2 check (device_limit = 2),
  customer_ref text check (length(customer_ref) <= 256),
  created_at timestamptz not null default clock_timestamp(),
  updated_at timestamptz not null default clock_timestamp(),
  check ((kind = 'lifetime' and expires_at is null) or (kind <> 'lifetime' and expires_at > created_at))
);
create index licenses_expiry_idx on licensing.licenses(expires_at) where status = 'active' and expires_at is not null;
create table licensing.activations (
  id uuid primary key default gen_random_uuid(),
  license_id uuid not null references licensing.licenses(id),
  device_public_key text not null check (device_public_key ~ '^[A-Za-z0-9_-]{43}$'),
  device_name text not null check (length(device_name) between 1 and 80),
  status text not null default 'active' check (status in ('active','deactivated','revoked')),
  activated_at timestamptz not null default clock_timestamp(),
  last_seen_at timestamptz not null default clock_timestamp(),
  unique(license_id,device_public_key)
);
create index activations_active_seats_idx on licensing.activations(license_id) where status = 'active';
create table licensing.challenges (
  id uuid primary key default gen_random_uuid(),
  nonce text not null check (nonce ~ '^[A-Za-z0-9_-]{43}$'),
  operation text not null check (operation in ('activate','refresh','deactivate')),
  device_public_key text not null check (device_public_key ~ '^[A-Za-z0-9_-]{43}$'),
  request_id uuid not null,
  payload_hash text not null check (payload_hash ~ '^[a-f0-9]{64}$'),
  expires_at timestamptz not null default (clock_timestamp() + interval '2 minutes'),
  consumed_at timestamptz
);
create index challenges_expiry_idx on licensing.challenges(expires_at);
create table licensing.request_dedup (
  operation text not null,
  device_public_key text not null,
  request_id uuid not null,
  payload_hash text not null,
  outcome jsonb not null,
  created_at timestamptz not null default clock_timestamp(),
  primary key(operation,device_public_key,request_id)
);
create index request_dedup_created_idx on licensing.request_dedup(created_at);
create table licensing.audit_events (
  id uuid primary key default gen_random_uuid(),
  license_id uuid references licensing.licenses(id),
  activation_id uuid references licensing.activations(id),
  action text not null,
  request_id uuid,
  created_at timestamptz not null default clock_timestamp()
);
create index audit_license_idx on licensing.audit_events(license_id,created_at);
create index audit_activation_idx on licensing.audit_events(activation_id);
create table licensing.rate_limits (
  bucket text primary key check (length(bucket) between 1 and 96),
  window_at timestamptz not null,
  hits integer not null check (hits > 0)
);
create index rate_limits_window_idx on licensing.rate_limits(window_at);
create table licensing.signing_keys (
  kid text primary key,
  vault_id uuid not null unique
);
do $$ declare secret_id uuid; begin
  secret_id := vault.create_secret(encode(extensions.gen_random_bytes(32),'base64'),
    'kelios-license-signing-v1','Kelios licensing Ed25519 seed; backend only');
  insert into licensing.signing_keys values ('kelios-licensing-v1',secret_id);
end $$;

do $$ declare tbl text; begin
  foreach tbl in array array['plans','admins','licenses','activations','challenges','request_dedup','audit_events','rate_limits','signing_keys'] loop
    execute format('alter table licensing.%I enable row level security',tbl);
    execute format('revoke all on licensing.%I from public, anon, authenticated',tbl);
  end loop;
end $$;
grant usage on schema licensing to service_role;
grant select on licensing.plans,licensing.admins,licensing.signing_keys to service_role;
grant select,insert,update on licensing.licenses,licensing.activations,licensing.challenges,licensing.request_dedup,licensing.rate_limits to service_role;
grant delete on licensing.challenges,licensing.request_dedup,licensing.rate_limits to service_role;
grant select,insert on licensing.audit_events to service_role;

-- These views are not public sales catalogs and never expose full license keys.
create view licensing.license_overview with (security_invoker=true) as
 select l.id,l.key_suffix,l.kind,l.status,l.expires_at,l.created_at,l.customer_ref,
 (select count(*) from licensing.activations a where a.license_id=l.id and a.status='active') as active_devices
 from licensing.licenses l;
grant select on licensing.license_overview to service_role;

-- The sole SECURITY DEFINER bridge reads this product's specific Vault secret.
-- No caller-selected secret ID/name; no public EXECUTE and no authenticated user.
create function public.kelios_license_signer() returns jsonb
language plpgsql security definer set search_path = '' as $$
declare seed text; begin
  if auth.uid() is not null or coalesce(current_setting('request.jwt.claims',true)::jsonb->>'role','') <> 'service_role' then
    raise exception 'backend only' using errcode='42501';
  end if;
  select v.decrypted_secret into seed from vault.decrypted_secrets v
    join licensing.signing_keys k on k.vault_id=v.id where k.kid='kelios-licensing-v1';
  if seed is null then raise exception 'signing configuration unavailable'; end if;
  return jsonb_build_object('seed',seed);
end $$;
revoke all on function public.kelios_license_signer() from public,anon,authenticated;
grant execute on function public.kelios_license_signer() to service_role;

-- Called only by the trusted Edge backend after cryptographic proof validation.
-- Security INVOKER: explicit narrow grants, no anonymous/user elevation.
create function public.kelios_license_backend(p_operation text,p_args jsonb) returns jsonb
language plpgsql security invoker set search_path = '' as $$
declare
  l licensing.licenses%rowtype; a licensing.activations%rowtype; c licensing.challenges%rowtype;
  previous licensing.request_dedup%rowtype; result jsonb; seats bigint;
  epoch bigint; expiry bigint; refresh bigint; hits integer;
  device text := p_args->>'device_public_key';
  v_request_id uuid; hash text := p_args->>'payload_hash';
begin
  if p_operation='rate' then
    insert into licensing.rate_limits(bucket,window_at,hits)
    values(p_args->>'bucket',date_trunc('minute',clock_timestamp()),1)
    on conflict(bucket) do update set
      hits=case when licensing.rate_limits.window_at=excluded.window_at then licensing.rate_limits.hits+1 else 1 end,
      window_at=excluded.window_at returning licensing.rate_limits.hits into hits;
    return jsonb_build_object('allowed',hits <= (p_args->>'limit')::integer);
  end if;
  v_request_id := (p_args->>'request_id')::uuid;
  if p_operation='challenge' then
    delete from licensing.challenges where expires_at < clock_timestamp()-interval '10 minutes';
    delete from licensing.rate_limits where window_at < clock_timestamp()-interval '10 minutes';
    delete from licensing.request_dedup where created_at < clock_timestamp()-interval '7 days';
    insert into licensing.challenges(nonce,operation,device_public_key,request_id,payload_hash)
    values(p_args->>'nonce',p_args->>'operation',device,v_request_id,hash) returning * into c;
    return jsonb_build_object('challenge_id',c.id,'nonce',c.nonce,'expires_at',c.expires_at);
  elsif p_operation='read_challenge' then
    select * into c from licensing.challenges where id=(p_args->>'challenge_id')::uuid;
    if not found or c.expires_at <= clock_timestamp() then return jsonb_build_object('code','challenge_expired'); end if;
    return to_jsonb(c);
  end if;
  if p_operation not in ('activate','refresh','deactivate') then return jsonb_build_object('code','invalid_request'); end if;
  if p_operation='activate' then
    select * into l from licensing.licenses where key_hash=p_args->>'key_hash' for update;
  else
    select * into a from licensing.activations where id=(p_args->>'activation_id')::uuid and device_public_key=device;
    if not found then return jsonb_build_object('code','proof_invalid'); end if;
    select * into l from licensing.licenses where id=a.license_id for update;
  end if;
  if l.id is null then return jsonb_build_object('code','invalid_license'); end if;
  -- Deactivation remains possible after expiry/revocation, so seats can be released.
  if p_operation <> 'deactivate' then
    if l.status <> 'active' then return jsonb_build_object('code','license_revoked'); end if;
    if l.expires_at <= clock_timestamp() then return jsonb_build_object('code','license_expired'); end if;
  end if;
  select * into previous from licensing.request_dedup d where d.operation=p_operation and d.device_public_key=device and d.request_id=v_request_id;
  select * into c from licensing.challenges where id=(p_args->>'challenge_id')::uuid for update;
  if c.id is null or c.expires_at <= clock_timestamp() then return jsonb_build_object('code','challenge_expired'); end if;
  if c.operation <> p_operation or c.device_public_key <> device or c.request_id <> v_request_id or c.payload_hash <> hash then
    return jsonb_build_object('code','proof_invalid');
  end if;
  if previous.request_id is not null then
    if previous.payload_hash <> hash then return jsonb_build_object('code','idempotency_conflict'); end if;
    -- Revoked/deactivated seats cannot resurrect a cached active receipt.
    if p_operation <> 'deactivate' and exists(select 1 from licensing.activations x
      where x.id=(previous.outcome->>'activation_id')::uuid and x.status <> 'active') then
      return jsonb_build_object('code','activation_revoked');
    end if;
    return previous.outcome;
  end if;
  if c.consumed_at is not null then return jsonb_build_object('code','challenge_expired'); end if;
  update licensing.challenges set consumed_at=clock_timestamp() where id=c.id;
  if p_operation='activate' then
    select * into a from licensing.activations where license_id=l.id and device_public_key=device for update;
    if a.status='revoked' then return jsonb_build_object('code','activation_revoked'); end if;
    if a.id is null or a.status <> 'active' then
      select count(*) into seats from licensing.activations where license_id=l.id and status='active';
      if seats >= l.device_limit then return jsonb_build_object('code','device_limit_reached'); end if;
      insert into licensing.activations(license_id,device_public_key,device_name)
      values(l.id,device,p_args->>'device_name') on conflict(license_id,device_public_key) do update
        set status='active',last_seen_at=clock_timestamp(),device_name=excluded.device_name returning * into a;
    end if;
  else
    select * into a from licensing.activations where id=a.id for update;
    if p_operation='refresh' and a.status <> 'active' then return jsonb_build_object('code','activation_revoked'); end if;
  end if;
  if p_operation='deactivate' then
    update licensing.activations set status='deactivated',last_seen_at=clock_timestamp() where id=a.id and status='active';
    result := jsonb_build_object('deactivated',true);
  else
    update licensing.activations set last_seen_at=clock_timestamp() where id=a.id;
    epoch := floor(extract(epoch from clock_timestamp()));
    expiry := least(epoch+259200,coalesce(floor(extract(epoch from l.expires_at))::bigint,epoch+259200));
    refresh := least(epoch+86400,expiry);
    result := jsonb_build_object('version',1,'aud','kelios-windows','license_id',l.id,'activation_id',a.id,
      'device_public_key',device,'kind',l.kind,'plan_version',l.plan_version,'entitlements',to_jsonb(l.entitlements),
      'entitlement_revision',l.entitlement_revision,'iat',epoch,'refresh_after',refresh,'exp',expiry,
      'license_expires_at',case when l.expires_at is null then null else floor(extract(epoch from l.expires_at))::bigint end);
  end if;
  insert into licensing.request_dedup(operation,device_public_key,request_id,payload_hash,outcome) values(p_operation,device,v_request_id,hash,result);
  insert into licensing.audit_events(license_id,activation_id,action,request_id) values(l.id,a.id,p_operation,v_request_id);
  return result;
end $$;
revoke all on function public.kelios_license_backend(text,jsonb) from public,anon,authenticated;
grant execute on function public.kelios_license_backend(text,jsonb) to service_role;
