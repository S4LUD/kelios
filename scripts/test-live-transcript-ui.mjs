// Actual WASM/UI interactions; native capture, disk and window APIs are mocked.
import assert from 'node:assert/strict';
import {resolve} from 'node:path';
export async function exerciseLiveTranscriptUI(page,output,errors){
  await page.setViewportSize({width:500,height:640});
  const geometry=async()=>page.locator('.teleprompter-settings-page').evaluate(root=>{
    const header=root.querySelector('.teleprompter-settings-header'),card=root.querySelector('.teleprompter-script-card'),
      body=root.querySelector('.teleprompter-settings-content'),action=header.querySelector('.app-primary-action');
    return {headerHeight:header.getBoundingClientRect().height,headingSize:getComputedStyle(header.querySelector('h1')).fontSize,
      cardLeft:card.getBoundingClientRect().left,cardWidth:card.getBoundingClientRect().width,
      cardRadius:getComputedStyle(card).borderRadius,cardBackground:getComputedStyle(card).backgroundColor,
      bodyPadding:getComputedStyle(body).padding,actionHeight:action.getBoundingClientRect().height};
  });
  await page.getByRole('button',{name:'Open teleprompter',exact:true}).click();
  await page.getByRole('heading',{name:'Teleprompter',exact:true}).waitFor();
  const teleprompter=await geometry();
  await page.screenshot({path:resolve(output,'utility-teleprompter-reference.png')});
  await page.getByRole('button',{name:'Back to recorder',exact:true}).click();
  await page.getByRole('button',{name:'Open invisible notes',exact:true}).click();
  await page.getByRole('heading',{name:'Invisible notes',exact:true}).waitFor();
  const notes=await geometry();
  await page.screenshot({path:resolve(output,'utility-notes-reference.png')});
  await page.getByRole('button',{name:'Back to recorder',exact:true}).click();
  await page.getByRole('button',{name:'Open live transcript',exact:true}).click();
  await page.getByRole('heading',{name:'Live transcript',exact:true}).waitFor();
  const transcript=await geometry();
  assert.deepEqual(transcript,teleprompter,'Transcript must reuse the measured Teleprompter header, cards and actions');
  assert.deepEqual(transcript,notes,'Transcript must reuse the measured Notes header, cards and actions');
  await page.screenshot({path:resolve(output,'live-transcript-aligned.png')});
  await page.getByRole('button',{name:'Start',exact:true}).click();
  await page.getByText('Preparing speech model…',{exact:true}).waitFor();
  assert(await page.locator('.live-transcript-spinner').isVisible());
  await page.evaluate(()=>Object.assign(window.openingTest.live,{phase:'listening',partial_mic:'Welcome to the meeting.',elapsed_ms:1200,revision:1}));
  await page.getByText('Welcome to the meeting.',{exact:true}).waitFor();
  await page.evaluate(()=>{const live=window.openingTest.live;live.segments.push({id:0,source:'microphone',start_ms:200,end_ms:1200,text:'Welcome to the meeting.'});
    live.partial_mic='';live.partial_system='We have three topics today.';live.revision++;});
  await page.locator('.live-transcript-segment:not(.provisional)').getByText('Welcome to the meeting.',{exact:true}).waitFor();
  await page.getByRole('button',{name:'Pause',exact:true}).click();
  await page.getByRole('button',{name:'Resume',exact:true}).click();
  await page.getByRole('button',{name:'Show transcript',exact:true}).click();
  await page.getByRole('button',{name:'Hide',exact:true}).waitFor();
  await page.getByRole('button',{name:'Back to recorder',exact:true}).click();
  await page.locator('button.live-transcript-trigger.active').waitFor();
  await page.getByRole('button',{name:'Open live transcript',exact:true}).click();
  await page.getByText('We have three topics today.',{exact:true}).waitFor();
  await page.getByRole('button',{name:'Stop',exact:true}).click();
  await page.getByText('Finishing transcript…',{exact:true}).waitFor();
  await page.evaluate(()=>{const live=window.openingTest.live;live.segments.push({id:1,source:'system',start_ms:1300,end_ms:3000,text:'We have three topics today.'});
    live.partial_system='';live.phase='stopped';live.elapsed_ms=3200;live.revision++;});
  await page.getByRole('button',{name:'New transcript',exact:true}).waitFor();
  await page.getByRole('button',{name:'TXT',exact:true}).click(); // User cancels save dialog.
  await page.waitForFunction(()=>window.openingTest.liveExports.length===1);
  assert.equal(await page.getByRole('alert').count(),0,'Cancelling export is not an error');
  await page.evaluate(()=>{window.openingTest.liveExportPath='C:/transcripts/meeting.srt';});
  await page.getByRole('button',{name:'SRT',exact:true}).click();
  await page.getByText('Exported',{exact:true}).waitFor();
  await page.getByRole('button',{name:'Saved transcripts',exact:true}).click();
  await page.getByRole('option').first().click();
  await page.getByText('Earlier saved meeting — recovered.',{exact:true}).waitFor();
  assert.equal(await page.getByText('Welcome to the meeting.',{exact:true}).count(),0,'Opening a saved session replaces its predecessor');
  await page.screenshot({path:resolve(output,'live-transcript-main.png')});
  // Auxiliary windows mount the same transcript component without an app header.
  await page.goto(page.url().split('#')[0]+'#live-transcript');await page.reload();
  await page.setViewportSize({width:420,height:420});
  await page.locator('.live-transcript-overlay').waitFor();
  await page.getByText('Floating meeting transcript.',{exact:true}).waitFor();
  assert.equal(await page.locator('.app-titlebar').count(),0);
  const close=await page.getByRole('button',{name:'Hide transcript',exact:true}).boundingBox();
  assert(close.x+close.width>395,'The floating close icon stays at the right edge');
  await page.screenshot({path:resolve(output,'live-transcript-floating.png')});
  await page.getByRole('button',{name:'Hide transcript',exact:true}).click();
  await page.waitForFunction(()=>window.openingTest.live.visible===false);
  assert.equal(await page.evaluate(()=>window.openingTest.live.phase),'listening','Hiding must not stop transcription');
  assert.deepEqual(errors,[]);
  console.log('PASS: measured Notes/Teleprompter/Transcript header, card and action alignment; shared floating controls; preparing indicator, partial/final text, Pause/Resume, background navigation, Stop flush, saved-session replacement and export cancellation. Actual WASM; native lifecycle mocked.');
}
