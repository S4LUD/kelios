// Header/IPC integration guards; actual draft state and history execute in Rust.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import vm from 'node:vm';
const read=path=>readFileSync(new URL('../'+path,import.meta.url),'utf8');
const chrome=read('src/app/components/window_chrome.rs'),field=read('src/app/components/project_name_editor.rs');
assert(chrome.includes('project_name_editor::ProjectNameEditor'));
assert(read('src/app/components/workspace_switcher.rs').includes('workspace.set("editor-direct".into())'),'Projects enter the direct editor route');
assert(read('src/app.rs').includes('window_chrome::shows_project_name(&workspace.read())'),'The real titlebar must use the tested route predicate');
assert(chrome.includes('workspace.starts_with("editor")&&workspace!="editor-opening"'),'Both editor routes must show the field; only the loading shell hides it');
assert(field.includes('Key::Enter')&&field.includes('Key::Escape')&&field.includes('event.is_composing()'));
assert(!field.includes('onblur:'),'Focusing/blurring a filename must not mutate files');
for(const event of ['onmousedown','onpointerdown','ondoubleclick'])assert(field.includes(`${event}:move |event|event.stop_propagation()`));
const css=read('assets/recorder/00-shell.css');
assert.match(css,/\.app-project-name \{[^}]*left:50%;[^}]*transform:translateX\(-50%\);[^}]*width:max-content;[^}]*max-width:min\(420px,calc\(100% - 300px\)\)/);
assert.match(css,/\.app-project-name button\.app-project-name-display \{[^}]*gap:8px;[^}]*width:auto;[^}]*font-size:14px;/);
assert.match(css,/\.app-project-name input \{[^}]*-webkit-app-region:no-drag;/);
assert(field.includes('if editing() {')&&field.includes('Cancel renaming'),'Only edit mode exposes the input and explicit save/cancel');
const action=read('src/app/features/editor/project_name.rs');
assert(action.indexOf('wait_for_editor_edits().await')<action.indexOf('invoke("rename_editor_project"'));
assert(action.includes('same_project(session.peek().as_ref(),&expected)'));
assert(action.includes('"expectedRevision":revision'));
assert(action.includes('rebind_renamed_project'));
const native=read('src-tauri/src/app/commands/editor_mutation/project_files.rs');
assert(native.indexOf('expected_revision!=current.edit_revision')<native.indexOf('std::fs::rename(&source'));
assert(native.includes('Finish or cancel the export'));
assert(native.includes('rename_project(&current.output_path'));
assert(native.includes('std::fs::rename(&destination, &source)'),'A failed manifest save must roll the rename back');
console.log('PASS: centered non-drag header editor, explicit save/cancel, queue and stale-owner guards, export protection and rollback/history wiring.');

// Outside pointer/focus dismissal must leave Save/Cancel and other app actions
// alone, and remove both listeners when the edit field unmounts.
const handlers=new Map(),sent=[];let receive;
const inside={};const root={isConnected:true,contains:target=>target===inside};
const document={getElementById:()=>({closest:()=>root}),
  addEventListener:(type,fn,capture)=>{assert.equal(capture,true);handlers.set(type,fn);},
  removeEventListener:(type,fn,capture)=>{assert.equal(capture,true);assert.equal(handlers.get(type),fn);handlers.delete(type);}};
const task=vm.runInNewContext(`(async()=>{${read('assets/project-name-dismiss.js')}\n})()`,{
  document,dioxus:{send:message=>sent.push(message),recv:()=>new Promise(resolve=>receive=resolve)},
});
const send=async value=>{receive(value);await new Promise(resolve=>setImmediate(resolve));};
const event=target=>({target,preventDefault(){throw Error('Must not block the clicked control');},stopPropagation(){throw Error('Must not stop outside events');}});
handlers.get('pointerdown')(event(inside));handlers.get('focusin')(event(inside));assert.deepEqual(sent,[]);
await send({busy:true});handlers.get('pointerdown')(event({}));assert.deepEqual(sent,[]);
await send({busy:false});handlers.get('pointerdown')(event({}));handlers.get('focusin')(event({}));assert.deepEqual(sent,[true],'Dismiss once without consuming the outside interaction');
await send({busy:true});await send({busy:false});handlers.get('focusin')(event({}));assert.deepEqual(sent,[true,true],'Keyboard focus outside also dismisses after a protected save ends');
await send({stop:true});await task;assert.equal(handlers.size,0);
assert(field.includes('NameOutsideDismiss {busy:state.busy,on_dismiss:dismiss}'));
console.log('PASS: outside clicks/focus dismiss once, internal controls remain active, saving is protected, and listeners clean up.');
