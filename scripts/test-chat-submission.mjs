import {readEditorChatSources} from './read-editor-panel-sources.mjs';
// Source-level lifecycle guards; actual chat interaction remains desktop QA.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
const source=readEditorChatSources();
const send=source.slice(source.indexOf('let send = use_callback'),source.indexOf('let retry = use_callback'));
assert(send.includes('std::mem::take(&mut *draft)'), 'Send must clear the composer immediately');
assert(send.indexOf('std::mem::take(&mut *draft)')<send.indexOf('spawn(async move'), 'clear before async setup');
assert(!send.includes('let sent_instruction = instruction.peek().clone()'), 'async work must use the captured submission');
const finish=send.slice(send.lastIndexOf('if *owner_epoch.peek() == epoch'));
assert(!finish.includes('pending_message.set(String::new())'), 'failure cleanup must retain one retryable bubble');
const failure=send.slice(send.indexOf('Err(e) => {',send.indexOf('match response')),send.indexOf('if *owner_epoch.peek() == epoch',send.indexOf('match response')));
assert(!failure.includes('append_chat_message'), 'failed attempts must not enter successful conversation history');
assert(source.includes('"analysisGrant":null'), 'chat must not attach media after removal of the analysis UI');
assert.match(source,/failed_response.set\(Some\(\(text,\s*thinking\)\)\)/, 'received response must survive later failure');
assert(!source.includes('aria_label:"Retry failed message"'), 'do not add retry buttons inside user bubbles');
assert(!source.includes('if phase()!='), 'do not render redundant thinking/failed phase labels');
assert(source.includes('distinct_thinking('), 'deduplicate reasoning already included in response text');
console.log('Chat submission guards passed: immediate clear, captured text, retained failed bubble, no failed-history spam, no media attached.');
