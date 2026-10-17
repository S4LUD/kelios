import {readEditorChatSources} from './read-editor-panel-sources.mjs';
// Offline UI contract guards. These do not establish rendered desktop QA.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
const source=readEditorChatSources();
const review=source.slice(source.indexOf('if plan.is_some()'),source.indexOf('div {class:"editor-ai-chat-composer"'));
for(const forbidden of ['Native review — not model claims','Affected tracks:','Canvas: {:?}','change.target','change.before','accepted_review','r#type:"checkbox"'])
  assert(!review.includes(forbidden),`technical review UI must not expose ${forbidden}`);
assert(review.includes('review_summary(&r,base_time)'));
assert(review.includes('Apply changes')&&review.includes('"Preview"'));
assert(review.includes('Discard proposed changes'));
const apply=source.slice(source.search(/let apply_changes\s*=/),source.indexOf('let (send, retry)'));
assert(apply.includes('approvalToken')&&apply.includes('revision(session)'));
assert(!apply.includes('accepted_review'),'Apply click itself authorizes the reviewed proposal');
console.log('Review UI guards passed: plain-language summary, simple controls, no technical checkbox, native approval preserved.');
