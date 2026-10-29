"""Real PCM/checkpoint tests with a deterministic fake TTS, not voice quality."""
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest
import wave
import numpy as np

spec=importlib.util.spec_from_file_location('worker',Path(__file__).with_name('voxcpm_worker.py'))
worker=importlib.util.module_from_spec(spec);spec.loader.exec_module(worker)

class Tensor:
    def __init__(self,array): self.array=array
    def squeeze(self,_): return self
    def cpu(self): return self
    def numpy(self): return self.array

class TTS:
    def __init__(self): self.calls=[]
    def build_prompt_cache(self,**kwargs):
        result={}
        if 'reference_wav_path' in kwargs: result['ref_audio_feat']='original reference'
        if 'prompt_text' in kwargs: result.update(prompt_text=kwargs['prompt_text'],audio_feat='restored audio')
        return result
    def generate_with_prompt_cache(self,**kwargs):
        self.calls.append(kwargs)
        return Tensor(np.zeros(9600,dtype=np.float32)),None,'new features'
    def merge_prompt_cache(self,anchor,text,features):
        return {**(anchor or {}),'prompt_text':text,'audio_feat':features,'mode':'ref_continuation'}

class StoryTests(unittest.TestCase):
    def test_multilingual_sentence_boundaries_and_long_lines_preserve_text(self):
        for text in ['Hello.\n世界。Привет! 日本語です。','Long '+('word '*200),'声'*800]:
            lines=worker.story_lines(text)
            self.assertEqual(''.join(''.join(lines).split()),''.join(text.split()))
            self.assertTrue(all(0<len(line)<=240 for line in lines))

    def test_context_reaches_next_sentence_and_pcm_ranges_resume_without_reinference(self):
        tts=TTS();model=type('Model',(),{'tts_model':tts})()
        options={'mode':'clone','consent':True,'description':'Warm, steady storyteller'}
        with tempfile.TemporaryDirectory() as folder:
            path=Path(folder)
            worker.generate_story(model,'First. Second. Third.',options,Path('reference.wav'),path)
            self.assertEqual(len(tts.calls),3)
            self.assertEqual(tts.calls[1]['prompt_cache']['prompt_text'],'(Warm, steady storyteller)First.')
            self.assertEqual(tts.calls[2]['prompt_cache']['prompt_text'],'(Warm, steady storyteller)Second.')
            self.assertEqual(tts.calls[2]['prompt_cache']['ref_audio_feat'],'original reference')
            self.assertEqual(tts.calls[1]['seed'],(tts.calls[0]['seed']+1)%2**32)
            cues=json.loads((path/'story-cues.json').read_text())
            self.assertEqual([(cue['start_samples'],cue['end_samples']) for cue in cues['cues']],[(0,9600),(9600,19200),(19200,28800)])
            with wave.open(str(path/'voice-0.wav'),'rb') as audio:
                self.assertEqual((audio.getframerate(),audio.getnframes()),(48000,28800))
            worker.generate_story(model,'First. Second. Third.',options,Path('reference.wav'),path)
            self.assertEqual(len(tts.calls),3,'Completed PCM must be reused without independent regeneration')
            with self.assertRaises(ValueError): worker.generate_story(model,'Changed.',options,Path('reference.wav'),path)
            (path/'story-1.wav').write_bytes(b'damaged checkpoint')
            with self.assertRaises(ValueError): worker.generate_story(model,'First. Second. Third.',options,Path('reference.wav'),path)

if __name__=='__main__': unittest.main()
