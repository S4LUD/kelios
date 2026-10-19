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

const projects=read('src/app/screens/projects_screen.rs');
const selection=read('src/app/components/project_selection.rs');
const projectCss=read('assets/project_picker.css');
assert(projects.includes('class: "projects-workspace-titlebar"'));
assert(projects.includes('toolbar_only: true'));
assert(projects.includes('visible: selecting()'),'Checkboxes stay mounted while selection mode animates');
assert(selection.indexOf('class: "projects-selection-reveal"')<selection.indexOf('if let Some(items) = pending.read().as_ref()'),
  'Bulk-delete confirmation remains outside the animated toolbar');
assert.match(projectCss,/\.projects-selection-reveal\s*\{[^}]*grid-template-rows:\s*0fr[^}]*transition:/);
assert.match(projectCss,/\.projects-selection-reveal\[data-open="true"\]\s*\{[^}]*grid-template-rows:\s*1fr/);
assert(!projectCss.includes('.projects-workspace-header.has-selection .projects-workspace-actions'),
  'Selection must not reparent/reorder actions inside a wrapping title row');
assert(!projects.includes('Loading projects'), 'Projects loading feedback belongs only in the refresh icon');
assert.match(projects,/if recordings.read\(\).is_empty\(\)\s*\{[\s\S]*if initialized\(\)\s*\{[\s\S]*No recordings yet/,
  'The empty-library message must wait for the first response');
assert.match(projects,/class: "projects-refresh", "data-refreshing": loading\(\).to_string\(\)/);
assert.match(projects,/class: "project-picker-content", aria_busy: loading\(\)/);
assert.match(projectCss,/\.projects-refresh\[data-refreshing="true"\] svg\s*\{[^}]*animation:/);
assert(!/if (?:!?loading\(\)|!?initialized\(\))[^\n]*\{\s*div \{ class: "project-picker-grid"/.test(projects),
  'Refreshing must keep existing library cards mounted');
assert(projects.includes('if *recordings.peek() != entries'),'Identical refresh results must preserve the card list');
assert(projects.indexOf('recordings.set(entries)')<projects.indexOf('sleep_ms(project_refresh_feedback_delay'),
  'Publish data before waiting for minimum button feedback');
console.log('PASS: anchored Projects title, persistent sliding selection controls, reduced-motion styles and retained refresh content. Layout pixels remain a separate test.');
