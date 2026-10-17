import {readRecorderCssSources} from './read-recorder-css-sources.mjs';
// Source wiring guards complement Rust readiness/lifecycle tests; they do not
// establish visual frame pacing of a packaged Windows app.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
const read=p=>readFileSync(new URL('../'+p,import.meta.url),'utf8');
const workspace=read('src/app/components/workspace_switcher.rs');
assert(workspace.indexOf('transition.set(WorkspaceTransition::PreparingEditor)')<workspace.indexOf('wait_for_editor_presentation().await'));
assert(workspace.indexOf('wait_for_editor_presentation().await')<workspace.indexOf('transition.set(WorkspaceTransition::RevealingEditor)'));
assert.match(workspace,/video\.ready_state\(\)>=2&&!video\.seeking\(\)/);
assert.match(workspace,/elapsed>=2_000\.0/,'Slow or missing media must not strand the app hidden');
const css=readRecorderCssSources();
assert.match(css,/\.workspace-stage\.is-preparing-editor[^}]*opacity:0 !important/);
assert.match(css,/\.workspace-stage\.is-revealing-editor[^}]*transform:none[^}]*animation:workspace-editor-reveal/,'Editor opening fades only; transforming a fixed-position workspace breaks layout');
assert.match(read('src/app.rs'),/inert:workspace_transition\(\)\.inert_attribute\(\)/);
assert.match(workspace,/matches!\(self, Self::OpeningEditor \| Self::PreparingEditor \| Self::RevealingEditor\)\.then_some\(""\)/,'Inactive interaction locks must omit the presence-based HTML inert attribute');
const staged=workspace.slice(workspace.indexOf('pub(super) fn open_project_in_editor('),workspace.indexOf('async fn configure_workspace('));
assert(staged.indexOf('WorkspaceTransition::OpeningEditor')<staged.indexOf('spawn_workspace_transition('),'Show shell synchronously on click');
assert.match(staged,/prepare_editor_in_parallel\([\s\S]*load_editor_recording\(path\),[\s\S]*configure_workspace\(true/,'Decode and resize must overlap');
assert(staged.indexOf('wait_for_editor_window().await')<staged.indexOf('initial_session.set(Some(session))'),'Mount data-dependent components after bounds settle');
assert.match(staged,/Err\(message\)[\s\S]*configure_workspace\(false, "projects"[\s\S]*workspace.set\("projects".into\(\)\)[\s\S]*error.set/,'Failure must restore Projects and expose the error');
const app=read('src/app.rs');
assert.match(app,/workspace_switcher::EditorOpeningShell/);
assert.match(app,/if workspace.read\(\).as_str\(\)=="editor-opening"[\s\S]*else if workspace.read\(\).starts_with\("editor"\)/,'Opening shell must not mount EditorWindow effects');
assert.match(read('src/app/screens/projects_screen.rs'),/if busy\(\) \|\| transition\(\)!=WorkspaceTransition::Idle/);
console.log('PASS: ready-before-reveal sequencing, bounded preparation, opacity-only entry, interaction guard and duplicate-open guard. Desktop frame pacing remains manual QA.');
