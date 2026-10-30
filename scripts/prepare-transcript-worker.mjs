// Build the small isolated speech host. Models/runtimes remain in the existing
// optional captions pack; this command does not download any speech assets.
import {spawnSync} from 'node:child_process';
import {copyFileSync,mkdirSync} from 'node:fs';
import {fileURLToPath} from 'node:url';
import {resolve} from 'node:path';
const root=fileURLToPath(new URL('../',import.meta.url));
const host=spawnSync('rustc',['-vV'],{encoding:'utf8'});
if(host.status!==0)throw new Error('Rust is required to build the transcript worker.');
const target=process.env.TAURI_ENV_TARGET_TRIPLE||host.stdout.match(/^host: (.+)$/m)?.[1];
if(!target)throw new Error('Could not identify the transcript worker target.');
const debug=process.argv.includes('--dev');
const result=spawnSync('cargo',['build','--locked','-p','kelios-transcript-worker',...(debug?[]:['--release']),'--target',target],{cwd:root,stdio:'inherit'});
if(result.status!==0)process.exit(result.status||1);
const suffix=target.includes('windows')?'.exe':'';
const binary=resolve(root,'target',target,debug?'debug':'release','kelios-transcript-worker'+suffix);
mkdirSync(resolve(root,'src-tauri/binaries'),{recursive:true});
copyFileSync(binary,resolve(root,'src-tauri/binaries',`kelios-transcript-worker-${target}${suffix}`));
// Direct cargo runs in development use the same adjacent executable layout.
if(debug){mkdirSync(resolve(root,'target/debug'),{recursive:true});copyFileSync(binary,resolve(root,'target/debug','kelios-transcript-worker'+suffix));}
