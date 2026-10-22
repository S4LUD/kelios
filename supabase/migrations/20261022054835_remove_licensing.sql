-- Retire licensing only. Feedback, Auth and unrelated application data stay intact.
drop function if exists public.kelios_license_admin(text, jsonb);
drop function if exists public.kelios_license_backend(text, jsonb);
drop function if exists public.kelios_license_signer();
drop schema if exists licensing cascade;
delete from vault.secrets where name = 'kelios-license-signing-v1';
