"""Opt-in real offline continuation acceptance, using synthetic speech only."""
import argparse
import json
from pathlib import Path
import subprocess
import sys
import time
import wave

parser=argparse.ArgumentParser()
parser.add_argument('--model',type=Path,required=True)
parser.add_argument('--output',type=Path,required=True)
parser.add_argument('--worker',type=Path)
parser.add_argument('--clone-from',type=Path,help='Synthetic acceptance output only; never a human recording')
parser.add_argument('--device',choices=['auto','cpu','gpu','hybrid'])
parser.add_argument('--gpu-index',type=int,default=0)
parser.add_argument('--full-vram',action='store_true')
args=parser.parse_args()
args.output.mkdir(parents=True,exist_ok=False)
request={'version':2,'model':str(args.model.resolve()),'output':str(args.output.resolve()),
    'options':{'mode':'narration','description':'Warm, gentle storyteller, steady pace'},
    'utterances':[{'text':'Hello, Monika. I can fix your little doll.','filename':'voice-0.wav'}]}
if args.device:
    request['options']['execution']={'device':args.device,'gpu_index':args.gpu_index,'low_vram':not args.full_vram}
if args.clone_from:
    import soundfile as sf
    from scipy.signal import resample_poly
    audio,rate=sf.read(args.clone_from,dtype='float32')
    assert rate==48000 and audio.ndim==1
    reference=args.output/'synthetic-reference.wav'
    sf.write(reference,resample_poly(audio[:rate*10],1,3),16000,subtype='PCM_16')
    request['options'].update(mode='clone',consent=True)
    request['reference']=str(reference.resolve())
    request['utterances'][0]['text']='The little doll waved. Monika smiled.'
path=args.output/'request.json';path.write_text(json.dumps(request),encoding='utf-8')
command=[str(args.worker),str(path.resolve())] if args.worker else [sys.executable,str(Path(__file__).with_name('voxcpm_worker.py')),str(path.resolve())]
started=time.monotonic();subprocess.run(command,check=True)
cues=json.loads((args.output/'story-cues.json').read_text())
with wave.open(str(args.output/'voice-0.wav'),'rb') as audio:
    assert audio.getframerate()==48000 and audio.getnchannels()==1
    assert audio.getnframes()==cues['total_samples'] and len(cues['cues'])==2
    assert cues['cues'][0]['end_samples']==cues['cues'][1]['start_samples']
    duration=audio.getnframes()/48000
assert 1<duration<40
print(json.dumps({'passed':True,'elapsed_seconds':round(time.monotonic()-started,2),'audio_seconds':duration,
    'sentences':len(cues['cues']),'excluded':['human listening review','speaker identity measurement']},indent=2))
