create schema app_feedback;
revoke all on schema app_feedback from public,anon,authenticated;
create table app_feedback.requests (
  request_id uuid primary key,
  device_public_key text not null check(device_public_key ~ '^[A-Za-z0-9_-]{43}$'),
  payload_hash text not null check(payload_hash ~ '^[a-f0-9]{64}$'),
  status text not null check(status in ('pending','sent','unknown','failed')),
  delivery_id text check(delivery_id ~ '^[0-9]{16,22}$'),
  created_at timestamptz not null default clock_timestamp()
);
create index feedback_retention_idx on app_feedback.requests(created_at);
create table app_feedback.rate_limits (
  bucket text primary key check(length(bucket) between 1 and 64),
  window_at timestamptz not null,
  hits integer not null check(hits>0)
);
create index feedback_rate_retention_idx on app_feedback.rate_limits(window_at);
alter table app_feedback.requests enable row level security;
alter table app_feedback.rate_limits enable row level security;
revoke all on all tables in schema app_feedback from public,anon,authenticated;
grant usage on schema app_feedback to service_role;
grant select,insert,update,delete on app_feedback.requests,app_feedback.rate_limits to service_role;

create function public.kelios_feedback_backend(p_operation text,p_args jsonb) returns jsonb
language plpgsql security invoker set search_path='' as $$
declare r app_feedback.requests%rowtype; count_hits integer; device text:=p_args->>'device_public_key';
begin
  if p_operation='begin' then
    -- Acquire the global rate row first, consistently serializing claims. No
    -- transaction/lock is held while the Edge Function contacts Discord.
    delete from app_feedback.requests where created_at<clock_timestamp()-interval '30 days';
    delete from app_feedback.rate_limits where window_at<clock_timestamp()-interval '1 day';
    insert into app_feedback.rate_limits values('global',date_trunc('minute',clock_timestamp()),1)
      on conflict(bucket) do update set hits=case when app_feedback.rate_limits.window_at=excluded.window_at
        then app_feedback.rate_limits.hits+1 else 1 end,window_at=excluded.window_at returning hits into count_hits;
    if count_hits>30 then return jsonb_build_object('code','rate_limited'); end if;
    select * into r from app_feedback.requests where request_id=(p_args->>'request_id')::uuid for update;
    if found then
      if r.device_public_key<>device or r.payload_hash<>p_args->>'payload_hash' then return jsonb_build_object('code','idempotency_conflict'); end if;
      if r.status='sent' then return jsonb_build_object('sent',true); end if;
      if r.status in ('pending','unknown') then return jsonb_build_object('sent',false); end if;
    end if;
    insert into app_feedback.rate_limits values('device:'||device,date_trunc('minute',clock_timestamp()),1)
      on conflict(bucket) do update set hits=case when app_feedback.rate_limits.window_at=excluded.window_at
        then app_feedback.rate_limits.hits+1 else 1 end,window_at=excluded.window_at returning hits into count_hits;
    if count_hits>3 then return jsonb_build_object('code','rate_limited'); end if;
    insert into app_feedback.requests(request_id,device_public_key,payload_hash,status)
      values((p_args->>'request_id')::uuid,device,p_args->>'payload_hash','pending')
      on conflict(request_id) do update set status='pending';
    return jsonb_build_object('claimed',true);
  elsif p_operation='finish' then
    if p_args->>'status' not in ('sent','unknown','failed') then return jsonb_build_object('code','invalid_request'); end if;
    update app_feedback.requests set status=p_args->>'status',delivery_id=p_args->>'delivery_id'
      where request_id=(p_args->>'request_id')::uuid and device_public_key=device and payload_hash=p_args->>'payload_hash' and status='pending';
    if not found then return jsonb_build_object('code','invalid_request'); end if;
    return jsonb_build_object('updated',true);
  end if;
  return jsonb_build_object('code','invalid_request');
end $$;
revoke all on function public.kelios_feedback_backend(text,jsonb) from public,anon,authenticated;
grant execute on function public.kelios_feedback_backend(text,jsonb) to service_role;

-- Fixed product secret only. Authenticated customers cannot read this RPC.
create function public.kelios_feedback_hook() returns jsonb
language plpgsql security definer set search_path='' as $$
declare endpoint text;
begin
  if auth.uid() is not null or coalesce(nullif(current_setting('request.jwt.claims',true),''),'{}')::jsonb->>'role' is distinct from 'service_role' then
    raise exception 'backend only' using errcode='42501'; end if;
  select decrypted_secret into endpoint from vault.decrypted_secrets where name='kelios-feedback-discord-v1';
  if endpoint is null then raise exception 'feedback configuration unavailable'; end if;
  return jsonb_build_object('endpoint',endpoint);
end $$;
revoke all on function public.kelios_feedback_hook() from public,anon,authenticated;
grant execute on function public.kelios_feedback_hook() to service_role;
