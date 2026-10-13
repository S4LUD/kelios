-- CHECK expressions evaluating to NULL pass in PostgreSQL. Term grants must
-- explicitly require an expiry, rather than relying on a nullable comparison.
alter table licensing.licenses add constraint licenses_term_expiry_required
  check ((kind = 'lifetime' and expires_at is null)
    or (kind <> 'lifetime' and expires_at is not null and expires_at > created_at));
create index licenses_kind_idx on licensing.licenses(kind);
