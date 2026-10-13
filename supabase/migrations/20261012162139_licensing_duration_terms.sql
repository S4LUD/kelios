-- Add owner-issued day-based terms; public pricing remains Monthly/Yearly.
alter table licensing.plans drop constraint plans_kind_check;
alter table licensing.plans add constraint plans_kind_check check (kind in ('daily','monthly','yearly','lifetime'));
insert into licensing.plans(kind,public_offer) values ('daily',false);

-- Fixed UTC calendar arithmetic, independent of the connection time zone.
create function licensing.duration_expiry(base timestamptz,unit text,quantity integer)
returns timestamptz language plpgsql immutable strict security invoker set search_path='' as $$
declare result timestamptz;
begin
  if quantity<1 or unit not in ('days','months','years') then return null; end if;
  result:=((base at time zone 'UTC') + case unit
    when 'days' then make_interval(days=>quantity)
    when 'months' then make_interval(months=>quantity)
    when 'years' then make_interval(years=>quantity) end) at time zone 'UTC';
  if result >= timestamptz '10000-01-01 00:00:00+00' then return null; end if;
  return result;
end $$;
revoke all on function licensing.duration_expiry(timestamptz,text,integer) from public,anon,authenticated,service_role;

create or replace function licensing.admin_operation(p_operation text,p_args jsonb) returns jsonb
language plpgsql security definer set search_path = '' as $$
declare
  actor uuid := auth.uid(); claims jsonb := coalesce(current_setting('request.jwt.claims',true),'{}')::jsonb;
  admin licensing.admins%rowtype; l licensing.licenses%rowtype; a licensing.activations%rowtype;
  prior licensing.admin_requests%rowtype; rid uuid; result jsonb; items jsonb; maximum integer; extra boolean; term_expiry timestamptz;
begin
  if actor is null or claims->>'role' is distinct from 'authenticated' then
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
    if p_args - array['request_id','payload_hash','kind','expires_at','duration_unit','duration_count','customer_ref','key_hash','key_suffix'] <> '{}'::jsonb
      or p_args->>'kind' is null or p_args->>'kind' not in ('daily','monthly','yearly','lifetime')
      or p_args->>'key_hash' is null or p_args->>'key_suffix' is null then return jsonb_build_object('code','invalid_request'); end if;
    if p_args->>'kind'='lifetime' and not admin.can_issue_lifetime then return jsonb_build_object('code','lifetime_forbidden'); end if;
    if p_args->>'kind'='lifetime' then
      if not (p_args ? 'expires_at') or p_args->>'expires_at' is not null
        or p_args ? 'duration_unit' or p_args ? 'duration_count' then return jsonb_build_object('code','invalid_request'); end if;
      term_expiry:=null;
    elsif p_args ? 'duration_unit' or p_args ? 'duration_count' then
      if p_args ? 'expires_at' or p_args->>'duration_unit' is distinct from
        (case p_args->>'kind' when 'daily' then 'days' when 'monthly' then 'months' when 'yearly' then 'years' end)
        or jsonb_typeof(p_args->'duration_count') is distinct from 'number' then return jsonb_build_object('code','invalid_request'); end if;
      term_expiry:=licensing.duration_expiry(clock_timestamp(),p_args->>'duration_unit',(p_args->>'duration_count')::integer);
    else term_expiry:=(p_args->>'expires_at')::timestamptz;
    end if;
    if p_args->>'kind'<>'lifetime' and (term_expiry is null or term_expiry<=clock_timestamp()) then
      return jsonb_build_object('code','invalid_request'); end if;
    insert into licensing.licenses(key_hash,key_suffix,kind,plan_version,entitlements,expires_at,customer_ref)
      select p_args->>'key_hash',p_args->>'key_suffix',kind,version,entitlements,term_expiry,p_args->>'customer_ref'
      from licensing.plans where kind=p_args->>'kind' returning * into l;
  else
    if p_operation='revoke_device' then
      select * into a from licensing.activations where id=(p_args->>'id')::uuid;
      if not found then return jsonb_build_object('code','not_found'); end if;
      select * into l from licensing.licenses where id=a.license_id for update;
    else select * into l from licensing.licenses where id=(p_args->>'id')::uuid for update; end if;
    if not found then return jsonb_build_object('code','not_found'); end if;
    if p_operation='renew' then
      if p_args - array['request_id','payload_hash','id','expires_at','duration_unit','duration_count'] <> '{}'::jsonb or l.kind='lifetime' then
        return jsonb_build_object('code','invalid_request'); end if;
      if p_args ? 'duration_unit' or p_args ? 'duration_count' then
        if p_args ? 'expires_at' or jsonb_typeof(p_args->'duration_count') is distinct from 'number' then return jsonb_build_object('code','invalid_request'); end if;
        term_expiry:=licensing.duration_expiry(greatest(clock_timestamp(),l.expires_at),p_args->>'duration_unit',(p_args->>'duration_count')::integer);
      else term_expiry:=(p_args->>'expires_at')::timestamptz; end if;
      if term_expiry is null or term_expiry<=greatest(clock_timestamp(),l.expires_at) then return jsonb_build_object('code','invalid_request'); end if;
      update licensing.licenses set expires_at=term_expiry,status='active',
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
      if (p_args->>'revoke_devices')::boolean then
        -- Old receipts/proofs lose access, but possession of the NEW key can
        -- reactivate this installation. A direct device revoke stays blocked
        -- until a deliberate key replacement releases the installations.
        update licensing.activations set status='deactivated' where license_id=l.id;
      end if;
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
