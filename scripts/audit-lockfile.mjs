// Opt-in advisory lookup. Only public crates.io names/versions leave the device.
// node scripts/audit-lockfile.mjs --online
import {readFileSync} from 'node:fs';
import {createHash} from 'node:crypto';
import {pathToFileURL} from 'node:url';

export function registryPackages(lock) {
  const packages = [];
  for (const block of lock.split(/^\[\[package\]\]\s*$/m).slice(1)) {
    const source = block.match(/^source = "([^"\r\n]+)"\r?$/m)?.[1];
    if (source !== 'registry+https://github.com/rust-lang/crates.io-index') continue;
    const name = block.match(/^name = "([a-zA-Z0-9_-]+)"\r?$/m)?.[1];
    const version = block.match(/^version = "([0-9]+\.[0-9]+\.[0-9]+(?:[-+][0-9A-Za-z.+-]+)?)"\r?$/m)?.[1];
    if (!name || !version) throw new Error('invalid_registry_package');
    packages.push({name,version});
  }
  if (!packages.length) throw new Error('no_registry_packages');
  return packages;
}

export async function queryAdvisories(packages, request) {
  const findings = new Map();
  for (let offset=0; offset<packages.length; offset+=100) {
    let pending = packages.slice(offset,offset+100).map(pkg => ({pkg}));
    for (let page=0; pending.length; page++) {
      if (page >= 20) throw new Error('pagination_limit_scan_incomplete');
      const response = await request('/v1/querybatch', {queries:pending.map(({pkg,token}) => ({
        package:{name:pkg.name,ecosystem:'crates.io'},version:pkg.version,
        ...(token ? {page_token:token} : {}),
      }))});
      if (!Array.isArray(response.results) || response.results.length !== pending.length)
        throw new Error('advisory_result_count_mismatch');
      const next = [];
      response.results.forEach((result,index) => {
        if (!result || typeof result !== 'object' || Array.isArray(result) || result.error)
          throw new Error('invalid_advisory_result');
        if (result.vulns !== undefined && !Array.isArray(result.vulns))
          throw new Error('invalid_advisory_list');
        const {pkg} = pending[index];
        for (const vuln of result.vulns ?? []) {
          if (typeof vuln?.id !== 'string' || !/^[A-Za-z0-9-]+$/.test(vuln.id))
            throw new Error('invalid_advisory_id');
          const key = `${pkg.name}@${pkg.version}`;
          if (!findings.has(key)) findings.set(key,{...pkg,advisories:new Set()});
          findings.get(key).advisories.add(vuln.id);
        }
        if (result.next_page_token !== undefined) {
          if (typeof result.next_page_token !== 'string' || result.next_page_token.length > 4096)
            throw new Error('invalid_page_token');
          if (result.next_page_token) next.push({pkg,token:result.next_page_token});
        }
      });
      pending = next;
    }
  }
  return [...findings.values()].map(row => ({...row,advisories:[...row.advisories].sort()}));
}

async function osvRequest(path,body) {
  const response = await fetch(`https://api.osv.dev${path}`, {
    method:'POST',redirect:'error',signal:AbortSignal.timeout(30000),
    headers:{'Content-Type':'application/json'},body:JSON.stringify(body),
  });
  if (!response.ok || !response.body) throw new Error('advisory_service_unavailable');
  const reader = response.body.getReader();
  const chunks = []; let bytes = 0;
  try {
    while (true) {
      const {done,value} = await reader.read();
      if (done) break;
      bytes += value.length;
      if (bytes > 5*1024*1024) throw new Error('advisory_response_too_large');
      chunks.push(value);
    }
    return JSON.parse(Buffer.concat(chunks).toString('utf8'));
  } finally { await reader.cancel().catch(()=>{}); }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  if (process.argv.length !== 3 || process.argv[2] !== '--online') {
    console.error('Use --online to send public crates.io package names/versions to OSV.');
    process.exitCode = 2;
  } else {
    const lock = readFileSync(new URL('../Cargo.lock',import.meta.url),'utf8');
    const metadata = {schema:1,timestamp:new Date().toISOString(),source:'https://api.osv.dev/v1/querybatch',
      lockSha256:createHash('sha256').update(lock).digest('hex')};
    try {
      const packages = registryPackages(lock);
      const findings = await queryAdvisories(packages,osvRequest);
      console.log(JSON.stringify({...metadata,complete:true,registryPackages:packages.length,findings,
        limitations:['Registry advisories only; not reachability or OS/native-code auditing.',
          'Path/git/other-registry packages excluded; findings require assessment including maintenance advisories.']},null,2));
      process.exitCode = findings.length ? 1 : 0;
    } catch {
      console.log(JSON.stringify({...metadata,complete:false,error:'Advisory lookup failed; do not treat as a clean scan.'},null,2));
      process.exitCode = 2;
    }
  }
}
