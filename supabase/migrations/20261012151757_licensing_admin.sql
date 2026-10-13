-- Private SECURITY DEFINER kernel, with a non-privileged exposed wrapper.
-- Client roles still receive no direct table grants.
alter table licensing.audit_events add column actor_user_id uuid references auth.users(id);
create index audit_actor_idx on licensing.audit_events(actor_user_id);
create table licensing.admin_requests (
  actor_user_id uuid not null references auth.users(id),
  request_id uuid not null,
  payload_hash text not null check (payload_hash ~ '^[a-f0-9]{64}$'),
  outcome jsonb not null,
  created_at timestamptz not null default clock_timestamp(),
  primary key(actor_user_id,request_id)
);
alter table licensing.admin_requests enable row level security;
revoke all on licensing.admin_requests from public,anon,authenticated;

create function licensing.admin_operation(p_operation text,p_args jsonb) returns jsonb
language plpgsql security definer set search_path = '' as $$
declare
  actor uuid := auth.uid(); claims jsonb := coalesce(current_setting('request.jwt.claims',true),'{}')::jsonb;
  admin licensing.admins%rowtype; l licensing.licenses%rowtype; a licensing.activations%rowtype;
  prior licensing.admin_requests%rowtype; rid uuid; result jsonb; items jsonb; maximum integer; extra boolean;
