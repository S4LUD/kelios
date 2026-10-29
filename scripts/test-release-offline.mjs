// Reproducible, offline regression gate. No builds, servers, credentials or media uploads.
// Run from any directory: node scripts/test-release-offline.mjs
import {spawnSync} from 'node:child_process';
import {fileURLToPath} from 'node:url';
import {createHash} from 'node:crypto';
import {readFileSync,existsSync} from 'node:fs';

const root = fileURLToPath(new URL('../', import.meta.url));
const checks = [
  'test-linked-timeline.mjs',
  'test-blank-projects.mjs',
  'test-context-help.mjs',
  'test-camera-avatar-tabs.mjs',
  'test-camera-position.mjs',
  'test-vrm-avatar.mjs',
  'test-native-preview-alpha.mjs',
  'test-video-adjustments.mjs', 'test-native-editor-bridge.mjs',
  'test-editor-ai-stream.mjs', 'test-analysis-effect.mjs',
  'test-chat-submission.mjs', 'test-ai-review-ui.mjs',
  'test-workspace-sizing.mjs', 'test-drawing-preview-policy.mjs',
  'test-drawing-preview-timing.mjs',
  'test-lockfile-audit.mjs',
  'test-build-workflows.mjs',
  'test-installer-names.mjs',
  'test-single-instance.mjs',
  'test-floating-toolbar-bounds.mjs',
  'test-local-captions.mjs',
  'test-caption-word-highlight.mjs',
  'test-caption-drag-handoff.mjs',
  'test-caption-placement.mjs',
  'test-image-duration-voice-export.mjs',
  'test-region-blur.mjs',
  'test-settings-version.mjs',
  'test-editor-toast-layer.mjs',
  'test-audio-scheduling.mjs',
  'test-recorded-audio.mjs',
  'test-timeline-selection.mjs',
  'test-timeline-thumbnails.mjs',
  'test-canvas-ambient.mjs',
  'test-canvas-pattern.mjs',
  'test-canvas-framing.mjs',
  'test-canvas-follow.mjs',
  'test-voiceover-options.mjs',
  'test-voxcpm.mjs',
  'test-voice-pack-install.mjs',
  'test-offline-packs.mjs',
  'test-slider-feedback.mjs',
  'test-background-timeline.mjs',
  'test-recording-import.mjs',
  'test-dark-theme.mjs',
  'test-editor-rails.mjs',
  'test-generated-voice-cleanup.mjs',
  'test-export-branding.mjs',
  'test-track-density.mjs',
  'test-video-effect-scopes.mjs',
  'test-transition-preview.mjs',
  'test-transition-effects.mjs',
  'test-preview-replay.mjs',
  'test-preview-handoff.mjs',
  'test-project-opening.mjs',
  'test-project-name.mjs',
  'test-dropdown-placement.mjs',
  'test-track-menu-dismiss.mjs',
  'test-filter-samples.mjs',
  'test-editor-css-loading.mjs',
  'test-overlay-css-loading.mjs',
  'test-recorder-css-loading.mjs',
];
const git = args => {
  const result = spawnSync('git', args, {cwd:root, encoding:'utf8', timeout:10000});
  return result.status === 0 ? result.stdout.trim() : null;
};
// Include untracked implementation files: a tracked diff alone cannot identify
// the new modules in a dirty release candidate. Never enumerate user profiles,
// media, environment files or credential storage. Only repo code/config paths.
const sourcePaths = git(['ls-files','--cached','--others','--exclude-standard','-z']);
const implementation = sourcePaths === null ? null : [...new Set(sourcePaths.split('\0'))]
  .filter(path => /^(?:Cargo\.(?:toml|lock)|src-tauri\/tauri\.conf\.json|(?:src|src-tauri|crates|assets|scripts)\/.*\.(?:rs|js|mjs|css|html|toml|json|py|ps1|nsi|nsh))$/.test(path))
  .filter(path => existsSync(new URL(path,new URL('../',import.meta.url))))
  .sort().map(path => [path,createHash('sha256').update(readFileSync(new URL(path,new URL('../',import.meta.url)))).digest('hex')]);
const results = checks.map(name => {
  const path = fileURLToPath(new URL(name, import.meta.url));
  const result = spawnSync(process.execPath, [path], {
    cwd:root, encoding:'utf8', timeout:30000, maxBuffer:1024*1024,
  });
  return {
    check:name,
    sha256:createHash('sha256').update(readFileSync(path)).digest('hex'),
    passed:result.status === 0 && !result.error,
    exitCode:result.status,
    output:(result.stdout ?? '').trim(),
    error:result.error ? result.error.code ?? 'execution_failed' : (result.stderr ?? '').trim(),
  };
});
const passed = results.every(result => result.passed);
console.log(JSON.stringify({
  schema:1, suite:'kelios-offline-release', timestamp:new Date().toISOString(),
  commit:git(['rev-parse','HEAD']), dirty:git(['status','--porcelain']) !== '',
  // Include the tracked patch digest: the commit alone does not identify a dirty tree.
  trackedDiffSha256:createHash('sha256').update(git(['diff','HEAD']) ?? '').digest('hex'),
  implementationSha256:implementation === null ? null : createHash('sha256').update(JSON.stringify(implementation)).digest('hex'),
  implementationFiles:implementation?.length ?? 0,
  node:process.version, platform:process.platform, arch:process.arch,
  passed, results,
  excluded:['Rust execution/compilation','live providers','packaged desktop/GPU/accessibility',
    'crash/disk fault injection','large compressed media/resource profiling','dependency advisory scan'],
}, null, 2));
process.exitCode = passed ? 0 : 1;
