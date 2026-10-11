// Offline technical provenance check, not a legal opinion or source attestation.
import {readFileSync} from 'node:fs';
import {createHash} from 'node:crypto';
import {pathToFileURL} from 'node:url';
const root = new URL('../',import.meta.url);
export function verifyWindowsProvenance(manifest,read) {
  if (manifest.schema !== 1 || manifest.platform !== 'windows-x64' ||
      manifest.license !== 'GPL-3.0-or-later') throw new Error('Unsupported provenance manifest');
  const allowed = new Set([
    'src-tauri/binaries/ffmpeg-x86_64-pc-windows-msvc.exe',
    'src-tauri/resources/licenses/FFmpeg-Windows-GPL-3.0.txt',
    'src-tauri/resources/licenses/FFmpeg-Windows-UPSTREAM-README.txt',
  ]);
  for (const [path,expected] of [[manifest.binary,manifest.binarySha256],
    [manifest.licenseFile,manifest.licenseSha256],[manifest.upstreamReadme,manifest.upstreamReadmeSha256]]) {
    if (!allowed.has(path) || !/^[0-9a-f]{64}$/.test(expected)) throw new Error('Invalid provenance path/hash');
    const bytes = read(path);
    const hashed = path === manifest.binary ? bytes : bytes.toString('utf8').replace(/\r\n/g,'\n');
    if (createHash('sha256').update(hashed).digest('hex') !== expected)
      throw new Error('FFmpeg artifact/notice changed; provenance review required');
  }
  const license = read(manifest.licenseFile).toString('utf8');
  const readme = read(manifest.upstreamReadme).toString('utf8');
  if (!license.includes('GNU GENERAL PUBLIC LICENSE') || !license.includes('Version 3, 29 June 2007') ||
      !readme.includes(`Version: ${manifest.version}`) || !readme.includes('License: GPL v3') ||
      !readme.includes(manifest.ffmpegSourceCommit.slice(0,10))) throw new Error('License/build notice mismatch');
  // No manifest flag can manufacture a source-closure review. This checker
  // deliberately cannot certify public distribution of the current vendor build.
  return {provenanceVerified:true,publicationReady:false,
    remaining:'Complete matching source/build materials for static dependencies and distribution signoff are not verified.'};
}
if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    const mode = process.argv[2];
    if (process.argv.length !== 3 || !['--audit','--release'].includes(mode)) throw new Error('Use --audit or --release');
    const manifest = JSON.parse(readFileSync(new URL('src-tauri/resources/licenses/FFmpeg-Windows-PROVENANCE.json',root),'utf8'));
    const result = verifyWindowsProvenance(manifest,path=>readFileSync(new URL(path,root)));
    console.log(JSON.stringify(result,null,2));
    process.exitCode = mode === '--release' ? 1 : 0;
  } catch (error) {
    console.error(error.message);process.exitCode = 2;
  }
}
