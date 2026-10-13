import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { createHash } from 'node:crypto';

const commit = 'd375b2d8309e0935d165700c91da9de862a99c31';
const expectedModel = 'c94d91f70911001c946e0fabb4aa9adc37045f45a03b56008cb0c8244cb63616';
// Audit the shipped Windows dependency graph. Unfiltered metadata resolves
// dependencies for every OS and attempts to fetch e.g. Linux ALSA offline,
// even though the Windows build already fetched everything it needs.
const metadata = JSON.parse(execFileSync('cargo', ['metadata', '--format-version', '1', '--locked', '--offline', '--filter-platform', 'x86_64-pc-windows-msvc'], {encoding:'utf8',maxBuffer:32*1024*1024}));
const pkg = metadata.packages.find(p => p.name === 'deep_filter');
if (!pkg || !pkg.source.endsWith('#'+commit)) throw Error('DeepFilterNet source is not the reviewed pinned revision');
const features = metadata.resolve.nodes.find(n => n.id === pkg.id)?.features;
if (!features?.includes('tract') || !features?.includes('default-model')) throw Error('DeepFilterNet3 model is not embedded');
const sourceRoot = dirname(dirname(pkg.manifest_path));
const model = readFileSync(join(sourceRoot,'models','DeepFilterNet3_onnx.tar.gz'));
if (createHash('sha256').update(model).digest('hex') !== expectedModel) throw Error('DeepFilterNet3 model archive checksum mismatch');
const normalize = value => value.replaceAll('\r\n','\n').trim();
if (normalize(readFileSync(join(sourceRoot,'LICENSE-MIT'),'utf8')) !== normalize(readFileSync('src-tauri/resources/licenses/DeepFilterNet-MIT.txt','utf8'))) throw Error('Bundled DeepFilterNet license does not match upstream');
const config = JSON.parse(readFileSync('src-tauri/tauri.conf.json','utf8'));
if (!config.bundle.resources.includes('resources/licenses/*')) throw Error('Installer omits DeepFilterNet notices');
console.log('PASS: pinned DeepFilterNet3 model, SHA-256, embedded runtime features, license and installer resource coverage');
