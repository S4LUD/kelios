// Source-wiring regressions follow the production module tree after extraction.
// This does not execute code or replace behavioral/desktop tests.
import {readFileSync} from 'node:fs';

function readModuleSources(path) {
  const seen=new Set();
  function visit(url) {
    if(seen.has(url.href))return '';
    seen.add(url.href);
    const source=readFileSync(url,'utf8');
    const children=[...source.matchAll(/^#\[path\s*=\s*"([^"]+)"\]\s*\r?\nmod\s+\w+\s*;/gm)]
      .map(match=>visit(new URL(match[1],url)));
    return [source,...children].join('\n');
  }
  return visit(new URL(path,import.meta.url));
}


export function readNativeSpeechSources() {
  return readModuleSources('../src-tauri/src/app/speech/mod.rs');
}

export function readEditorPanelSources() {
  return readModuleSources('../src/app/features/editor/editor_tools_panel.rs');
}

export function readEditorPreviewSources() {
  return readModuleSources('../src/app/features/editor/editor_preview.rs');
}

export function readEditorPlaybackSources() {
  return readModuleSources('../src/app/features/editor/editor_playback.rs');
}

export function readEditorTrackSources() {
  return readModuleSources('../src/app/features/editor/editor_timeline_tracks.rs');
}

export function readEditorTimelineSources() {
  return readModuleSources('../src/app/features/editor/editor_timeline.rs');
}

export function readEditorCommandSources() {
  return readModuleSources('../src/app/features/editor/editor_commands.rs');
}

export function readEditorChatSources() {
  return readModuleSources('../src/app/features/editor/editor_ai_chat.rs');
}

export function readEditorSelectionSources() {
  return readModuleSources('../src/app/features/editor/timeline_selection.rs');
}

export function readAppModelSources() {
  return readModuleSources('../src/app/state/models.rs');
}

export function readProjectEditSources() {
  return readModuleSources('../crates/kelios-project/src/edits.rs');
}

export function readProjectSchemaSources() {
  return readModuleSources('../crates/kelios-project/src/lib.rs');
}

export function readExportGraphSources() {
  return readModuleSources('../crates/kelios-encode/src/editor_export_graph.rs');
}

export function readAutoZoomSources() {
  return readModuleSources('../crates/kelios-project/src/auto_zoom.rs');
}

export function readNativeImportSources() {
  const root = new URL('../src-tauri/src/', import.meta.url);
  const registry = readFileSync(new URL('lib.rs', root), 'utf8');
  const modules = [...registry.matchAll(
    /^#\[path = "(app\/commands\/editor_import\/[^"\n]+\.rs)"\]\s*\r?\nmod\s+\w+;/gm,
  )].map(([, path]) => readFileSync(new URL(path, root), 'utf8'));
  if (!modules.length) throw new Error('Native import modules must remain registered');
  return [readFileSync(new URL('app/commands/editor_import.rs', root), 'utf8'), ...modules].join('\n');
}

export function readNativeNarrationSources() {
  const root = new URL('../src-tauri/src/', import.meta.url);
  const registry = readFileSync(new URL('lib.rs', root), 'utf8');
  const modules = [...registry.matchAll(
    /^#\[path = "(app\/commands\/editor_narration\/[^"\n]+\.rs)"\]\s*\r?\nmod\s+\w+;/gm,
  )].map(([, path]) => readFileSync(new URL(path, root), 'utf8'));
  if (!modules.length) throw new Error('Native narration modules must remain registered');
  return [readFileSync(new URL('app/commands/editor_narration.rs', root), 'utf8'), ...modules].join('\n');
}

export function readNativeProposalSources() {
  const root = new URL('../src-tauri/src/', import.meta.url);
  const registry = readFileSync(new URL('lib.rs', root), 'utf8');
  const modules = [...registry.matchAll(
    /^#\[path = "(app\/commands\/editor_proposals\/[^"\n]+\.rs)"\]\s*\r?\nmod\s+\w+;/gm,
  )].map(([, path]) => readFileSync(new URL(path, root), 'utf8'));
  if (!modules.length) throw new Error('Native proposal modules must remain registered');
  return [readFileSync(new URL('app/commands/editor_proposals.rs', root), 'utf8'), ...modules].join('\n');
}
