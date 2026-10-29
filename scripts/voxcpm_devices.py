"""Pinned VoxCPM2 execution adapter. No model files are rewritten."""
import math


def plan_execution(torch, settings):
    mode=settings.get('device','auto');index=settings.get('gpu_index',0)
    if mode not in ('auto','cpu','gpu','hybrid') or not isinstance(index,int) or not 0<=index<16:
        raise ValueError('invalid execution settings')
    if mode=='cpu': return {'device':'cpu','mode':'cpu','dtype':'float32','label':'CPU'}
    if not torch.cuda.is_available():
        if mode!='auto': raise RuntimeError('device_unavailable')
        return {'device':'cpu','mode':'cpu','dtype':'float32','label':'CPU · GPU unavailable'}
    if index>=torch.cuda.device_count(): raise RuntimeError('device_unavailable')
    torch.cuda.set_device(index)
    info=torch.cuda.get_device_properties(index)
    free,_=torch.cuda.mem_get_info(index)
    if mode=='auto': mode='hybrid' if free<8*1024**3 else 'gpu'
    dtype='bfloat16' if torch.cuda.is_bf16_supported(including_emulation=False) else 'float16'
    return {'device':f'cuda:{index}','mode':mode,'dtype':dtype,
        'label':('CPU + ' if mode=='hybrid' else '')+info.name+' · '+('BF16' if dtype=='bfloat16' else 'FP16')}


def load_execution_model(model_path, plan, low_vram, cpu_loader):
    import torch
    from voxcpm.modules.minicpm4 import MiniCPMModel
    original_setup=MiniCPMModel.setup_cache
    # Construction must not reserve full 8192-token caches before placement.
    def small_cache(self,batch_size,max_length,device,dtype):
        return original_setup(self,batch_size,min(max_length,256),device,dtype)
    MiniCPMModel.setup_cache=small_cache
    try:
        pipeline=cpu_loader(model_path,'cpu')
    finally:
        MiniCPMModel.setup_cache=original_setup
    tts=pipeline.tts_model
    target=plan['device'];dtype=getattr(torch,plan['dtype'])
    hybrid=plan['mode']=='hybrid';cpu_vae=low_vram or hybrid or target=='cpu'
    if target!='cpu':
        for name,module in tts.named_children():
            if (name=='base_lm' and hybrid) or (name=='audio_vae' and cpu_vae): continue
            module.to(device=target,dtype=torch.float32 if name=='audio_vae' else dtype)
        tts.device=target;tts.config.device=target;tts.config.dtype=plan['dtype']
    if hybrid:
        # Keep LM weights, rotary buffers and KV cache together on CPU. Its
        # custom forward_step bypasses Module hooks, so bridge it explicitly.
        lm=tts.base_lm
        embedding=lm.embed_tokens.forward
        lm.embed_tokens.forward=lambda tokens:embedding(tokens.to('cpu')).to(device=target,dtype=dtype)
        forward=lm.forward
        def prefill(inputs_embeds,is_causal=True):
            hidden,cache=forward(inputs_embeds.to(device='cpu',dtype=torch.float32),is_causal=is_causal)
            return hidden.to(device=target,dtype=dtype),cache
        lm.forward=prefill
        step=lm.forward_step
        lm.forward_step=lambda inputs,pos:step(inputs.to(device='cpu',dtype=torch.float32),pos.to('cpu')).to(device=target,dtype=dtype)
    if cpu_vae and target!='cpu':
        for name in ('encode','decode'):
            method=getattr(tts.audio_vae,name)
            def bridge(audio,*args,_method=method,**kwargs):
                return _method(audio.to(device='cpu',dtype=torch.float32),*args,**kwargs)
            setattr(tts.audio_vae,name,bridge)
    inference=tts._inference
    allocated=[0]
    def bounded_inference(*args,**kwargs):
        text=args[0] if args else kwargs['text']
        required=text.shape[1]+kwargs.get('max_len',2000)+8
        if required>tts.config.max_length: raise ValueError('context_too_long')
        capacity=min(tts.config.max_length,math.ceil(required/128)*128) if low_vram else tts.config.max_length
        if capacity>allocated[0]:
            tts.base_lm.setup_cache(1,capacity,'cpu' if hybrid else target,torch.float32 if hybrid else dtype)
            tts.residual_lm.setup_cache(1,capacity,target,dtype)
            allocated[0]=capacity
        return inference(*args,**kwargs)
    tts._inference=bounded_inference
    return pipeline


def probe_devices(torch):
    result=[]
    if torch.cuda.is_available():
        for index in range(min(torch.cuda.device_count(),16)):
            info=torch.cuda.get_device_properties(index);free,total=torch.cuda.mem_get_info(index)
            result.append({'index':index,'name':info.name,'total_mb':total//1024**2,'free_mb':free//1024**2})
    return result
