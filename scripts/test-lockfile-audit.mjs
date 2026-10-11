import assert from 'node:assert/strict';
import {registryPackages,queryAdvisories} from './audit-lockfile.mjs';
const lock = '\n[[package]]\nname = "public-crate"\nversion = "1.2.3"\nsource = "registry+https://github.com/rust-lang/crates.io-index"\n\n[[package]]\nname = "private-project"\nversion = "1.0.0"\n';
const packages = registryPackages(lock);
assert.deepEqual(packages,[{name:'public-crate',version:'1.2.3'}]);
assert.deepEqual(registryPackages(lock.replaceAll('\n','\r\n')),packages);
assert.throws(()=>registryPackages(''),/no_registry_packages/);
let calls = 0;
const findings = await queryAdvisories(packages,async(path,body) => {
  assert.equal(path,'/v1/querybatch');
  assert.equal(body.queries[0].package.name,'public-crate');
  assert(!JSON.stringify(body).includes('private-project'));
  calls++;
  if (calls === 1) return {results:[{vulns:[{id:'RUSTSEC-2026-0001'}],next_page_token:'second'}]};
  assert.equal(body.queries[0].page_token,'second');
  return {results:[{vulns:[{id:'RUSTSEC-2026-0001'},{id:'RUSTSEC-2026-0002'}]}]};
});
assert.equal(calls,2);
assert.deepEqual(findings[0].advisories,['RUSTSEC-2026-0001','RUSTSEC-2026-0002']);
const mixedCase = await queryAdvisories(packages,async()=>({results:[{vulns:[{id:'GHSA-wrw7-89jp-8q8g'}]}]}));
assert.deepEqual(mixedCase[0].advisories,['GHSA-wrw7-89jp-8q8g']);
for (const malformed of [{results:[]},{results:[null]},{results:[{vulns:{}}]},
  {results:[{error:'failed'}]},{results:[{vulns:[{id:'../../private'}]}]}])
  await assert.rejects(queryAdvisories(packages,async()=>malformed));
await assert.rejects(queryAdvisories(packages,async()=>({results:[{next_page_token:'forever'}]})),/pagination_limit/);
assert.deepEqual(await queryAdvisories(packages,async()=>({results:[{}]})),[]);
console.log('Lockfile audit: public-only input, pagination, deduplication and fail-closed responses passed (offline fixtures).');
