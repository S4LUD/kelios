"""Device policy/cache/placement regressions; real CUDA qualification is separate."""
import importlib.util
from pathlib import Path
import sys
import types
import unittest
from unittest.mock import patch

spec=importlib.util.spec_from_file_location('devices',Path(__file__).with_name('voxcpm_devices.py'))
devices=importlib.util.module_from_spec(spec);spec.loader.exec_module(devices)

class DeviceTests(unittest.TestCase):
    def torch(self,available=True,free=3):
        return types.SimpleNamespace(cuda=types.SimpleNamespace(is_available=lambda:available,
            device_count=lambda:1,set_device=lambda _:None,
            get_device_properties=lambda _:types.SimpleNamespace(name='6 GB test GPU'),
            mem_get_info=lambda _:(free*1024**3,6*1024**3),is_bf16_supported=lambda **_:False))

    def test_explicit_gpu_is_not_blocked_by_free_or_total_vram(self):
        for free in (0,1,3):
            plan=devices.plan_execution(self.torch(free=free),{'device':'gpu'})
            self.assertEqual((plan['device'],plan['mode'],plan['dtype']),('cuda:0','gpu','float16'))
        self.assertEqual(devices.plan_execution(self.torch(),{'device':'auto'})['mode'],'hybrid')

    def test_explicit_choices_never_silently_fall_back(self):
        for mode in ('gpu','hybrid'):
            with self.assertRaisesRegex(RuntimeError,'device_unavailable'):
                devices.plan_execution(self.torch(False),{'device':mode})
        self.assertEqual(devices.plan_execution(self.torch(False),{'device':'auto'})['mode'],'cpu')
        self.assertEqual(devices.plan_execution(self.torch(),{'device':'cpu'})['device'],'cpu')
        with self.assertRaisesRegex(RuntimeError,'device_unavailable'):
            devices.plan_execution(self.torch(),{'device':'gpu','gpu_index':1})
        for options in ({'device':'other'},{'gpu_index':-1},{'gpu_index':16}):
            with self.assertRaises(ValueError):devices.plan_execution(self.torch(),options)

    def test_hybrid_keeps_cpu_modules_and_bounds_cache_to_request(self):
        placements=[];caches=[]
        class Tensor:
            shape=(1,100)
            def to(self,*args,**kwargs):return self
        class Module:
            def __init__(self,name):self.name=name
            def to(self,**kwargs):placements.append((self.name,kwargs))
            def setup_cache(self,*args):caches.append((self.name,args))
        class LM(Module):
            setup_cache=Module.setup_cache
            def __init__(self,name):super().__init__(name);self.embed_tokens=types.SimpleNamespace(forward=lambda x:Tensor())
            def forward(self,*args,**kwargs):return Tensor(),('cpu-cache',)
            def forward_step(self,*args):return Tensor()
        lm=LM('base_lm');residual=LM('residual_lm');vae=Module('audio_vae')
        vae.encode=lambda x:x;vae.decode=lambda x:x
        tts=types.SimpleNamespace(base_lm=lm,residual_lm=residual,audio_vae=vae,
            config=types.SimpleNamespace(max_length=8192),_inference=lambda *args,**kwargs:'audio',
            named_children=lambda:iter([('base_lm',lm),('residual_lm',residual),('audio_vae',vae)]))
        torch=types.SimpleNamespace(float16='float16',float32='float32')
        modules={'torch':torch,'voxcpm.modules.minicpm4':types.SimpleNamespace(MiniCPMModel=LM)}
        with patch.dict(sys.modules,modules):
            pipeline=devices.load_execution_model('model',{'mode':'hybrid','device':'cuda:0','dtype':'float16'},True,
                lambda *args:types.SimpleNamespace(tts_model=tts))
            self.assertIs(pipeline.tts_model,tts)
            self.assertEqual(placements,[('residual_lm',{'device':'cuda:0','dtype':'float16'})])
            self.assertEqual(tts._inference(Tensor(),max_len=1500),'audio')
            self.assertEqual(caches,[('base_lm',(1,1664,'cpu','float32')),('residual_lm',(1,1664,'cuda:0','float16'))])
            tts._inference(Tensor(),max_len=500);self.assertEqual(len(caches),2)
            with self.assertRaisesRegex(ValueError,'context_too_long'):tts._inference(Tensor(),max_len=8192)
            self.assertEqual(lm.forward(Tensor())[1],('cpu-cache',))

if __name__=='__main__':unittest.main()
