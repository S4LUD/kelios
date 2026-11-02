// Optional full-WASM interaction regression. Native commands are deterministic
// in-memory doubles: this never creates projects in the user's library.
// Build the UI first, then pass the generated web/public directory if needed.
import assert from 'node:assert/strict';
import {readFileSync, mkdirSync} from 'node:fs';
import {createServer} from 'node:http';
import {createRequire} from 'node:module';
import {resolve, extname, sep} from 'node:path';
import {fileURLToPath} from 'node:url';
import {spawnSync} from 'node:child_process';
import {exerciseLiveTranscriptUI} from './test-live-transcript-ui.mjs';
import {exerciseAiWorkflows} from './test-ai-workflows-ui.mjs';
import {exerciseAiChatStreaming} from './test-ai-chat-streaming-ui.mjs';
import {exerciseCaptionFit} from './test-caption-fit-ui.mjs';
const require = createRequire(import.meta.url);
const {chromium} = require(process.env.KELIOS_PLAYWRIGHT_MODULE || 'playwright');
const aiOnly=process.argv.includes('--ai-workflows-only');
const chatOnly=process.argv.includes('--ai-chat-streaming-only');
const fitOnly=process.argv.includes('--caption-fit-only');
const menusOnly=process.argv.includes('--track-menu-only');
const spacingOnly=process.argv.includes('--track-spacing-only');
const guidesOnly=process.argv.includes('--guides-only');
const liveOnly=process.argv.includes('--live-transcript-only');
const captionsOnly=process.argv.includes('--caption-scrub-only');
const mediaOnly=process.argv.includes('--media-library-only');
const transitionsOnly=process.argv.includes('--transition-selection-only');
const pausesOnly=process.argv.includes('--timeline-pauses-only');
const canvasCaptionsOnly=process.argv.includes('--caption-canvas-only');
const root = resolve(process.argv[2] || fileURLToPath(new URL('../target/dx/kelios-ui/debug/web/public', import.meta.url)));
const loader = readFileSync(resolve(root, 'wasm/kelios-ui.js'), 'utf8');
assert.equal((loader.match(/^__wbg_init\(\{module_or_path:/gm) || []).length, 1,
  'Use a completed build; concurrent dx builds can produce an invalid duplicate WASM loader.');
const mime = {'.wasm':'application/wasm', '.js':'text/javascript', '.css':'text/css', '.svg':'image/svg+xml', '.png':'image/png', '.html':'text/html'};
const server = createServer((request, response) => {
  const pathname = decodeURIComponent(new URL(request.url, 'http://localhost').pathname);
  const file = resolve(root, '.' + (pathname === '/' ? '/index.html' : pathname));
  if (!file.startsWith(root + sep)) { response.writeHead(403).end(); return; }
  try { response.setHeader('Content-Type', mime[extname(file)] || 'application/octet-stream'); response.end(readFileSync(file)); }
  catch { response.writeHead(404).end(); }
});
await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
let browser;
try {
  browser = await chromium.launch({channel:'msedge', headless:true});
  const page = await browser.newPage({viewport:{width:1280, height:800}});
  page.setDefaultTimeout(10_000);
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  page.on('console', message => { if (message.text().includes('panicked at')) errors.push(message.text()); });
  await page.route('https://fonts.googleapis.com/**', route => route.abort());
  await page.routeWebSocket('**/_dioxus*', () => {});
  await page.addInitScript(() => {
    const project = {schema_version:33, project_id:'Untitled project',
      timebase:{ticks_per_second:1_000_000}, duration_ticks:0,
      timeline_speed_milli:1000, frame_rate:{numerator:30, denominator:1}, assets:[],
      tracks:[{id:'track-screen', kind:'screen', name:'Video', muted:false, clips:[]}]};
    const session = {output_path:'C:/kelios-test/project', project, asset_paths:[],
      source_aspect_ratio:null, edit_revision:{session_id:'test', revision:'0'}, recovery_notice:null};
    if(localStorage.getItem('test-history-project')){
      session.output_path=localStorage.getItem('test-history-project');session.edit_revision.session_id='test-'+session.output_path;
    }
    window.openingTest = {session,created:0, opened:0, sessionReads:0, failOpen:false, edits:[],history:[],redo:[],storyRuntime:false,gpuRuntime:false,packRequests:[],voiceJob:null,voiceRequests:[],voiceCanceled:0,voiceApplied:0};
    window.openingTest.live={id:null,phase:'idle',created_ms:Date.now(),elapsed_ms:0,segments:[],total:0,partial_mic:'',partial_system:'',error:null,warning:null,visible:false,revision:0,mic_level:0,system_level:0,saved:true};
    window.openingTest.liveExports=[];
    if(location.hash==='#live-transcript')Object.assign(window.openingTest.live,{id:'meeting',phase:'listening',visible:true,
      segments:[{id:0,source:'system',start_ms:500,end_ms:2000,text:'Floating meeting transcript.'}]});
    window.openingTest.seedClips = (scrubCaptions=false) => {
      const canvas=document.createElement('canvas');canvas.width=96;canvas.height=64;
      const ctx=canvas.getContext('2d');ctx.fillStyle='red';ctx.fillRect(0,0,96,64);const red=canvas.toDataURL();
      ctx.fillStyle='blue';ctx.fillRect(0,0,96,64);const blue=canvas.toDataURL();
      project.duration_ticks=6_000_000;project.captions_enabled=true;
      project.assets=['red','blue','voice'].map(id=>({id,kind:id==='voice'?'audio':'image',relative_path:id+'.bin',duration_ticks:6_000_000}));
      const clip=(id,asset,start=0)=>({id,asset_id:asset,timeline_start_ticks:start,source_start_ticks:0,duration_ticks:2_000_000});
      project.tracks=[{id:'track-screen',kind:'screen',name:'Video',muted:false,clips:[clip('red-clip','red'),clip('blue-clip','blue',4_000_000)]},
        {id:'voice-track',kind:'audio',name:'Voice',muted:false,clips:[clip('voice-clip','voice')]}];
      project.transcripts=[{id:'captions',language:'en',source_track_id:null,segments:[{id:'line',start_ticks:0,end_ticks:2_000_000,linked_media:false,
        words:[{id:'word',text:'Hello',start_ticks:0,end_ticks:2_000_000}]}]}];
      if(scrubCaptions)project.transcripts[0].segments=[
        {id:'first',start_ticks:0,end_ticks:1_000_000,linked_media:false,words:[{id:'first-word',text:'First caption',start_ticks:0,end_ticks:1_000_000}]},
        {id:'second',start_ticks:1_000_000,end_ticks:2_000_000,linked_media:false,words:[{id:'second-word',text:'Second caption',start_ticks:1_000_000,end_ticks:2_000_000}]},
        {id:'third',start_ticks:4_000_000,end_ticks:6_000_000,linked_media:false,words:[{id:'third-word',text:'Third caption',start_ticks:4_000_000,end_ticks:6_000_000}]}];
      session.asset_paths=[{asset_id:'red',path:red},{asset_id:'blue',path:blue}];
      project.narration_guides={'voice':[{text:'First sentence.',start_ticks:0,end_ticks:1_000_000},
        {text:'Second sentence.',start_ticks:1_000_000,end_ticks:2_000_000}]};
    };
    window.openingTest.retimeVoice=()=>{
      const clip=project.tracks.find(track=>track.id==='voice-track').clips[0];
      Object.assign(clip,{timeline_start_ticks:2_000_000,source_start_ticks:500_000,
        source_duration_ticks:1_500_000,duration_ticks:1_000_000,speed_milli:1500});
    };
    window.openingTest.captionCanvas=(aspect,fit,padding,reels='standard')=>{
      session.source_aspect_ratio=1.5;
      project.output_canvas={aspect,background_rgb:0,padding_percent:padding,reels,
        ambient:{mode:'color',blur_percent:40,dim_percent:25},framing:{fit,x_percent:0,y_percent:100}};
      project.transcripts[0].segments[0].words[0].text='Canvas captions stay visible and wrap safely across portrait, square and padded video layouts.';
    };
    window.openingTest.seedMediaLibrary=()=>{
      const canvas=document.createElement('canvas');canvas.width=320;canvas.height=480;
      const ctx=canvas.getContext('2d');ctx.fillStyle='#35756a';ctx.fillRect(0,0,320,480);
      ctx.fillStyle='#f3cc79';ctx.beginPath();ctx.arc(160,150,70,0,Math.PI*2);ctx.fill();
      ctx.fillStyle='#fff';ctx.font='26px sans-serif';ctx.fillText('Portrait image',70,350);
      project.assets[0].display_name='Chapter 1 — Nico’s Little Secret, a very long imported image filename.png';
      project.assets[1].display_name='Nico’s Golden Village Day.png';
      session.asset_paths[0].path=canvas.toDataURL(); // no thumbnail: original-image fallback
      session.asset_paths[1].thumbnail_path=session.asset_paths[1].path;
      project.assets.push({id:'video',kind:'video',display_name:'Village scene.mp4',relative_path:'scene.mp4',duration_ticks:8_000_000});
      session.asset_paths.push({asset_id:'video',path:'missing-test-video.mp4',thumbnail_path:session.asset_paths[1].path});
    };
    window.openingTest.seedTransitionCut=()=>{
      project.duration_ticks=4_000_000;project.tracks[0].clips[1].timeline_start_ticks=2_000_000;
    };
    window.openingTest.seedPauseAudio=(video)=>{
      project.assets[0].kind='video';session.asset_paths[0].path=video;
      window.openingTest.trackSnapshot=()=>JSON.stringify(project.tracks);
      window.openingTest.shortenPauseFixture=()=>{project.tracks[0].clips=project.tracks[0].clips.slice(0,1);project.duration_ticks=2_000_000;};
      const rate=48000,frames=rate*2,data=new Uint8Array(44+frames*2),view=new DataView(data.buffer);
      const label=(at,text)=>{for(let i=0;i<text.length;i++)data[at+i]=text.charCodeAt(i);};
      label(0,'RIFF');view.setUint32(4,data.length-8,true);label(8,'WAVE');label(12,'fmt ');
      view.setUint32(16,16,true);view.setUint16(20,1,true);view.setUint16(22,1,true);view.setUint32(24,rate,true);
      view.setUint32(28,rate*2,true);view.setUint16(32,2,true);view.setUint16(34,16,true);label(36,'data');view.setUint32(40,frames*2,true);
      for(let i=0;i<frames;i++)view.setInt16(44+i*2,Math.round(Math.sin(i*2*Math.PI*440/rate)*4000),true);
      let binary='';for(const byte of data)binary+=String.fromCharCode(byte);
      session.asset_paths.push({asset_id:'voice',path:'data:audio/wav;base64,'+btoa(binary)});
    };
    const invoke = async (command, args) => {
      const plain=value=>value instanceof Map?Object.fromEntries([...value].map(([key,v])=>[key,plain(v)])):
        Array.isArray(value)?value.map(plain):value&&typeof value==='object'?Object.fromEntries(Object.entries(value).map(([key,v])=>[key,plain(v)])):value;
      args=plain(args);
      const state = window.openingTest;
      state.aiBegins ||= [];
      if(['get_editor_ai_chat_history','save_editor_ai_chat_history','export_editor_ai_chat_history','import_editor_ai_chat_history'].includes(command)){
        (state.chatCalls||=[]).push(command);
        if(args.sessionId!==session.edit_revision.session_id)return {ok:false,error:'Project changed'};
        const key='test-native-chat:'+session.output_path;
        let entries=JSON.parse(localStorage.getItem(key)||'[]');
        const merge=messages=>{for(const entry of messages){const index=entries.findIndex(old=>old[2].history_id===entry[2].history_id);if(index<0)entries.push(entry);else entries[index]=entry;}localStorage.setItem(key,JSON.stringify(entries));};
        if(command==='save_editor_ai_chat_history'){merge(args.messages);state.chatSaves=(state.chatSaves||0)+1;return {ok:true,data:null};}
        if(command==='export_editor_ai_chat_history'){state.chatExport={format:'kelios-chat-history',version:1,messages:entries};return {ok:true,data:true};}
        if(command==='import_editor_ai_chat_history'){if(!state.chatImport)return {ok:true,data:null};merge(state.chatImport.messages);}
        const end=args.before?entries.findIndex(entry=>entry[2].history_id===args.before):entries.length;
        return {ok:true,data:{messages:entries.slice(Math.max(0,end-128),end),has_earlier:end>128}};
      }
      if(command==='get_ai_edit_approval')return {ok:true,data:state.approvalMode||'review_first'};
      if(command==='set_ai_edit_approval'){state.approvalMode=args.mode;return {ok:true,data:args.mode};}
      if(command==='get_ai_connection')return {ok:true,data:{has_key:true,model:'test-model',state:'connection_verified',message:'',active_profile:'test-model',profiles:[{id:'test-model',name:'Local test',model:'test-model',config:{protocol:'compatible',endpoint:'https://example.invalid/chat',context_tokens:32768,output_tokens:4096}}]}};
      if(command==='save_ai_connection'){
        state.savedAiModels ||= [];state.savedAiModels.push(args);
        return {ok:true,data:{has_key:true,model:args.model,state:'configured',message:'',active_profile:'test-model',profiles:[{id:'test-model',name:args.name,model:args.model,config:args.config}]}};
      }
      if(['begin_ai_connection_test','test_ai_connection','cancel_ai_connection_test'].includes(command)){
        state.aiConnectionProbes=(state.aiConnectionProbes||0)+1;
        return {ok:false,error:'Saving must not test the provider.'};
      }
      if(command==='begin_ai_editor_request'){state.aiBegins.push(args);return {ok:true,data:'ai-'+state.aiBegins.length};}
      if(command==='run_ai_editor_request'){
        const complete=()=>({ok:true,data:{auto_apply:!!state.testAiProposal&&state.approvalMode==='auto_apply',request_id:args.requestId,message:state.testAiProposal?'The timeline edit is ready.':'The requested actions are ready.',thinking:'',
          proposal:state.testAiProposal?{proposal_id:'proposal-'+args.requestId,approval_token:'test-token',revision:{...session.edit_revision}}:null,
          workflows:state.aiWorkflows||[],workflow_revision:session.edit_revision}});
        if(state.holdAi)return await new Promise(resolve=>{
          state.pendingAi={requestId:args.requestId,
            complete:()=>{const result=complete();result.data.message=state.finalText||'Done.';result.data.thinking=state.finalThinking||'';result.data.tool_activity=state.finalActivity||[];result.data.response_rounds=state.finalRounds||[];if(result.data.response_rounds.length)result.data.response_rounds.at(-1).text=result.data.message;resolve(result);},
            fail:(error='Request canceled')=>resolve({ok:false,error})};
        });
        if(state.testVisualApproval){
          if(state.approvalMode==='auto_apply'){state.visualUploads=(state.visualUploads||0)+1;return complete();}
          return await new Promise(resolve=>{
            state.pendingVisual={requestId:args.requestId,approvalId:'approval-'+args.requestId,complete:()=>resolve(complete())};
            setTimeout(()=>state.emit('kelios-ai-stream',{request_id:args.requestId,sequence:'1',text:'',thinking:'',visual_approval:{id:state.pendingVisual.approvalId,description:'Send the selected video frames at timeline times 2.000s, 2.300s to your AI model?'}}),50);
          });
        }
        return complete();
      }
      if(command==='reply_ai_visual_approval'){
        state.visualReplies ||= [];state.visualReplies.push(args);
        if(args.allow)state.visualUploads=(state.visualUploads||0)+1;
        const pending=state.pendingVisual;state.pendingVisual=null;
        state.emit('kelios-ai-stream',{request_id:args.requestId,sequence:'2',text:'',thinking:'',visual_approval:null});
        pending.complete();return {ok:true,data:true};
      }
      if(command==='cancel_ai_editor_request'){state.pendingAi?.fail();return {ok:true,data:null};}
      if(command==='get_ai_proposal_review')return {ok:true,data:{changes:[{target:'/tracks/track-screen/clips/red-clip/timeline_start_ticks',field:'timeline_start_ticks',before:0,after:500000}],total:1,offset:0,before_duration:'6000000',after_duration:'6000000',generated_assets:0,before_canvas:null,after_canvas:null,affected_tracks:[['screen',1]]}};
      if(command==='get_ai_proposal_preview'){state.aiPreviews=(state.aiPreviews||0)+1;return {ok:true,data:session};}
      if(command==='apply_editor_proposal'){
        state.aiApplies ||= [];state.aiApplies.push(args);state.beforeAiEdit=JSON.parse(JSON.stringify(project));
        project.tracks[0].clips[0].timeline_start_ticks=500000;session.edit_revision.revision=String(Number(session.edit_revision.revision)+1);
        return {ok:true,data:{session,can_undo:true,can_redo:false,durable_receipt:true}};
      }
      if(command==='undo_ai_editor_proposal'){
        state.aiUndos ||= [];state.aiUndos.push(args);Object.assign(project,state.beforeAiEdit);session.edit_revision.revision=String(Number(session.edit_revision.revision)+1);
        return {ok:true,data:session};
      }
      if(command==='list_brand_presets'){state.presetReads=(state.presetReads||0)+1;return {ok:true,data:[]};}
      if(command==='import_editor_assets'){state.imports ||= [];state.imports.push(args);return {ok:false,error:'media import was canceled'};}
      if(command==='export_editor_voice_clip'){state.audioExports ||= [];state.audioExports.push(args);return {ok:true,data:{canceled:true,destination:null}};}
      state.bumpRevision=()=>{session.edit_revision.revision=String(Number(session.edit_revision.revision)+1);};
      if(command==='get_preferences')return {ok:true,data:{}};
      if(command==='save_preferences')return {ok:true,data:args.preferences};
      if(command==='get_notes_state')return {document:{text:'Notes UI reference.',fontSize:20,opacity:85},visible:false,revision:1};
      if(command==='save_notes')return {ok:true,data:{document:args.document,visible:false,revision:2}};
      if(command==='get_teleprompter_state')return {document:{script:'Teleprompter UI reference.',fontSize:42,speed:40,lineHeight:1.5,opacity:82,alignment:'left',mirrored:false},visible:false,playing:false,revision:1,resetRevision:0};
      if(command==='save_teleprompter')return {ok:true,data:{document:args.document,visible:false,playing:false,revision:2,resetRevision:0}};
      if(command==='get_live_transcript')return {ok:true,data:{...state.live,total:state.live.segments.length,segments:state.live.segments.slice(args.id===state.live.id?(args.after||0):0)}};
      if(command==='start_live_transcript'){Object.assign(state.live,{id:'meeting',phase:'preparing'});return {ok:true,data:'meeting'};}
      if(command==='control_live_transcript'){state.live.phase=args.action==='pause'?'paused':args.action==='resume'?'listening':'stopping';return {ok:true,data:null};}
      if(command==='show_live_transcript'){state.live.visible=args.visible;return {ok:true,data:null};}
      if(command==='export_live_transcript'){state.liveExports.push(args);return {ok:true,data:{path:state.liveExportPath||null}};}
      if(command==='list_live_transcripts')return {ok:true,data:[{id:'older-meeting',created_ms:Date.now()-3600000,segments:1}]};
      if(command==='open_live_transcript'){Object.assign(state.live,{id:args.id,phase:'stopped',partial_mic:'',partial_system:'',segments:[{id:0,source:'system',start_ms:0,end_ms:1000,text:'Earlier saved meeting — recovered.'}]});return {ok:true,data:null};}
      if(command==='list_audio_devices')return {ok:true,data:{inputs:[{id:'mic',name:'Test microphone'}],outputs:[{id:'speakers',name:'Test speakers'}]}};
      if(command==='start_native_editor_preview')return {ok:false,error:'Browser fixture uses the WebView preview.'};
      if(command==='get_editor_offline_pack_status'){state.packRequests.push(args);return {ok:true,data:{installed:args.packId==='voxcpm2-story'?state.storyRuntime:args.packId==='voxcpm2-gpu'?state.gpuRuntime:true,supported:true,download_bytes_hint:270000000,job:null}};}
      if(command==='get_editor_voice_devices')return {ok:true,data:[{index:0,name:'NVIDIA GeForce GTX 1660 Ti',total_mb:6144,free_mb:3000}]};
      if(command==='get_editor_narration_activity'){
        const request=state.voiceRequests.at(-1);
        const recipe=request?{text:request.text,start_ticks:request.startTicks,caption_track:request.captionTrackId,
          caption_segment:request.captionSegmentId,story:request.story,create_captions:request.createCaptions,voice:request.voice,voxcpm2:request.voxcpm2,reference_name:null}:null;
        return {ok:true,data:state.voiceJob?[{id:'voice-job',output_path:session.output_path,elapsed_seconds:12,status:state.voiceJob,recipe}]:[]};
      }
      if(command==='begin_editor_narration'){
        state.voiceRequests.push(args);state.voiceJob={state:'running',device:args.voxcpm2?.execution.device==='cpu'?'CPU':'CPU + NVIDIA GeForce GTX 1660 Ti · FP16',phase:'generating',section_total:2,section_completed:0,total:1,completed:0,error:null};
        return {ok:true,data:'voice-job'};
      }
      if(command==='get_editor_narration_status')return {ok:true,data:state.voiceJob};
      if(command==='cancel_editor_narration'){state.voiceCanceled++;state.voiceJob=null;return {ok:true,data:null};}
      if(command==='apply_editor_narration'){
        if(state.voiceApplyError)return {ok:false,error:'The target captions changed. Your finished audio was kept.'};
        state.voiceApplied++;state.voiceJob=null;
        project.assets.push({id:'generated',kind:'audio',generated:true,relative_path:'generated.wav',duration_ticks:2_000_000});
        project.tracks.push({id:'generated-track',kind:'audio',name:'Voiceover',muted:false,clips:[{id:'generated-clip',asset_id:'generated',timeline_start_ticks:0,source_start_ticks:0,duration_ticks:2_000_000}]});
        return {ok:true,data:{project,can_undo:true,can_redo:false}};
      }
      if(command==='get_editor_voxcpm_install_status')return {ok:true,data:{state:'ready',completed:0,total:0,elapsed_seconds:0,error:null,pack_id:'voxcpm2',file_index:0,file_count:0,bytes_per_second:0}};
      if (command === 'set_main_workspace') {
        document.documentElement.setAttribute('data-window-maximized', args.editor ? 'true' : 'false');
        return {ok:true};
      }
      if (command === 'create_editor_project') { state.created++; return {ok:true, data:session.output_path}; }
      if (command === 'open_editor_recording') {
        state.opened++;
        return state.failOpen ? {ok:false, error:'The test project is unavailable.'} : {ok:true};
      }
      if (command === 'get_editor_session') { state.sessionReads++; return session; }
      if(command==='get_editor_history_state')return {can_undo:state.history.length>0,can_redo:state.redo.length>0,undo:[],redo:[]};
      if(command==='undo_editor_edit'||command==='redo_editor_edit') {
        const from=command==='undo_editor_edit'?state.history:state.redo;
        const to=command==='undo_editor_edit'?state.redo:state.history;
        if(!from.length)return {ok:false,error:'No test history'};
        to.push(structuredClone(project));const previous=from.pop();
        for(const key of Object.keys(project))delete project[key];Object.assign(project,previous);
        return {ok:true,data:{project,can_undo:state.history.length>0,can_redo:state.redo.length>0}};
      }
      if (command === 'apply_editor_edit') {
        if(args.operation.type==='set_timeline_pause'&&state.pauseSaveError)return {ok:false,error:'Pause save failed. Try again.'};
        state.edits.push(args.operation);
        state.history.push(structuredClone(project));state.redo=[];
        if(args.operation.type==='fit_media_to_captions') {
          const op=args.operation,t=project.transcripts.find(t=>t.id===op.transcript_id);
          const start=t.segments.find(s=>s.id===op.first_segment_id).start_ticks,end=t.segments.find(s=>s.id===(op.last_segment_id||op.first_segment_id)).end_ticks;
          const track=project.tracks.find(t=>t.clips.some(c=>c.id===op.clip_id));
          for(const c of track.clips){const finish=c.timeline_start_ticks+c.duration_ticks;
            if(c.id===op.clip_id){c.timeline_start_ticks=start;c.duration_ticks=end-start;}
            else if(c.timeline_start_ticks<end&&finish>start){if(c.timeline_start_ticks<start)c.duration_ticks=start-c.timeline_start_ticks;else{c.timeline_start_ticks=end;c.duration_ticks=finish-end;}}
          }
        }
        else if(args.operation.type==='link_clips')project.linked_clips=[args.operation.ids];
        else if(args.operation.type==='set_timeline_pause'){
          project.timeline_pauses??=[];const pause=structuredClone(args.operation.pause);
          pause.at_ticks=Math.round(Math.round(pause.at_ticks*30/1e6)*1e6/30);
          pause.duration_ticks=Math.round(Math.max(1,Math.round(pause.duration_ticks*30/1e6))*1e6/30);
          const existing=project.timeline_pauses.findIndex(item=>item.id===pause.id);
          if(existing<0)project.timeline_pauses.push(pause);else project.timeline_pauses[existing]=pause;
          project.timeline_pauses.sort((a,b)=>a.at_ticks-b.at_ticks);
        }
        else if(args.operation.type==='remove_timeline_pause')project.timeline_pauses=project.timeline_pauses.filter(pause=>pause.id!==args.operation.id);
        else if(args.operation.type==='set_transitions'){
          project.tracks[0].clips.find(clip=>clip.id===args.operation.scope.from_clip_id).transition_out=args.operation.transition;
        }
        else if(args.operation.type==='append_asset_to_video_track'){
          project.tracks[0].clips.push({id:'library-added',asset_id:args.operation.asset_id,timeline_start_ticks:6_000_000,source_start_ticks:0,duration_ticks:2_000_000});
          project.duration_ticks=8_000_000;
        }
        else if(args.operation.type==='unlink_clips')project.linked_clips=[];
        else if(args.operation.type==='delete_selection') {
          const expected=['caption-segment:line','red-clip','voice-clip'];
          if(JSON.stringify([...args.operation.ids].sort())!==JSON.stringify(expected))return {ok:false,error:'Wrong test selection'};
          project.tracks=[{...project.tracks[0],clips:[project.tracks[0].clips.find(clip=>clip.id==='blue-clip')]}];
          project.transcripts=[];project.captions_enabled=false;project.linked_clips=[];
        }
        else return {ok:false,error:'Unexpected test operation'};
        return {ok:true,data:{project,can_undo:true,can_redo:false}};
      }
      if (command === 'list_editor_recordings') return {ok:true, data:state.created ? [{
        path:session.output_path, name:project.project_id, thumbnail_path:null,
        duration_s:0, track_count:1, size_bytes:0, load_error:null}] : []};
      if (command.startsWith('list_')) return [];
      if (command === 'take_completed_recording') return null;
      if (command === 'get_mic_level' || command === 'get_system_level') return 0;
      return {ok:true};
    };
    const listeners=new Map();
    window.openingTest.emit=(name,payload)=>{for(const callback of listeners.get(name)||[])callback({payload});};
    window.__TAURI__ = {core:{invoke, convertFileSrc:path => path},
      event:{listen:async (name,callback) => {if(!listeners.has(name))listeners.set(name,new Set());listeners.get(name).add(callback);return ()=>listeners.get(name).delete(callback);}}, window:{getCurrentWindow:() => ({label:'main'})}};
  });
  await page.goto(`http://127.0.0.1:${server.address().port}`, {waitUntil:'domcontentloaded'});
  if(liveOnly){
    const output=fileURLToPath(new URL('../target/ui-qa/',import.meta.url));mkdirSync(output,{recursive:true});
    await exerciseLiveTranscriptUI(page,output,errors);
  }else{
  await page.getByRole('button', {name:'Projects', exact:true}).click().catch(async error=>{
    console.error('Startup errors:',errors,'Body:',(await page.locator('body').innerText()).slice(0,1000));throw error;
  });
  await page.getByRole('button', {name:'New project', exact:true}).click();
  const ready = async () => {
    await page.locator('.editor-opening-shell').waitFor({state:'detached'});
    await page.getByRole('button', {name:'Import media', exact:true}).waitFor();
    assert.equal(await page.locator('.workspace-stage').getAttribute('inert'), null);
    // An actual click must reach the editor, and its state must change.
    await page.getByRole('button', {name:'Elements', exact:true}).click();
    await page.getByRole('button', {name:'Add blur region', exact:true}).waitFor();
    await page.getByRole('button', {name:'Media', exact:true}).click();
    await page.getByRole('button', {name:'Import media', exact:true}).waitFor();
  };
  await ready();
  assert.equal(await page.evaluate(() => window.openingTest.created), 1);
  const output = fileURLToPath(new URL('../target/ui-qa/', import.meta.url));
  mkdirSync(output, {recursive:true});
  if(!aiOnly&&!chatOnly&&!fitOnly&&!menusOnly&&!spacingOnly&&!guidesOnly&&!captionsOnly&&!mediaOnly&&!transitionsOnly&&!pausesOnly&&!canvasCaptionsOnly) {
  const reads = await page.evaluate(() => window.openingTest.sessionReads);
  // Let real background session polling republish unchanged empty projects.
  await page.waitForFunction(previous => window.openingTest.sessionReads >= previous + 3, reads);
  await page.getByRole('button', {name:'Back to projects', exact:true}).click();
  await page.getByRole('button', {name:'Open Untitled project', exact:true}).click();
  await ready();
  assert.equal(await page.evaluate(() => window.openingTest.created), 1, 'Reopen must reuse the saved project');
  await page.getByRole('button', {name:'Back to projects', exact:true}).click();
  await page.getByRole('button', {name:'New project', exact:true}).waitFor();
  await page.evaluate(() => {window.openingTest.failOpen = true;});
  await page.getByRole('button', {name:'Open Untitled project', exact:true}).click();
  await page.getByText('The test project is unavailable.', {exact:true}).waitFor();
  assert.equal(await page.locator('.workspace-stage').getAttribute('inert'), null);
  await page.evaluate(() => {window.openingTest.failOpen = false;});
  await page.getByRole('button', {name:'Open Untitled project', exact:true}).click();
  await ready();
  assert.deepEqual(errors, [], 'The complete app must not panic or throw during opening');
  await page.screenshot({path:resolve(output, 'empty-project-opened.png')});
  console.log('PASS: full WASM new-project opening, clickable editor, unchanged-session polling, reopen, and failed-open recovery/retry. Native commands mocked; live desktop window behavior remains separate.');
  }
  await page.evaluate(flag => window.openingTest.seedClips(flag),captionsOnly);
  if(spacingOnly)await page.evaluate(()=>{
    const p=window.openingTest.session.project;
    const triple=(prefix,asset)=>[[0,2_000_000],[2_000_000,2_000_000],[5_000_000,1_000_000]].map(([start,duration],i)=>({id:prefix==='main'&&i===0?'red-clip':prefix+'-'+i,asset_id:asset,timeline_start_ticks:start,source_start_ticks:0,duration_ticks:duration}));
    p.tracks[0].clips=triple('main','red');p.tracks[1].clips=triple('audio','voice');
    p.assets.push({...p.assets[0],id:'element',is_element:true});
    for(const [kind,asset] of [['media','red'],['microphone','voice'],['system_audio','voice'],['generated_voice','voice'],['sound_effects','voice'],['stickers','element']])p.tracks.push({id:'spacing-'+kind,kind,name:kind,muted:false,clips:triple(kind,asset)});
    p.transcripts[0].segments=[[0,2_000_000],[2_000_000,4_000_000],[5_000_000,6_000_000]].map(([start,end],i)=>({id:'spacing-caption-'+i,start_ticks:start,end_ticks:end,linked_media:false,words:[{id:'spacing-word-'+i,text:'Caption '+(i+1),start_ticks:start,end_ticks:end}]}));
    window.openingTest.beforeSpacing=JSON.stringify(p);window.openingTest.session.edit_revision.revision='1';
  });
  if(fitOnly)await page.evaluate(()=>{
    // Native mutation is mocked; the dialog preview uses the real Rust project implementation.
    const s=window.openingTest.session,p=s.project;
    p.duration_ticks=83_200_000;for(const a of p.assets)a.duration_ticks=p.duration_ticks;
    const template=p.tracks[0].clips[0];
    p.tracks[0].clips=[[0,7200000],[7200000,14560000],[14560000,18866000],[18866000,20546000],[20546000,23040000],[24610000,25914000],[28419999,31140000],[31140000,36420000],[36420000,48420000],[48420000,67779999]].map(([start,end],i)=>({...template,id:i?'media-'+(i+1):'red-clip',timeline_start_ticks:start,duration_ticks:end-start}));
    p.tracks[1].clips[0].duration_ticks=p.duration_ticks;
    p.transcripts[0].segments=[[0,3840000],[3840000,7200000],[7200000,14560000],[14560000,23040000],[23040000,29760000]].map(([start,end],i)=>({id:'fit-caption-'+(i+1),start_ticks:start,end_ticks:end,linked_media:false,words:[{id:'fit-word-'+i,text:'Caption '+(i+1),start_ticks:start,end_ticks:end}]}));
    s.edit_revision.revision='1';
  });
  if(mediaOnly)await page.evaluate(()=>window.openingTest.seedMediaLibrary());
  if(transitionsOnly)await page.evaluate(()=>window.openingTest.seedTransitionCut());
  if(pausesOnly){
    const movie=spawnSync(resolve('src-tauri/binaries/ffmpeg-x86_64-pc-windows-msvc.exe'),['-v','error','-f','lavfi','-i','testsrc2=size=96x64:rate=30:duration=2','-an','-c:v','libx264','-pix_fmt','yuv420p','-movflags','frag_keyframe+empty_moov','-f','mp4','pipe:1'],{maxBuffer:2*1024*1024});
    assert.equal(movie.status,0,movie.stderr?.toString());
    await page.evaluate(video=>window.openingTest.seedPauseAudio(video),'data:video/mp4;base64,'+movie.stdout.toString('base64'));
  }
  await page.locator('#timeline-clip-red-clip').waitFor();
  if(spacingOnly) {
    await page.locator('[id="caption-segment:spacing-caption-2"]').waitFor({state:'attached'});
    const rows=await page.locator('.timeline-lane').evaluateAll(lanes=>lanes.map(lane=>[...lane.querySelectorAll(':scope > .timeline-clip')].map(clip=>{
      const style=getComputedStyle(clip),rect=clip.getBoundingClientRect();return {left:rect.left,right:rect.right,before:style.getPropertyValue('--clip-selection-start').trim(),after:style.getPropertyValue('--clip-selection-end').trim(),guide:clip.classList.contains('timeline-story-cue')};
    })).filter(items=>items.length));
    const tracks=rows.filter(items=>!items[0].guide);assert.equal(tracks.length,9);
    for(const clips of tracks){
      assert.deepEqual(clips.map(c=>[c.before,c.after]),[['0px','2px'],['2px','0px'],['0px','0px']],'Every clip type uses the main media touching-edge gutter');
      assert(Math.abs(clips[0].right-clips[1].left)<0.1,'Logical bounds stay adjacent');
      assert(clips[2].left>clips[1].right,'Actual timing gaps are preserved');
    }
    assert(rows.some(items=>items[0].guide),'Narration guides are covered too');
    for(const clips of rows.filter(items=>items[0].guide))assert(clips.some(c=>c.before==='2px')&&clips.some(c=>c.after==='2px'));
    assert.equal(await page.evaluate(()=>JSON.stringify(window.openingTest.session.project)===window.openingTest.beforeSpacing),true,'Rendering gutters does not edit project timing');
    assert.deepEqual(errors,[]);console.log('PASS: common 4px touching gutters across main/overlay media, audio, microphone, system audio, generated voice, sound effects, elements, captions and narration guides; real gaps and project data unchanged. Actual WASM UI.');
  } else if(menusOnly) {
    const targets=['#timeline-clip-red-clip','#timeline-clip-voice-clip','[id="caption-segment:line"]'];
    for(const selector of targets)await page.locator(selector).click({modifiers:['Control']});
    await page.waitForFunction(()=>document.querySelectorAll('.timeline-clip.selected').length===3);
    for(const selector of targets){
      await page.evaluate(()=>document.addEventListener('contextmenu',event=>{window.lastMenuPoint={x:event.clientX,y:event.clientY};},{capture:true,once:true}));
      await page.locator(selector).click({button:'right'});
      const point=await page.evaluate(()=>window.lastMenuPoint);
      const menu=page.getByRole('menu',{name:'Selection actions',exact:true}).and(page.locator('[data-bubble-closing="false"]'));
      try{await menu.waitFor();}catch(error){console.log('Menu position failure',selector,await page.evaluate(()=>({selected:[...document.querySelectorAll('.timeline-clip.selected')].map(e=>e.id),menus:[...document.querySelectorAll('#editor-video-clip-menu,#editor-element-context-menu')].map(e=>({label:e.getAttribute('aria-label'),style:e.getAttribute('style'),text:e.textContent}))})));throw error;}
      await menu.evaluate(async element=>{await Promise.all(element.getAnimations().map(a=>a.finished.catch(()=>{})));});
      const rect=await menu.boundingBox(),view=page.viewportSize();
      const gap=Math.min(Math.abs(rect.y-(point.y+6)),Math.abs(rect.y+rect.height-(point.y-6)));
      assert(gap<2,`Menu stays 6px from ${selector}'s right-click, rather than using a fixed assumed height`);
      assert(rect.x>=11&&rect.y>=11&&rect.x+rect.width<=view.width-11&&rect.y+rect.height<=view.height-11,'Measured menu stays inside viewport');
      await page.screenshot({path:resolve(output,'track-menu-position-'+targets.indexOf(selector)+'.png')});
      await menu.press('Escape');await menu.waitFor({state:'hidden'});
    }
    assert.deepEqual(errors,[]);console.log('PASS: measured media/audio/caption multi-selection menus stay beside the pointer and inside the viewport. Actual WASM UI; native commands mocked.');
  } else if(fitOnly) {await exerciseCaptionFit(page,output,errors);
  } else if(chatOnly) {await exerciseAiChatStreaming(page,output,errors);
  } else if(aiOnly) {await exerciseAiWorkflows(page,output,errors);
  } else if(canvasCaptionsOnly) {
    const measure=async()=>page.locator('#editor-preview-caption').evaluate(caption=>{
      const canvas=caption.parentElement.getBoundingClientRect(),box=caption.getBoundingClientRect();
      return {width:canvas.width,height:canvas.height,font:parseFloat(getComputedStyle(caption).fontSize),
        left:box.left-canvas.left,right:canvas.right-box.right,bottom:canvas.bottom-box.bottom,captionHeight:box.height,
        parent:caption.parentElement.id,visible:getComputedStyle(caption).display!=='none'};
    });
    for(const [aspect,fit,padding,reels] of [['source','fit',0],['portrait','fit',20],['portrait','fill',0],['square','fill',20],['portrait','fill',0,'camera_bottom']]) {
      await page.evaluate(args=>window.openingTest.captionCanvas(...args),[aspect,fit,padding,reels]);
      await page.waitForFunction(aspect=>document.getElementById('editor-preview-canvas')?.dataset.canvasAspect===(aspect==='portrait'?'0.5625':aspect==='square'?'1':'1.5'),aspect);
      await page.waitForFunction(()=>document.getElementById('editor-preview-caption')?.textContent?.startsWith('Canvas captions'));
      await page.waitForFunction(()=>{const c=document.getElementById('editor-preview-canvas'),s=document.getElementById('editor-preview-caption');
        const r=c.getBoundingClientRect();return Math.abs(parseFloat(getComputedStyle(s).fontSize)-Math.min(r.width,r.height)*.05)<.05;});
      const box=await measure();
      assert.equal(box.parent,'editor-preview-canvas');assert(box.visible);
      assert(box.left>=box.width*.069&&box.right>=box.width*.069,JSON.stringify(box));
      assert(Math.abs(box.bottom-box.height*.05)<1,JSON.stringify(box));
      assert(box.captionHeight<box.height*.3,JSON.stringify(box));
    }
    await page.getByRole('button',{name:'Open fullscreen preview',exact:true}).click();
    await page.waitForFunction(()=>{const c=document.getElementById('editor-preview-canvas'),s=document.getElementById('editor-preview-caption');const r=c.getBoundingClientRect();
      return Math.abs(parseFloat(getComputedStyle(s).fontSize)-Math.min(r.width,r.height)*.05)<.05;});
    await page.setViewportSize({width:1000,height:700});
    await page.waitForFunction(()=>{const c=document.getElementById('editor-preview-canvas'),s=document.getElementById('editor-preview-caption');const r=c.getBoundingClientRect();
      return Math.abs(parseFloat(getComputedStyle(s).fontSize)-Math.min(r.width,r.height)*.05)<.05;});
    await page.screenshot({path:resolve(output,'caption-canvas-responsive.png')});
    assert.deepEqual(errors,[]);
    console.log('PASS: captions follow the canvas across portrait Fit/Fill, padding, square, Reels, fullscreen and window resizing. Actual WASM; native persistence mocked.');
  } else if(pausesOnly) {
    await page.waitForFunction(()=>{
      const video=document.querySelector('video[data-editor-video-active="true"]');
      return video?.src.startsWith('data:video/mp4')&&video.readyState>=2&&[...document.querySelectorAll('.editor-preview-audio')].some(audio=>audio.readyState>=2);
    });
    const original=await page.evaluate(()=>window.openingTest.trackSnapshot());
    await page.getByRole('button',{name:'Add timeline pause',exact:true}).click();
    const dialog=page.locator('#timeline-pause-dialog');await dialog.waitFor({state:'visible'});
    await dialog.getByRole('textbox',{name:'Pause position',exact:true}).fill('1');
    await dialog.getByRole('textbox',{name:'Pause duration',exact:true}).fill('0.6');
    await page.evaluate(()=>{window.openingTest.pauseSaveError=true;});
    await dialog.getByRole('button',{name:'Save pause',exact:true}).click();
    await dialog.getByRole('alert').getByText('Pause save failed. Try again.',{exact:true}).waitFor();
    assert.equal(await dialog.getByRole('textbox',{name:'Pause duration',exact:true}).inputValue(),'0.6','Failed saves retain the draft');
    await page.evaluate(()=>{window.openingTest.pauseSaveError=false;});
    await dialog.getByRole('button',{name:'Save pause',exact:true}).click();await dialog.waitFor({state:'hidden'});
    await page.locator('.timeline-pause-marker').waitFor();
    assert.equal(await page.locator('.timeline-pause-marker').count(),1);
    const pauseRow=await page.locator('.timeline-pause-row').boundingBox();
    const firstTrack=await page.locator('.timeline-track-row').first().boundingBox();
    assert(Math.abs(firstTrack.y-pauseRow.y-pauseRow.height)<1,'Pause side cells must not leave a blank normal-track-height strip or interrupt the playhead');
    assert.equal(await page.locator('.timeline-pause-row').evaluate(row=>getComputedStyle(row).borderBottomWidth),'0px');
    await page.getByRole('button',{name:'Compact tracks',exact:true}).click();
    await page.waitForFunction(()=>{
      const pause=document.querySelector('.timeline-pause-row').getBoundingClientRect();
      const track=document.querySelector('.timeline-track-row').getBoundingClientRect();
      return document.querySelector('.editor-timeline.compact')&&Math.abs(track.top-pause.bottom)<1;
    }).catch(async error=>{console.error(await page.locator('.timeline-grid').evaluate(grid=>[...grid.children].slice(0,10).map(el=>({tag:el.tagName,class:el.className,top:el.getBoundingClientRect().top,height:el.getBoundingClientRect().height,min:getComputedStyle(el).minHeight}))));
      console.error('Compact:',await page.locator('.editor-timeline').getAttribute('class'));throw error;});
    await page.getByRole('button',{name:'Compact tracks',exact:true}).click();
    await page.getByRole('button',{name:'Play preview',exact:true}).click();
    await page.waitForFunction(()=>document.getElementById('editor-video-preview')?.hasAttribute('data-timeline-hold'));
    await page.waitForFunction(()=>Number(document.getElementById('editor-video-preview')?.dataset.pauseOutputTime)>1.2);
    const held=await page.locator('#editor-video-preview').getAttribute('data-effect-time');
    assert(Math.abs(Number(held)-1)<.001);
    assert(await page.locator('.editor-preview-audio').count()>0,JSON.stringify({errors,media:await page.locator('audio,video').evaluateAll(elements=>elements.map(el=>({tag:el.tagName,class:el.className,paused:el.paused,at:el.currentTime}))),body:(await page.locator('body').innerText()).slice(-900)}));
    assert(await page.locator('.editor-preview-audio').evaluateAll(elements=>elements.every(audio=>audio.paused&&audio.muted)),'All audio is paused and muted during the hold');
    await page.getByRole('button',{name:'Pause preview',exact:true}).click();
    const stopped=await page.locator('#editor-video-preview').getAttribute('data-pause-output-time');
    await page.waitForTimeout(180);
    assert.equal(await page.locator('#editor-video-preview').getAttribute('data-pause-output-time'),stopped,'Manual pause preserves the remaining hold time');
    await page.getByRole('button',{name:'Play preview',exact:true}).click();
    await page.waitForFunction(()=>!document.getElementById('editor-video-preview')?.hasAttribute('data-timeline-hold'));
    await page.waitForFunction(()=>[...document.querySelectorAll('.editor-preview-audio')].some(audio=>!audio.paused&&!audio.muted));
    await page.getByRole('button',{name:'Pause preview',exact:true}).click();
    await page.locator('.timeline-pause-marker').click();await dialog.waitFor({state:'visible'});
    await dialog.getByRole('textbox',{name:'Pause position',exact:true}).fill('3');
    await dialog.getByRole('textbox',{name:'Pause duration',exact:true}).fill('0.3');
    await dialog.getByRole('button',{name:'Save pause',exact:true}).click();await dialog.waitFor({state:'hidden'});
    assert.match(await page.locator('.timeline-pause-marker').getAttribute('aria-label'),/00:03.000/);
    await page.getByRole('button',{name:'Undo last edit',exact:true}).click();
    await page.waitForFunction(()=>document.querySelector('.timeline-pause-marker')?.getAttribute('aria-label')?.includes('00:01.000'));
    await page.locator('.timeline-pause-marker').click();await dialog.waitFor({state:'visible'});
    await dialog.getByRole('button',{name:'Remove pause',exact:true}).click();await page.locator('.timeline-pause-marker').waitFor({state:'detached'});
    assert.equal(await page.evaluate(()=>window.openingTest.trackSnapshot()),original,'Pause edits must not rewrite media timing');
    assert.equal(await page.locator('#timeline-clip-red-clip').count(),1);assert.equal(await page.locator('#timeline-clip-blue-clip').count(),1);
    await page.evaluate(()=>window.openingTest.shortenPauseFixture());
    await page.locator('#timeline-clip-blue-clip').waitFor({state:'detached'});
    const addHold=async(position,duration)=>{
      await page.getByRole('button',{name:'Add timeline pause',exact:true}).click();await dialog.waitFor({state:'visible'});
      await dialog.getByRole('textbox',{name:'Pause position',exact:true}).fill(position);
      await dialog.getByRole('textbox',{name:'Pause duration',exact:true}).fill(duration);
      await dialog.getByRole('button',{name:'Save pause',exact:true}).click();await dialog.waitFor({state:'hidden'});
    };
    await addHold('0','0.2');await addHold('2','0.2');
    const ruler=await page.locator('#editor-timeline-ruler').boundingBox();
    await page.mouse.click(ruler.x+ruler.width*.95,ruler.y+ruler.height*.5);
    await page.getByRole('button',{name:'Play preview',exact:true}).click();
    await page.waitForFunction(()=>Number(document.getElementById('editor-video-preview')?.dataset.pauseOutputTime)>2.39&&!document.getElementById('editor-video-preview')?.hasAttribute('data-timeline-hold'));
    await page.getByRole('button',{name:'Play preview',exact:true}).click();
    await page.waitForFunction(()=>Number(document.getElementById('editor-video-preview')?.dataset.pauseOutputTime)<.2&&document.getElementById('editor-video-preview')?.hasAttribute('data-timeline-hold'));
    await page.getByRole('button',{name:'Pause preview',exact:true}).click();
    await page.waitForFunction(()=>{
      const video=document.querySelector('video[data-editor-video-active="true"]');
      // Fragmented H.264's first presentation timestamp includes two reorder
      // frames. The opening image must be decoded and the old canvas released.
      return video?.currentTime<.08&&!document.querySelector('#editor-preview-freeze-frame.visible');
    }).catch(async error=>{
      console.error(await page.evaluate(()=>({root:document.getElementById('editor-video-preview')?.dataset,
        media:[...document.querySelectorAll('video')].map(video=>({time:video.currentTime,seeking:video.seeking,ready:video.readyState,ended:video.ended,class:video.className,data:video.dataset})),
        freeze:document.getElementById('editor-preview-freeze-frame')?.outerHTML})));
      await page.screenshot({path:resolve(output,'timeline-pause-replay-error.png')});throw error;
    });
    await page.screenshot({path:resolve(output,'timeline-pause-controls.png')});
    assert.deepEqual(errors,[]);
    console.log('PASS: pause creation, failed-save drafts, real video/audio hold and resume, timing edits, Undo/removal, unchanged clips, end hold and replay through an opening hold. Actual WASM and media playback; native persistence mocked.');
  } else if(transitionsOnly) {
    await page.locator('#timeline-clip-red-clip').click({modifiers:['Control']});
    await page.locator('#timeline-clip-voice-clip').click({modifiers:['Control']});
    await page.waitForFunction(()=>document.querySelectorAll('.timeline-clip.selected').length===2);
    await page.getByRole('button',{name:'Add transition',exact:true}).click();
    await page.waitForFunction(()=>document.querySelectorAll('.timeline-clip.selected').length===0);
    const panel=page.getByRole('region',{name:'Transitions',exact:true});
    const fade=panel.locator('.editor-transition-card:has(canvas[data-transition-kind="fade"])');
    await fade.click();
    await page.waitForFunction(()=>window.openingTest.edits.some(edit=>edit.type==='set_transitions'));
    assert.equal(await page.evaluate(()=>window.openingTest.edits.at(-1).scope.from_clip_id),'red-clip');
    assert.equal(await page.locator('.timeline-clip.selected').count(),0,'Applying a transition must not reselect its source clip');
    await page.locator('#timeline-clip-blue-clip').click();
    await page.locator('.timeline-transition-marker.active').click();
    await page.waitForFunction(()=>document.querySelectorAll('.timeline-clip.selected').length===0);
    await panel.locator('.editor-transition-card:has(canvas[data-transition-kind="none"])').click();
    await page.waitForFunction(()=>window.openingTest.edits.filter(edit=>edit.type==='set_transitions').length===2);
    assert.equal(await page.evaluate(()=>window.openingTest.edits.at(-1).scope.from_clip_id),'red-clip');
    assert.equal(await page.evaluate(()=>window.openingTest.edits.at(-1).transition??null),null);
    assert.deepEqual(errors,[]);
    console.log('PASS: transition + clears mixed clip selection; applying/reopening/removing a transition retains the correct cut without selecting footage. Actual WASM; native persistence mocked.');
  } else if(mediaOnly) {
    const library=page.locator('.editor-media-library');
    await library.locator('.editor-asset-card').nth(2).waitFor();
    assert.equal(await library.locator('button.app-primary-action').count(),1,'Media import has one primary action');
    assert.equal(await library.locator('.editor-media-import-alternate button.app-primary-action').count(),0);
    assert(await library.locator('.editor-asset-card').first().evaluate(el=>getComputedStyle(el).borderTopWidth==='0px'));
    assert(await library.locator('.editor-asset-add').first().evaluate(el=>{
      const style=getComputedStyle(el);return style.borderTopWidth==='0px'&&style.backgroundColor==='rgba(0, 0, 0, 0)';
    }),'Add is a plain action without a border or background');
    const first=library.locator('.editor-media-thumbnail').first();
    assert((await first.boundingBox()).width>=200,'Thumbnails must be large enough to recognize');
    assert.equal(await first.locator('img').evaluate(img=>getComputedStyle(img).objectFit),'contain');
    await first.locator('img').evaluate(img=>img.decode());
    assert(await first.evaluate(el=>el.querySelector('img').getBoundingClientRect().height<=el.clientHeight+1),'Portrait thumbnails must fit within the preview, without hidden cropping');
    await first.click();
    const preview=page.locator('#media-asset-preview-dialog');
    await preview.waitFor({state:'visible'});
    await preview.locator('img').evaluate(img=>img.decode());
    assert.equal(await preview.locator('img').evaluate(img=>img.naturalHeight),480,'Enlarged preview uses the original image');
    assert.equal(await preview.locator('header').count(),0,'Media preview has no app header');
    assert.equal(await preview.evaluate(el=>getComputedStyle(el).padding),'0px');
    assert(await preview.evaluate(el=>{
      const bounds=el.getBoundingClientRect(),close=el.querySelector('button').getBoundingClientRect();
      return close.left>=bounds.left&&close.right<=bounds.right&&close.top>=bounds.top&&close.bottom<=bounds.bottom;
    }),'Close control stays inside the frameless preview');
    await page.screenshot({path:resolve(output,'media-enlarged-preview.png')});
    await preview.getByRole('button',{name:'Close dialog',exact:true}).click();
    await preview.waitFor({state:'detached'});
    await first.click();await preview.waitFor({state:'visible'});
    await page.mouse.click(10,10);await preview.waitFor({state:'detached'});
    await first.click();await preview.waitFor({state:'visible'});
    await page.keyboard.press('Escape');await preview.waitFor({state:'detached'});
    for(const width of [1920,1280,900]) {
      await page.setViewportSize({width,height:900});
      await library.locator('.editor-media-imports').scrollIntoViewIfNeeded();
      await page.screenshot({path:resolve(output,`media-library-${width}.png`)});
      const geometry=await library.evaluate(el=>({width:el.clientWidth,scroll:el.scrollWidth,children:[...el.querySelectorAll('button,.editor-asset-card')].map(node=>({class:node.className,width:node.getBoundingClientRect().width}))}));
      assert(geometry.scroll<=geometry.width+1,`Media controls must not overflow: ${JSON.stringify(geometry)}`);
    }
    await library.locator('.editor-asset-add').first().click();
    await page.waitForFunction(()=>window.openingTest.edits.some(edit=>edit.type==='append_asset_to_video_track'));
    assert.equal(await page.evaluate(()=>window.openingTest.edits.at(-1).asset_id),'red');
    assert.deepEqual(errors,[]);
    console.log('PASS: large uncropped thumbnails, borderless items/plain Add actions, frameless preview/inside close/outside dismissal/Escape, one primary import action, responsive layout, and timeline insertion. Actual WASM; native persistence mocked.');
  } else if(captionsOnly) {
    const ruler=await page.locator('#editor-timeline-ruler').boundingBox();
    const caption=page.locator('#editor-preview-caption');
    const moveTo=async seconds=>{
      await page.mouse.move(ruler.x+ruler.width*seconds/6,ruler.y+ruler.height*.5,{steps:4});
    };
    const shows=async text=>{
      await page.waitForFunction(expected=>{
        const caption=document.getElementById('editor-preview-caption');
        return caption?.textContent===expected&&getComputedStyle(caption).display!=='none';
      },text);
    };
    await moveTo(.5);await page.mouse.down();
    await shows('First caption');
    await moveTo(1.5);await shows('Second caption');
    await moveTo(3);await caption.waitFor({state:'hidden'});
    await moveTo(4.5);await shows('Third caption');
    await moveTo(1.5);await shows('Second caption');
    await moveTo(.5);await shows('First caption');
    await moveTo(1);await shows('Second caption');
    await page.mouse.up();await shows('Second caption');
    // Delay the decoder without changing the requested timeline clock.
    await page.evaluate(()=>{
      const video=document.createElement('video');video.id='scrub-busy-decoder';
      Object.assign(video.dataset,{editorVideoActive:'true',timelineStart:'0',timelineEnd:'6',sourceStart:'0'});
      Object.defineProperty(video,'seeking',{get:()=>true});
      video.hidden=true;document.body.append(video);
    });
    await moveTo(.5);await page.mouse.down();await shows('First caption');
    await moveTo(1.5);await shows('Second caption');
    assert(await page.locator('#scrub-busy-decoder').evaluate(video=>video.seeking));
    await page.mouse.up();await shows('Second caption');
    await page.locator('#scrub-busy-decoder').evaluate(video=>video.remove());
    await page.screenshot({path:resolve(output,'caption-scrub-preview.png')});
    assert.deepEqual(errors,[]);
    console.log('PASS: held-pointer scrubbing updates captions forward/backward over images and a busy decoder, clears caption/media gaps, respects exact boundaries, and retains the final caption on release. Actual WASM; native commands and decoder delay mocked.');
  } else {
  let selectMixed;
  if(!guidesOnly) {
  await page.locator('#timeline-clip-red-clip').click({modifiers:['Control']});
  await page.locator('#timeline-clip-voice-clip').click({modifiers:['Control']});
  await page.locator('[id="caption-segment:line"]').click({modifiers:['Control']});
  await page.locator('#timeline-clip-red-clip').click({button:'right'});
  await page.getByRole('menuitem',{name:'Link selected clips',exact:true}).click();
  await page.waitForFunction(()=>window.openingTest.edits.some(edit=>edit.type==='link_clips'));
  const ids=await page.evaluate(()=>window.openingTest.edits.find(edit=>edit.type==='link_clips').ids);
  assert.deepEqual(ids.sort(),['caption-segment:line','red-clip','voice-clip']);
  await page.locator('#editor-preview-content').click();
  await page.locator('#timeline-clip-voice-clip').click();
  await page.waitForFunction(()=>document.querySelectorAll('.timeline-clip.selected').length===3);
  await page.screenshot({path:resolve(output,'timeline-linked-selection.png')});
  await page.getByRole('button',{name:'Unlink selected clips',exact:true}).click();
  await page.waitForFunction(()=>document.querySelectorAll('.timeline-clip.selected').length===1);
  assert.equal(await page.evaluate(()=>window.openingTest.edits.at(-1).type),'unlink_clips');
  assert.deepEqual(errors,[]);
  await page.screenshot({path:resolve(output,'timeline-link-controls.png')});
  console.log('PASS: actual WASM Ctrl-selection of footage/audio/caption, right-click Link, persistent group selection from one member, and toolbar Unlink clearing the group selection. Edit persistence mocked; timing semantics have separate Rust tests.');
  selectMixed=async()=>{
    await page.locator('#editor-preview-content').click();
    for(const selector of ['#timeline-clip-red-clip','#timeline-clip-voice-clip','[id="caption-segment:line"]']) {
      await page.locator(selector).click({modifiers:['Control']});
    }
    await page.waitForFunction(()=>document.querySelectorAll('.timeline-clip.selected').length===3);
  };
  // Unlink collapses the selected group while its animated menu is retained.
  // Exercise every menu owner, including forwarded caption/audio callbacks.
  for(const selector of ['#timeline-clip-red-clip','#timeline-clip-voice-clip','[id="caption-segment:line"]']) {
    await selectMixed();
    await page.locator(selector).click({button:'right'});
    const activeMenu=()=>page.getByRole('menu',{name:'Selection actions',exact:true}).and(page.locator('[data-bubble-closing="false"]'));
    await activeMenu().getByRole('menuitem',{name:'Link selected clips',exact:true}).click();
    await page.getByRole('button',{name:'Unlink selected clips',exact:true}).waitFor();
    await page.locator(selector).click({button:'right'});
    await activeMenu().getByRole('menuitem',{name:'Unlink selected clips',exact:true}).click();
    await page.waitForFunction(()=>document.querySelectorAll('.timeline-clip.selected').length===1).catch(error=>{
      assert.deepEqual(errors,[],`Link/Unlink from ${selector} must not panic`);throw error;
    });
    await page.locator('[role="menu"][data-bubble-closing="true"]').waitFor({state:'detached'});
    assert.deepEqual(errors,[],`Link/Unlink from ${selector} must not call a dropped callback`);
  }
  console.log('PASS: repeated right-click Link/Unlink from media, audio and caption menus survives selection collapse and animated menu teardown without a WASM panic.');
  await selectMixed();
  for(const selector of ['#timeline-clip-red-clip','#timeline-clip-voice-clip','[id="caption-segment:line"]']) {
    await page.locator(selector).click({button:'right'});
    const menu=page.getByRole('menu',{name:'Selection actions',exact:true}).and(page.locator('[data-bubble-closing="false"]'));await menu.waitFor();
    assert.deepEqual((await menu.getByRole('menuitem').allTextContents()).map(text=>text.trim()).sort(),['Delete','Link']);
    await menu.getByRole('button',{name:/^Close clip/}).click();
  }
  await page.locator('[id="caption-segment:line"]').click({button:'right'});
  await page.getByRole('menu',{name:'Selection actions',exact:true}).and(page.locator('[data-bubble-closing="false"]')).getByRole('menuitem',{name:'Delete selected clips',exact:true}).click();
  for(const selector of ['#timeline-clip-red-clip','#timeline-clip-voice-clip','[id="caption-segment:line"]'])await page.locator(selector).waitFor({state:'detached'});
  await page.locator('#timeline-clip-blue-clip').waitFor();
  assert.equal(await page.evaluate(()=>window.openingTest.edits.filter(edit=>edit.type==='delete_selection').length),1,'One bulk delete, not one edit per clip');
  await page.getByRole('button',{name:'Undo last edit',exact:true}).click();
  for(const selector of ['#timeline-clip-red-clip','#timeline-clip-voice-clip','[id="caption-segment:line"]'])await page.locator(selector).waitFor();
  await selectMixed();
  await page.getByRole('button',{name:'Delete selected clips',exact:true}).click();
  await page.locator('#timeline-clip-red-clip').waitFor({state:'detached'});
  await page.getByRole('button',{name:'Undo last edit',exact:true}).click();
  await page.locator('#timeline-clip-red-clip').waitFor();
  assert.deepEqual(errors,[]);
  console.log('PASS: media/audio/caption right-click menus expose only shared actions for mixed selections; caption-menu and toolbar deletion each submit one batch; Undo restores the full selection and leaves unselected footage intact. Native responses mocked.');
  }
  const ruler=await page.locator('#editor-timeline-ruler').boundingBox();
  if(!guidesOnly) {
  await page.mouse.click(ruler.x+ruler.width*.5,ruler.y+ruler.height*.5);
  await page.waitForFunction(()=>{
    const root=document.getElementById('editor-video-preview');
    return Number(root?.dataset.effectTime)>2.8&&Number(root?.dataset.effectTime)<3.2
      &&!document.querySelector('#editor-preview-content > img.editor-preview-media, video[data-editor-video-active="true"]');
  });
  assert.equal(await page.getByText('Your timeline is empty',{exact:true}).count(),0,'A gap must not show the empty-project prompt');
  await page.screenshot({path:resolve(output,'timeline-blank-gap.png')});
  await page.getByRole('button',{name:'Play preview',exact:true}).click();
  await page.locator('img.editor-preview-media[data-clip-id="blue-clip"]').waitFor({state:'visible'});
  await page.getByRole('button',{name:'Pause preview',exact:true}).click();
  assert.deepEqual(errors,[]);
  console.log('PASS: actual WASM seek into a blank main-track gap, no retained frame or empty-project prompt, and playback resumes the next image at its own start.');
  }
  const secondCue=page.getByRole('button',{name:'Sentence 2: Second sentence.',exact:true});
  await secondCue.click();
  await page.waitForFunction(()=>document.querySelector('.timeline-story-cue.active')?.getAttribute('data-cue-start')==='1000000');
  const guideRow=page.locator('.timeline-story-guide-row');
  assert.equal(await guideRow.locator('.timeline-playhead-segment').count(),1,'Guide strip must not break the playhead line');
  const dragVoicePreview=async()=>{
    await page.locator('#editor-preview-content').click();
    const voice=page.locator('#timeline-clip-voice-clip');
    const box=await voice.boundingBox();
    const edits=await page.evaluate(()=>window.openingTest.edits.length);
    await page.keyboard.down('Alt');
    await page.mouse.move(box.x+box.width*.5,box.y+box.height*.5);
    await page.mouse.down();
    await page.mouse.move(box.x+box.width*.5+ruler.width/6,box.y+box.height*.5,{steps:6});
    await page.waitForFunction(()=>document.querySelector('.timeline-story-cue')?.getAttribute('data-cue-start')==='1000000');
    const cueBox=await page.locator('.timeline-story-cue').first().boundingBox();
    const movedBox=await voice.boundingBox();
    assert(Math.abs(cueBox.x-movedBox.x)<2,'Sentence guide must move with the audio before mouse release');
    assert.equal(await page.evaluate(()=>window.openingTest.edits.length),edits,'Live preview must not submit intermediate edits');
    await page.keyboard.up('Alt');
    await voice.dispatchEvent('pointercancel',{pointerId:1,pointerType:'mouse',isPrimary:true});
    await page.mouse.up();
    await page.waitForFunction(()=>document.querySelector('.timeline-story-cue')?.getAttribute('data-cue-start')==='0');
    assert.deepEqual(await page.evaluate(start=>window.openingTest.edits.slice(start),edits),[],'Canceled drag must not save an edit');
  };
  await dragVoicePreview();
  await guideRow.getByRole('button',{name:'Collapse sentence guides',exact:true}).click();
  await page.waitForFunction(()=>document.querySelector('.timeline-story-guide-row')?.classList.contains('collapsed'));
  assert((await guideRow.boundingBox()).height<=10,'Collapsed guides remain as a thin boundary strip');
  assert.equal(await guideRow.locator('.timeline-story-cue').count(),2,'Collapse preserves every sentence boundary');
  assert.equal(await guideRow.locator('.timeline-playhead-segment').count(),1);
  await dragVoicePreview();
  await page.screenshot({path:resolve(output,'sentence-guides-collapsed.png')});
  await page.locator('#timeline-clip-voice-clip').click({button:'right'});
  await page.getByRole('menu',{name:'Audio clip actions',exact:true}).getByRole('menuitem',{name:'Expand sentence guides',exact:true}).click();
  await page.waitForFunction(()=>!document.querySelector('.timeline-story-guide-row')?.classList.contains('collapsed'));
  assert((await guideRow.boundingBox()).height>=25);
  await page.screenshot({path:resolve(output,'sentence-guides-expanded.png')});
  assert.deepEqual(errors,[]);
  console.log('PASS: continuous playhead through sentence guides; real-time expanded/collapsed audio drag previews, cancellation, and audio-menu expansion.');
  await page.evaluate(()=>window.openingTest.retimeVoice());
  await page.waitForFunction(()=>document.querySelector('.timeline-story-cue')?.getAttribute('data-cue-start')==='2000000');
  assert.equal(await secondCue.getAttribute('data-cue-start'),'2333333');
  assert.equal(await secondCue.getAttribute('data-cue-end'),'3000000');
  await secondCue.click();
  await page.waitForFunction(()=>document.querySelector('.timeline-story-cue.active')?.getAttribute('data-cue-start')==='2333333');
  assert.deepEqual(errors,[]);
  console.log('PASS: real sentence-guide rendering, click-to-seek/current-sentence highlight, and source-clock guide projection after audio move, trim and speed changes.');
  if(!guidesOnly) {
  await page.getByRole('button',{name:'Audio',exact:true}).click();
  await page.getByRole('button',{name:'Create voiceover',exact:true}).click();
  const dialog=page.locator('#create-voice-dialog');
  await dialog.getByRole('button',{name:'Voice engine',exact:true}).click();
  await dialog.getByRole('option',{name:'VoxCPM2 · Multilingual',exact:true}).click();
  await dialog.getByRole('button',{name:'Write text instead',exact:true}).click();
  const story=dialog.getByRole('checkbox',{name:'Story narration',exact:true});
  await story.waitFor();assert(await story.isChecked());
  assert(await dialog.getByRole('checkbox',{name:'Create captions',exact:true}).isChecked());
  await dialog.getByRole('textbox',{name:'Voiceover text',exact:true}).fill('A quiet evening. A gentle story.');
  await dialog.getByRole('region',{name:'Voiceover content',exact:true}).getByText('Runtime update only · Reuses your VoxCPM2 model',{exact:true}).waitFor().catch(async error=>{
    console.log('Voice dialog state:',await dialog.innerText(),await page.evaluate(()=>window.openingTest.packRequests));assert.deepEqual(errors,[]);throw error;
  });
  assert(await dialog.getByRole('button',{name:'Create voiceover',exact:true}).isDisabled(),'Story must require the updated runtime, not silently use the old worker');
  await story.uncheck();
  assert(await dialog.getByRole('button',{name:'Create voiceover',exact:true}).isDisabled(),'Turning off story mode must not bypass the corrected worker requirement');
  await story.check();
  await page.evaluate(()=>{window.openingTest.storyRuntime=true;});
  await page.waitForFunction(()=>!document.querySelector('#create-voice-dialog .app-primary-action[disabled]'));
  await dialog.getByRole('button',{name:'Close',exact:true}).click();
  await dialog.waitFor({state:'hidden'});
  assert.deepEqual(errors,[]);
  console.log('PASS: story defaults on and the corrected worker is required for story and independent narration.');
  await page.evaluate(()=>{window.openingTest.gpuRuntime=true;});
  await page.getByRole('button',{name:'Create voiceover',exact:true}).click();
  await dialog.getByRole('button',{name:'Voice processing device',exact:true}).click();
  await dialog.getByRole('option',{name:'GPU',exact:true}).click();
  await dialog.getByRole('button',{name:'Write text instead',exact:true}).click();
  await dialog.getByRole('button',{name:'Voice generation GPU',exact:true}).getByText(/GTX 1660 Ti/).waitFor();
  assert(await dialog.getByRole('checkbox',{name:'Lower VRAM usage',exact:true}).isChecked());
  assert(await dialog.getByRole('button',{name:'Create voiceover',exact:true}).isEnabled(),'A 6 GB GPU must remain selectable');
  await page.screenshot({path:resolve(output,'voice-device-controls.png')});
  await dialog.getByRole('button',{name:'Create voiceover',exact:true}).click();
  const notice=page.getByRole('complementary',{name:'Background voice generation',exact:true});
  await page.waitForFunction(()=>window.openingTest.voiceRequests.length===1);
  await dialog.getByRole('button',{name:'Continue editing',exact:true}).waitFor({state:'visible'});
  assert.equal(await dialog.evaluate(d=>d.open),true,'Starting generation must keep its progress dialog open');
  await dialog.getByRole('button',{name:'Continue editing',exact:true}).click();
  await notice.waitFor();assert.equal(await dialog.evaluate(d=>d.open),false);
  await page.screenshot({path:resolve(output,'voice-background-progress.png')});
  assert.equal(await page.evaluate(()=>window.openingTest.voiceRequests.at(-1).voxcpm2.execution.device),'gpu');
  assert.equal(await page.evaluate(()=>window.openingTest.voiceRequests.at(-1).story),true);
  assert.equal(await page.evaluate(()=>window.openingTest.voiceRequests.at(-1).createCaptions),true);
  await page.getByRole('button',{name:'Elements',exact:true}).click();
  await page.getByRole('button',{name:'Add blur region',exact:true}).waitFor();
  await notice.getByRole('button',{name:'Details',exact:true}).click();
  await dialog.getByRole('button',{name:'Continue editing',exact:true}).click();
  assert.equal(await page.evaluate(()=>window.openingTest.voiceCanceled),0);
  await selectMixed();
  await page.getByRole('button',{name:'Link selected clips',exact:true}).click();
  await page.getByRole('button',{name:'Unlink selected clips',exact:true}).waitFor();
  assert.equal(await page.evaluate(()=>window.openingTest.voiceCanceled),0,'Editing must not cancel inference');
  await page.getByRole('button',{name:'Back to projects',exact:true}).click();
  await notice.getByRole('button',{name:'Open project',exact:true}).waitFor();
  assert.equal(await page.evaluate(()=>window.openingTest.voiceCanceled),0,'Navigation must not cancel inference');
  await page.evaluate(()=>{window.openingTest.voiceApplyError=true;window.openingTest.voiceJob.state='ready';});
  await notice.getByText('Voiceover ready',{exact:true}).waitFor();
  await notice.getByRole('button',{name:'Open project',exact:true}).click();
  await notice.getByRole('button',{name:'Add voiceover',exact:true}).waitFor();
  assert.equal(await page.evaluate(()=>window.openingTest.voiceApplied),0,'An application conflict must keep the finished job');
  await notice.getByRole('button',{name:'Details',exact:true}).click();
  await dialog.getByRole('button',{name:'Add voiceover',exact:true}).waitFor();
  assert.equal(await dialog.getByRole('textbox',{name:'Voiceover text',exact:true}).inputValue(),'A quiet evening. A gentle story.');
  assert.match(await dialog.getByRole('button',{name:'Voice engine',exact:true}).innerText(),/VoxCPM2/);
  assert(await dialog.getByRole('checkbox',{name:'Create captions',exact:true}).isChecked(),'Reattaching a background job restores its caption choice');
  await page.evaluate(()=>{window.openingTest.voiceApplyError=false;});
  await dialog.getByRole('button',{name:'Add voiceover',exact:true}).click();
  await page.locator('#timeline-clip-generated-clip').waitFor();
  assert.equal(await page.evaluate(()=>window.openingTest.voiceApplied),1);
  assert.equal(await page.evaluate(()=>window.openingTest.voiceCanceled),0);
  assert(await page.evaluate(()=>window.openingTest.edits.at(-1).type==='link_clips'));
  await page.getByRole('button',{name:'Audio',exact:true}).click();
  await page.getByRole('button',{name:'Create voiceover',exact:true}).click();
  await dialog.getByRole('button',{name:'Voice engine',exact:true}).click();
  await dialog.getByRole('option',{name:'VoxCPM2 · Multilingual',exact:true}).click();
  await dialog.getByRole('button',{name:'Write text instead',exact:true}).click();
  await dialog.getByRole('textbox',{name:'Voiceover text',exact:true}).fill('Retry this story.');
  await dialog.getByRole('button',{name:'Create voiceover',exact:true}).click();
  await dialog.getByRole('button',{name:'Continue editing',exact:true}).click();
  await notice.waitFor();
  await page.evaluate(()=>{Object.assign(window.openingTest.voiceJob,{state:'failed',error:'GPU ran out of memory.'});});
  await notice.getByRole('button',{name:'Retry on CPU',exact:true}).click();
  await page.waitForFunction(()=>window.openingTest.voiceRequests.at(-1).voxcpm2.execution.device==='cpu');
  await notice.getByRole('button',{name:'Cancel',exact:true}).click();
  await notice.waitFor({state:'detached'});
  assert.equal(await page.evaluate(()=>window.openingTest.voiceCanceled),1);
  assert.deepEqual(errors,[]);
  console.log('PASS: 6 GB GPU selection, background editing/linking, dialog hide/reopen, navigation and ready-job reattachment, one additive application, explicit CPU retry and cancel. Native lifecycle mocked.');
  }
  }
  }
} finally {
  if (browser) await browser.close();
  await new Promise(resolve => server.close(resolve));
}
