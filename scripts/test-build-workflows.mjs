// Offline publication-boundary regression checks. Does not dispatch workflows.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
const read=path=>readFileSync(new URL('../'+path,import.meta.url),'utf8');
for(const path of ['.github/workflows/build-windows.yml','.github/workflows/release-macos.yml']){
  const workflow=read(path);
  assert.match(workflow,/workflow_dispatch:/,path+' must remain manually triggered');
  assert.doesNotMatch(workflow,/^  (push|pull_request|workflow_run|schedule):/m,
    path+' must not build or publish automatically');
  assert.match(workflow,/permissions:\s*\n\s+contents: read/);
  assert.doesNotMatch(workflow,/contents:\s*write|gh release|git (tag|push)|action-gh-release|create-release|GH_TOKEN/,
    path+' must have no release/tag publishing path');
}
const windows=read('.github/workflows/build-windows.yml');
assert.match(windows,/upload_artifact:[\s\S]*?type: boolean\s*\n\s*default: false/,
  'Uploading Windows binaries must require an explicit choice');
for(const required of ['prepare-windows-ci-ffmpeg.ps1','prepare-local-speech.ps1','prepare-local-voice.ps1',
  'cargo test --workspace --locked','test-release-offline.mjs','cargo tauri build --bundles nsis --ci -- --locked',
  'Get-FileHash','SHA256SUMS.txt'])assert(windows.includes(required),'Missing Windows build gate: '+required);
const publication=windows.indexOf('run: node scripts/verify-ffmpeg-distribution.mjs --release');
const upload=windows.indexOf('uses: actions/upload-artifact@');
assert(publication>0 && upload>publication,'Distribution check must precede installer upload');
assert.match(windows.slice(publication,upload),/if: \$\{\{ inputs.upload_artifact \}\}/,
  'Binary upload must use the same explicit input as the distribution gate');
assert.doesNotMatch(windows.slice(publication),/always\(\)|continue-on-error:\s*true/,
  'Failed distribution checks must not upload binaries');
const mac=read('.github/workflows/release-macos.yml');
assert(mac.includes('target/ffmpeg-source/*.tar.gz'),'Mac artifacts must retain corresponding source');
assert(mac.indexOf('Expected exactly one matching FFmpeg source archive')<mac.indexOf('uses: actions/upload-artifact@'),
  'Check the matching macOS source archive before upload');
const ci=read('.github/workflows/rust.yml');
assert.match(ci,/push:\s*\n\s*branches: \["main"\]/);
assert.match(ci,/pull_request:\s*\n\s*branches: \["main"\]/);
assert.doesNotMatch(ci,/contents:\s*write/);
assert.match(ci,/cargo test --locked -p kelios --lib local_speech::tests:: -- --include-ignored --skip user_recording_reports_quality_and_preserves_speech_timing/,
  'English speech qualification must not enable unrelated ignored pack/simulation/Vox tests');
assert.doesNotMatch(ci,/cargo test[^\r\n]*--lib local_speech\s+--[^\r\n]*--include-ignored/,
  'Broad ignored speech tests require infrastructure not provisioned by regular CI');
assert.match(ci,/cargo test --workspace --locked/,
  'Regular CI must retain non-ignored pack and Vox regression coverage');
console.log('PASS: manual installer builds, read-only repository tokens, verified resources, guarded artifact uploads and no tag/release publication.');
