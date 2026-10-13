-- Owner-approved Free/Pro rollout. No key, activation, expiry, device limit,
-- signing key or revocation status changes. All paid durations share Pro.
set local lock_timeout = '5s';
set local statement_timeout = '30s';

update licensing.plans
set entitlements = array['high_export','source_export','smart_zoom','advanced_cursor','advanced_camera','ai_editing']::text[]
where kind in ('daily','monthly','yearly','lifetime');

with granted as (
  update licensing.licenses l
  set entitlements = (select array_agg(distinct item order by item) from unnest(l.entitlements || p.entitlements) item),
      entitlement_revision = l.entitlement_revision + 1,
      updated_at = clock_timestamp()
  from licensing.plans p
  where p.kind = l.kind and l.status = 'active'
    and (l.expires_at is null or l.expires_at > clock_timestamp())
    and not l.entitlements @> p.entitlements
  returning l.id
)
insert into licensing.audit_events(license_id,action)
select id,'pro_entitlements_granted' from granted;

-- An expired/revoked key remains unchanged now. If the owner later
-- reactivates/extends it, inherit the current paid plan without issuing a key.
create function licensing.inherit_pro_on_renewal() returns trigger
language plpgsql security invoker set search_path = '' as $$
declare grants text[];
begin
  if new.status = 'active' and (new.expires_at is null or new.expires_at > clock_timestamp())
    and (old.status <> 'active' or (old.expires_at is not null and old.expires_at <= clock_timestamp())) then
    select entitlements into grants from licensing.plans where kind = new.kind;
    if grants is not null and not new.entitlements @> grants then
      new.entitlements := (select array_agg(distinct item order by item) from unnest(new.entitlements || grants) item);
      new.entitlement_revision := greatest(new.entitlement_revision,old.entitlement_revision + 1);
    end if;
  end if;
  return new;
end $$;
revoke all on function licensing.inherit_pro_on_renewal() from public,anon,authenticated;
grant execute on function licensing.inherit_pro_on_renewal() to service_role;
create trigger inherit_pro_on_renewal before update of status,expires_at on licensing.licenses
for each row execute function licensing.inherit_pro_on_renewal();
