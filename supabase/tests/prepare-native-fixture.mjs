// Explicit helper: only synthetic credentials under ignored target/. Never
// prints a usable key or private device seed.
import { mkdir, writeFile } from 'node:fs/promises';
import { randomBytes, randomUUID, createHash } from 'node:crypto';
const license_key=`KEL-${randomBytes(24).toString('hex').toUpperCase()}`;
const fixture={id:randomUUID(),license_key};
const dir=new URL('../../target/licensing-qualification/',import.meta.url);
await mkdir(dir,{recursive:true});
await writeFile(new URL('native-fixture.json',dir),JSON.stringify(fixture),{flag:'wx'});
console.log(JSON.stringify({id:fixture.id,key_hash:createHash('sha256').update(license_key).digest('hex'),key_suffix:license_key.slice(-8)}));
