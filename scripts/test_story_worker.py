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
        return Tensor(np.zeros(9600,dtype=np.float32)),None,np.zeros((3,4,64))
    def text_tokenizer(self,text): return list(text)
    def merge_prompt_cache(self,anchor,text,features):
        return {**(anchor or {}),'prompt_text':text,'audio_feat':features,'mode':'ref_continuation'}

class StoryTests(unittest.TestCase):
    def test_multilingual_sentence_boundaries_and_long_lines_preserve_text(self):
        for text in ['Hello.\n世界。Привет! 日本語です。','Long '+('word '*200),'声'*800]:
            lines=worker.story_lines(text)
            self.assertEqual(''.join(''.join(lines).split()),''.join(text.split()))
            self.assertTrue(all(0<len(line)<=240 for line in lines))

    def test_fixed_context_and_pcm_ranges_resume_without_reinference(self):
        tts=TTS();model=type('Model',(),{'tts_model':tts})()
        options={'mode':'clone','consent':True,'description':'Warm, steady storyteller'}
        with tempfile.TemporaryDirectory() as folder:
            path=Path(folder)
            worker.generate_story(model,'First. Second. Third.',options,Path('reference.wav'),path)
            self.assertEqual(len(tts.calls),3)
            self.assertEqual(tts.calls[1]['prompt_cache']['prompt_text'],'(Warm, steady storyteller)First. ')
            self.assertEqual(tts.calls[2]['prompt_cache']['prompt_text'],'(Warm, steady storyteller)First. ')
            self.assertEqual([call['target_text'] for call in tts.calls],['(Warm, steady storyteller)First.','Second.','Third.'])
            self.assertEqual(tts.calls[2]['prompt_cache']['ref_audio_feat'],'original reference')
            self.assertTrue(all(call['seed']==tts.calls[0]['seed'] for call in tts.calls))
            cues=json.loads((path/'story-cues.json').read_text())
            self.assertEqual([(cue['start_samples'],cue['end_samples']) for cue in cues['cues']],[(0,9600),(9600,19200),(19200,28800)])
            with wave.open(str(path/'voice-0.wav'),'rb') as audio:
                self.assertEqual((audio.getframerate(),audio.getnframes()),(48000,28800))
            worker.generate_story(model,'First. Second. Third.',options,Path('reference.wav'),path)
            self.assertEqual(len(tts.calls),3,'Completed PCM must be reused without independent regeneration')
            with self.assertRaises(ValueError): worker.generate_story(model,'Changed.',options,Path('reference.wav'),path)
            (path/'story-1.wav').write_bytes(b'damaged checkpoint')
            with self.assertRaises(ValueError): worker.generate_story(model,'First. Second. Third.',options,Path('reference.wav'),path)

    def test_guidance_only_prefixes_combined_text_and_never_enters_audio_transcript(self):
        for mode in ('narration','design','clone','ultimate'):
            for history in (None, {'mode':'reference','ref_audio_feat':'reference'},
                    {'mode':'continuation','prompt_text':'Previous.','audio_feat':'audio'},
                    {'mode':'ref_continuation','prompt_text':'Reference. Previous.','audio_feat':'audio','ref_audio_feat':'reference'}):
                original=dict(history) if history else None
                target,cache=worker.story_prompt('Next.',{'mode':mode,'description':'Gentle, warm'},history)
                combined=(cache.get('prompt_text','') if cache and cache['mode'] in ('continuation','ref_continuation') else '')+target
                self.assertTrue(combined.startswith('(Gentle, warm)'))
                self.assertEqual(combined.count('(Gentle, warm)'),1)
                self.assertEqual(history,original,'Styling must never mutate the stored audio transcript')
                if history and 'prompt_text' in history:
                    self.assertEqual(target,'Next.')
                    self.assertTrue(combined.endswith('Previous. Next.'))

    def test_ultimate_guidance_prefixes_combined_text_instead_of_the_new_spoken_line(self):
        args=worker.generation_arguments('Next.',{'mode':'ultimate','consent':True,
            'description':'Gentle','reference_text':'Reference.'},Path('reference.wav'))
        self.assertEqual(args['text'],'Next.')
        self.assertEqual(args['prompt_text']+args['text'],'(Gentle)Reference. Next.')

    def test_exhausted_badcase_and_clipped_samples_are_rejected_before_checkpoint(self):
        tts=TTS()
        for audio,features in ((np.zeros(9600),np.zeros((36,4,64))),
                (np.full(9600,2.0),np.zeros((3,4,64))),
                (np.full(9600,np.nan),np.zeros((3,4,64)))):
            with self.assertRaises(ArithmeticError): worker.validate_story_audio(audio,features,tts,'Hello.')

    def test_later_passages_cannot_feed_artifacts_or_different_seeds_into_the_next_passage(self):
        class VaryingTTS(TTS):
            def generate_with_prompt_cache(self,**kwargs):
                audio,text,_=super().generate_with_prompt_cache(**kwargs)
                return audio,text,np.full((3,4,64),len(self.calls),dtype=np.float32)
        tts=VaryingTTS();model=type('Model',(),{'tts_model':tts})()
        with tempfile.TemporaryDirectory() as folder:
            worker.generate_story(model,'First. '+ ' '.join(f'Passage {i}.' for i in range(1,12)),
                {'mode':'clone','consent':True,'description':'Warm storyteller'},Path('reference.wav'),Path(folder))
            self.assertEqual(len(tts.calls),12)
            for call in tts.calls[1:]:
                self.assertEqual(call['prompt_cache']['prompt_text'],'(Warm storyteller)First. ')
                self.assertTrue(np.all(call['prompt_cache']['audio_feat']==1),'Later synthetic features must never become the voice reference')
                self.assertEqual(call['seed'],tts.calls[0]['seed'])

if __name__=='__main__': unittest.main()
