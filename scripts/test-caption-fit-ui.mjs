import assert from 'node:assert/strict';
import {resolve} from 'node:path';

export async function exerciseCaptionFit(page,output,errors) {
  const before=await page.evaluate(()=>structuredClone(window.openingTest.session.project));
  const captions=page.locator('.timeline-caption-clip');
  await captions.nth(4).waitFor();
  assert.equal(await captions.nth(4).getAttribute('data-timeline-ordinal'),'5');
  const bounds=await captions.evaluateAll(nodes=>nodes.map(node=>({left:node.getBoundingClientRect().left,right:node.getBoundingClientRect().right,clip:getComputedStyle(node).clipPath})));
  assert(bounds.every(c=>c.clip!=='none'),'Caption paint has a visible boundary gutter');
  assert(Math.abs(bounds[0].right-bounds[1].left)<0.1,'The gutter must not change touching timing bounds');
  await page.locator('#timeline-clip-media-6').click({button:'right'});
  await page.getByRole('menuitem',{name:'Fit to captions…',exact:true}).click();
  const dialog=page.getByRole('dialog',{name:'Fit media to captions',exact:true});
  await dialog.waitFor();
  assert.match(await dialog.getByRole('button',{name:'First caption',exact:true}).innerText(),/Caption 5/);
  assert.match(await dialog.getByRole('button',{name:'Last caption',exact:true}).innerText(),/Caption 5/);
  await dialog.getByText('1 neighboring clip edge will be trimmed. Later media, audio and captions stay in place.',{exact:true}).waitFor();
  const adjust=dialog.getByRole('checkbox',{name:'Adjust neighboring edges',exact:true});
  await adjust.uncheck();await dialog.getByRole('alert').filter({hasText:'overlaps neighboring media'}).waitFor();
  assert.equal(await dialog.getByRole('button',{name:'Fit media',exact:true}).isDisabled(),true);
  await adjust.check();await page.locator('#editor-video-clip-menu').waitFor({state:'detached'});
  await page.screenshot({path:resolve(output,'fit-media-to-captions-dialog.png')});
  await dialog.getByRole('button',{name:'Fit media',exact:true}).click();
  await page.waitForFunction(()=>window.openingTest.edits.some(e=>e.type==='fit_media_to_captions'));
  const state=await page.evaluate(()=>({edit:window.openingTest.edits.at(-1),project:structuredClone(window.openingTest.session.project)}));
  assert.equal(state.edit.first_segment_id,'fit-caption-5');assert.equal(state.edit.last_segment_id,'fit-caption-5');
  assert.equal(state.edit.adjust_neighbors,true);
  assert.deepEqual(state.project.tracks[0].clips.slice(5,7).map(c=>[c.timeline_start_ticks,c.duration_ticks]),[[23040000,6720000],[29760000,1380000]]);
  assert.deepEqual(state.project.tracks[1],before.tracks[1]);assert.deepEqual(state.project.transcripts,before.transcripts);
  assert.equal(state.project.duration_ticks,before.duration_ticks);
  await page.getByRole('button',{name:'Undo last edit',exact:true}).click();
  await page.waitForFunction(()=>window.openingTest.session.project.tracks[0].clips[5].timeline_start_ticks===24610000);
  assert.deepEqual(errors,[]);
  console.log('PASS: actual WASM caption fit preview, real overlap feedback, safe manual action, caption paint gutter with unchanged timing, and Undo. Native persistence mocked.');
}