begin
  if actor is null or claims->>'role' is distinct from 'authenticated' or claims->>'aal' is distinct from 'aal2' then
    return jsonb_build_object('code','admin_required');
  end if;
  if not exists(select 1 from auth.sessions s where s.id=(claims->>'session_id')::uuid
    and s.user_id=actor and (s.not_after is null or s.not_after>clock_timestamp())) then
    return jsonb_build_object('code','admin_required');
  end if;
  -- Serializes admin revocation versus a mutation, and duplicate mutations.
  select * into admin from licensing.admins where user_id=actor and active for update;
  if not found then return jsonb_build_object('code','admin_required'); end if;
  if p_args is null or jsonb_typeof(p_args)<>'object' then return jsonb_build_object('code','invalid_request'); end if;
  insert into licensing.rate_limits(bucket,window_at,hits) values ('admin:'||actor,date_trunc('minute',clock_timestamp()),1)
  on conflict(bucket) do update set
    hits=case when licensing.rate_limits.window_at=excluded.window_at then licensing.rate_limits.hits+1 else 1 end,
    window_at=excluded.window_at;
  if (select hits from licensing.rate_limits where bucket='admin:'||actor)>60 then return jsonb_build_object('code','rate_limited'); end if;
  if p_operation='list' then
    if p_args - array['cursor','limit'] <> '{}'::jsonb then return jsonb_build_object('code','invalid_request'); end if;
    maximum:=coalesce((p_args->>'limit')::integer,25);
    if maximum<1 or maximum>100 then return jsonb_build_object('code','invalid_request'); end if;
    select coalesce(jsonb_agg(to_jsonb(q) order by q.id),'[]'::jsonb) into items from
      (select * from licensing.license_overview where (p_args->>'cursor' is null or id>(p_args->>'cursor')::uuid)
       order by id limit maximum+1) q;
    extra:=jsonb_array_length(items)>maximum;
    if extra then items:=items-(jsonb_array_length(items)-1); end if;
    return jsonb_build_object('items',items,'next_cursor',case when extra then items->(maximum-1)->>'id' else null end);
  end if;
  if p_operation='detail' then
    if p_args - 'id' <> '{}'::jsonb then return jsonb_build_object('code','invalid_request'); end if;
    select to_jsonb(q) into result from licensing.license_overview q where id=(p_args->>'id')::uuid;
    if result is null then return jsonb_build_object('code','not_found'); end if;
    select coalesce(jsonb_agg(jsonb_build_object('id',id,'device_name',device_name,'status',status,
      'activated_at',activated_at,'last_seen_at',last_seen_at) order by activated_at),'[]'::jsonb)
      into items from licensing.activations where license_id=(p_args->>'id')::uuid;
    return result||jsonb_build_object('devices',items);
  end if;
  if p_operation not in ('create','renew','revoke','rotate','revoke_device') then return jsonb_build_object('code','invalid_request'); end if;
  rid:=(p_args->>'request_id')::uuid;
  if rid is null or p_args->>'payload_hash' is null or p_args->>'payload_hash' !~ '^[a-f0-9]{64}$' then
    return jsonb_build_object('code','invalid_request'); end if;
  select * into prior from licensing.admin_requests where actor_user_id=actor and request_id=rid;
  if found then
    if prior.payload_hash<>p_args->>'payload_hash' then return jsonb_build_object('code','idempotency_conflict'); end if;
    return prior.outcome||jsonb_build_object('duplicate',true);
  end if;
  if p_operation='create' then
    if p_args - array['request_id','payload_hash','kind','expires_at','customer_ref','key_hash','key_suffix'] <> '{}'::jsonb
      or p_args->>'kind' is null or p_args->>'kind' not in ('monthly','yearly','lifetime')
      or p_args->>'key_hash' is null or p_args->>'key_suffix' is null then return jsonb_build_object('code','invalid_request'); end if;
    if p_args->>'kind'='lifetime' and not admin.can_issue_lifetime then return jsonb_build_object('code','lifetime_forbidden'); end if;
    if (p_args->>'kind'='lifetime' and p_args->>'expires_at' is not null)
      or (p_args->>'kind'<>'lifetime' and (p_args->>'expires_at' is null or (p_args->>'expires_at')::timestamptz<=clock_timestamp())) then
      return jsonb_build_object('code','invalid_request'); end if;
    insert into licensing.licenses(key_hash,key_suffix,kind,plan_version,entitlements,expires_at,customer_ref)
      select p_args->>'key_hash',p_args->>'key_suffix',kind,version,entitlements,(p_args->>'expires_at')::timestamptz,p_args->>'customer_ref'
      from licensing.plans where kind=p_args->>'kind' returning * into l;
  else
    if p_operation='revoke_device' then
      select * into a from licensing.activations where id=(p_args->>'id')::uuid;
      if not found then return jsonb_build_object('code','not_found'); end if;
      select * into l from licensing.licenses where id=a.license_id for update;
    else select * into l from licensing.licenses where id=(p_args->>'id')::uuid for update; end if;
    if not found then return jsonb_build_object('code','not_found'); end if;
    if p_operation='renew' then
      if p_args - array['request_id','payload_hash','id','expires_at'] <> '{}'::jsonb or l.kind='lifetime'
        or p_args->>'expires_at' is null or (p_args->>'expires_at')::timestamptz<=greatest(clock_timestamp(),l.expires_at) then
        return jsonb_build_object('code','invalid_request'); end if;
      update licensing.licenses set expires_at=(p_args->>'expires_at')::timestamptz,status='active',
        entitlement_revision=entitlement_revision+1,updated_at=clock_timestamp() where id=l.id;
    elsif p_operation='revoke' then
      if p_args - array['request_id','payload_hash','id'] <> '{}'::jsonb then return jsonb_build_object('code','invalid_request'); end if;
      update licensing.licenses set status='revoked',entitlement_revision=entitlement_revision+1,updated_at=clock_timestamp() where id=l.id;
    elsif p_operation='rotate' then
      if p_args - array['request_id','payload_hash','id','key_hash','key_suffix','revoke_devices'] <> '{}'::jsonb
        or jsonb_typeof(p_args->'revoke_devices') is distinct from 'boolean'
        or p_args->>'key_hash' is null or p_args->>'key_suffix' is null then return jsonb_build_object('code','invalid_request'); end if;
      update licensing.licenses set key_hash=p_args->>'key_hash',key_suffix=p_args->>'key_suffix',
        entitlement_revision=entitlement_revision+1,updated_at=clock_timestamp() where id=l.id;
      if (p_args->>'revoke_devices')::boolean then update licensing.activations set status='revoked' where license_id=l.id; end if;
    else
      if p_args - array['request_id','payload_hash','id'] <> '{}'::jsonb then return jsonb_build_object('code','invalid_request'); end if;
      update licensing.activations set status='revoked' where id=a.id;
    end if;
  end if;
  result:=jsonb_build_object('id',l.id,'duplicate',false);
  insert into licensing.audit_events(license_id,activation_id,action,request_id,actor_user_id)
    values(l.id,case when p_operation='revoke_device' then a.id else null end,'admin_'||p_operation,rid,actor);
  insert into licensing.admin_requests(actor_user_id,request_id,payload_hash,outcome) values(actor,rid,p_args->>'payload_hash',result);
  return result;
exception when invalid_text_representation or check_violation or numeric_value_out_of_range or datetime_field_overflow then
  return jsonb_build_object('code','invalid_request');
end $$;
revoke all on function licensing.admin_operation(text,jsonb) from public,anon,service_role;
grant usage on schema licensing to authenticated;
grant execute on function licensing.admin_operation(text,jsonb) to authenticated;
create function public.kelios_license_admin(p_operation text,p_args jsonb) returns jsonb
language sql security invoker set search_path='' as $$ select licensing.admin_operation(p_operation,p_args); $$;
revoke all on function public.kelios_license_admin(text,jsonb) from public,anon,service_role;
grant execute on function public.kelios_license_admin(text,jsonb) to authenticated;
