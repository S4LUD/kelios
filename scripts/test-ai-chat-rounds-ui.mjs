import assert from 'node:assert/strict';
import {resolve} from 'node:path';

export async function exerciseChatRounds(page,output) {
  const input=page.getByRole('textbox',{name:'Message the assistant'});
  const send=page.getByRole('button',{name:'Send message',exact:true});
  const response=page.getByRole('article',{name:'Assistant response in progress',exact:true});
  const previous=await page.evaluate(()=>window.openingTest.pendingAi?.requestId);
  await input.fill('Align the image with both captions.');await send.click();
  await page.waitForFunction(previous=>window.openingTest.pendingAi?.requestId!==previous,previous);
  let sequence=0;
  let expectedGroups=1;
  const rounds=[{id:0,text:'',thinking:'Read the caption timing.',tool_activity:[]}];
  const emit=async(tool=null,approval=null)=>{
    await page.evaluate(({rounds,tool,sequence,approval})=>{
      const state=window.openingTest,last=rounds.at(-1);
      state.finalRounds=rounds;state.finalThinking=rounds.map(r=>r.thinking).join('\n');
      state.emit('kelios-ai-stream',{request_id:state.pendingAi.requestId,sequence:String(sequence),text:last.text,
        thinking:state.finalThinking,tool_activity:[],response_rounds:rounds,active_tool:tool,visual_approval:approval});
    },{rounds,tool,sequence:++sequence,approval});
    await page.waitForFunction(count=>document.querySelectorAll('[aria-label="Assistant response in progress"] .editor-ai-round').length===count,expectedGroups);
  };
  await emit();
  const thinking=page.getByRole('status',{name:'Thinking',exact:true});await thinking.waitFor();
  await page.waitForFunction(()=>document.querySelector('.editor-ai-thinking-shimmer')?.getAnimations({subtree:true}).some(a=>a.animationName==='editor-ai-shimmer'&&typeof a.currentTime==='number'));
  await thinking.locator('.editor-ai-thinking-shimmer').evaluate(node=>{
    window.openingTest.sweepNode=node;window.openingTest.sweepAnimation=node.getAnimations({subtree:true}).find(a=>a.animationName==='editor-ai-shimmer');
  });
  for(let i=0;i<4;i++){rounds[0].thinking+=' More context.';await emit();}
  await page.waitForFunction(()=>document.querySelector('[aria-label="Assistant response in progress"] .editor-ai-activity')?.textContent.includes('More context.'));
  assert.equal(await thinking.locator('.editor-ai-thinking-shimmer').evaluate(node=>node===window.openingTest.sweepNode
    &&node.getAnimations({subtree:true}).includes(window.openingTest.sweepAnimation)),true,'Streaming tokens must not replace the label or restart its animation');
  rounds[0].tool_activity=[{name:'get_caption_segments',thinking_offset:Buffer.byteLength(rounds[0].thinking),finished:true}];
  await emit();
  await response.getByRole('status',{name:'Ran get_caption_segments',exact:true}).waitFor();
  assert.equal(await thinking.count(),0,'Completed tools must not be labelled Thinking');
  rounds.push({id:1,text:'',thinking:'',tool_activity:[]});await emit();
  await response.getByRole('status',{name:'Ran get_caption_segments',exact:true}).waitFor();
  rounds[1].thinking='Resolve the image duration without a user-facing response yet.';await emit();
  await thinking.waitFor();
  assert.equal(await response.locator('summary').count(),1,'Tool-only rounds stay in the same pending thinking block');
  assert.equal(await response.locator('.editor-ai-round-response').count(),0,'No invented response boundary');
  assert.equal(await thinking.locator('.editor-ai-thinking-shimmer').evaluate(node=>node===window.openingTest.sweepNode),true,'A tool-only round must not restart or replace the thinking label');
  await response.locator('[data-round-id="0"] summary').click();
  assert((await response.locator('[data-round-id="0"] .editor-ai-activity').innerText()).includes('Ran get caption segments'));
  rounds[1].text='The first two captions end at 7.2 seconds.';await emit();
  await thinking.waitFor({state:'detached'});
  expectedGroups=2;
  rounds.push({id:2,text:'',thinking:'Adjust the image to match that timing.',tool_activity:[]});await emit();await thinking.waitFor();
  assert((await response.locator('[data-round-id="0"] .editor-ai-round-response').innerText()).includes('7.2 seconds'));
  assert.equal(await response.getByRole('status',{name:'Thinking',exact:true}).count(),1);
  rounds[2].tool_activity=[{name:'adjust_clip_edge',thinking_offset:Buffer.byteLength(rounds[2].thinking),finished:false}];await emit('adjust_clip_edge');
  await response.getByRole('status',{name:'Running adjust_clip_edge',exact:true}).waitFor();
  await emit('adjust_clip_edge',{id:'status-test-permission',description:'Allow this requested edit?'});
  await response.getByRole('status',{name:'Waiting for approval',exact:true}).waitFor();
  assert.equal(await response.getByRole('status',{name:'Thinking',exact:true}).count(),0);
  await emit('adjust_clip_edge');
  await response.getByRole('status',{name:'Running adjust_clip_edge',exact:true}).waitFor();
  await response.locator('[data-round-id="2"] summary').click();
  rounds[2].tool_activity[0].finished=true;rounds[2].text='The image timing has validated.';await emit();
  expectedGroups=3;
  rounds.push({id:3,text:'',thinking:'Finish with the verified result.',tool_activity:[]});await emit();await thinking.waitFor();
  rounds[3].text='The first image is ready to cover both captions.';await emit();
  await thinking.waitFor({state:'detached'});
  await page.evaluate(()=>{const s=window.openingTest;s.finalText='The first image is ready to cover both captions.';s.pendingAi.complete();});
  const completed=page.getByRole('article',{name:'Assistant message',exact:true}).filter({hasText:'The first image is ready to cover both captions.'});
  await completed.waitFor();
  assert.deepEqual(await completed.locator('.editor-ai-round').evaluateAll(nodes=>nodes.map(n=>n.dataset.roundId)),['0','2','3']);
  for(const id of [0,2])assert.equal(await completed.locator(`[data-round-id="${id}"] details`).evaluate(n=>n.open),true);
  assert.equal(await completed.locator('[data-round-id="3"] details').evaluate(n=>n.open),false);
  assert.equal(await completed.locator('.editor-ai-tool-activity').count(),2);
  assert.equal(await completed.locator('.editor-ai-tool-activity').evaluateAll(nodes=>nodes.every(n=>!!n.closest('details'))),true,'Tools remain inside their own thinking block');
  await completed.scrollIntoViewIfNeeded();await page.screenshot({path:resolve(output,'ai-chat-response-rounds.png')});
}
