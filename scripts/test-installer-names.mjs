// Offline naming-plan and source-wiring checks. No builds or installer writes.
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {readFileSync} from 'node:fs';
import {fileURLToPath} from 'node:url';
const read = path => readFileSync(new URL('../' + path, import.meta.url), 'utf8');
const config = JSON.parse(read('src-tauri/tauri.conf.json'));
const script = fileURLToPath(new URL('package-windows-installers.ps1', import.meta.url));
const escaped = script.replaceAll("'", "''");
const result = spawnSync('pwsh', ['-NoProfile', '-NonInteractive', '-Command', `& '${escaped}' -Plan | ConvertTo-Json -Compress`], {encoding: 'utf8', timeout: 10000});
assert.equal(result.status, 0, result.stderr);
const plan = JSON.parse(result.stdout);
assert.deepEqual(plan.map(item => item.Destination.split(/[\\/]/).at(-1)), [
  `Kelios-Setup-${config.version}-x64.exe`, `Kelios-${config.version}-x64.msi`,
]);
assert.ok(plan.every(item => item.Version === config.version));
assert.ok(plan[0].Source.endsWith(`${config.productName}_${config.version}_x64-setup.exe`));
assert.ok(plan[1].Source.endsWith(`${config.productName}_${config.version}_x64_en-US.msi`));
const packaging = read('scripts/package-windows-installers.ps1');
assert.doesNotMatch(packaging, /& cargo|Start-Process|--version\s+0\./);
assert.match(packaging, /if \(\$Plan\) \{ return \$items \}/);
assert.match(packaging, /embeddedVersion -ne \$version/);
assert.match(packaging, /OpenDatabase\(\$Path, 0\)/);
assert.match(packaging, /Copy-Item -LiteralPath \$item.Source -Destination \$temporary/);
assert.match(packaging, /Get-FileHash[\s\S]*SHA256/);
assert.doesNotMatch(packaging, /Move-Item -LiteralPath \$item.Source|Remove-Item -LiteralPath \$item.Source/);
const build = read('scripts/build-windows.ps1');
assert(build.indexOf('if ($LASTEXITCODE -ne 0)') < build.indexOf("'package-windows-installers.ps1'"));
const workflow = read('.github/workflows/build-windows.yml');
assert(workflow.indexOf('cargo tauri build') < workflow.indexOf('package-windows-installers.ps1'));
assert.match(workflow, /target\/release\/installers\/Kelios-Setup-\*-x64\.exe/);
console.log('PASS: version-derived Kelios EXE/MSI names, read-only plan, embedded-version validation and safe release-copy wiring.');
