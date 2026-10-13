-- Contact metadata only: no customer account, ownership claim or revocation.
alter table licensing.activations add column contact_email text
  check (contact_email is null or (octet_length(contact_email) between 3 and 254
    and contact_email !~ '[[:cntrl:]]'
    and contact_email ~ '^[^[:space:]@]+@[^[:space:]@]+\.[^[:space:]@]+$'));
comment on column licensing.activations.contact_email is
  'Unverified optional contact supplied by this installation. Never use as authorization or automatic migration ownership.';

-- Keep the existing proof/seat/idempotency kernel intact and private.
alter function public.kelios_license_backend(text,jsonb) set schema licensing;
alter function licensing.kelios_license_backend(text,jsonb) rename to device_backend;
revoke all on function licensing.device_backend(text,jsonb) from public,anon,authenticated;
grant execute on function licensing.device_backend(text,jsonb) to service_role;

create function public.kelios_license_backend(p_operation text,p_args jsonb) returns jsonb
language plpgsql security invoker set search_path = '' as $$
declare result jsonb; email text; saved_email text;
begin
  if p_args ? 'contact_email' then
    email := p_args->>'contact_email';
    if p_operation <> 'activate' or jsonb_typeof(p_args->'contact_email') <> 'string'
      or email is null or octet_length(email) > 254
      or email ~ '[[:cntrl:]]' or email !~ '^[^[:space:]@]+@[^[:space:]@]+\.[^[:space:]@]+$' then
      return jsonb_build_object('code','invalid_request');
    end if;
  end if;
  result := licensing.device_backend(p_operation,p_args-'contact_email');
  if result ? 'code' or p_operation not in ('activate','refresh') then return result; end if;
  if p_operation='activate' and email is not null then
    -- Never let a second device overwrite the first device's contact. Replays
    -- cannot replace an already-saved email; account ownership is deferred.
    update licensing.activations set contact_email=coalesce(contact_email,email)
      where id=(result->>'activation_id')::uuid and device_public_key=p_args->>'device_public_key';
  end if;
  select contact_email into saved_email from licensing.activations
    where id=(result->>'activation_id')::uuid and device_public_key=p_args->>'device_public_key';
  return result || jsonb_build_object('contact_email',saved_email);
end $$;
revoke all on function public.kelios_license_backend(text,jsonb) from public,anon,authenticated;
grant execute on function public.kelios_license_backend(text,jsonb) to service_role;
