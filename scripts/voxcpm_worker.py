"""Frozen optional Kelios sidecar. Loads local files only; never a web server."""
import json
import os
from pathlib import Path
import re
import sys
import wave
import hashlib
import secrets
import shutil

for key in ("HF_HUB_OFFLINE", "TRANSFORMERS_OFFLINE", "HF_HUB_DISABLE_TELEMETRY", "DO_NOT_TRACK"):
    os.environ[key] = "1"


def generation_arguments(text, options, reference):
    if not isinstance(text, str) or not text.strip() or len(text) > 4000:
        raise ValueError("invalid request text")
    mode = options.get("mode")
    if mode not in ("narration", "design", "clone", "ultimate"):
        raise ValueError("invalid mode")
    description = options.get("description", "").strip()
    if len(description) > 500 or any(c in description for c in "()\r\n"):
        raise ValueError("invalid description")
    if mode == "design" and not description:
        raise ValueError("voice description required")
    args = dict(text=f"({description}){text}" if description else text,
                normalize=False, denoise=False, retry_badcase=True,
                retry_badcase_max_times=2, inference_timesteps=10)
    if mode in ("clone", "ultimate"):
        if not reference or not options.get("consent"):
            raise ValueError("authorized voice reference required")
        args["reference_wav_path"] = str(reference)
    if mode == "ultimate":
        transcript = options.get("reference_text", "").strip()
        if not transcript or len(transcript) > 4000:
            raise ValueError("exact reference transcript required")
        args.update(prompt_wav_path=str(reference), prompt_text=transcript)
        if description:
            args.update(text=text, prompt_text=f"({description}){transcript.rstrip()} ")
    return args


def validate_reference(reference):
    with wave.open(str(reference), "rb") as audio:
        if (audio.getframerate() != 16000 or audio.getnchannels() != 1
                or audio.getsampwidth() != 2 or not 1 <= audio.getnframes() / 16000 <= 30.01):
            raise ValueError("expected 1–30 seconds of mono PCM16 at 16kHz")


def select_device(torch):
    # The pinned model uses bfloat16 on CUDA. Pre-Ampere cards may report CUDA
    # availability but cannot execute its native BF16 kernels reliably.
    if torch.cuda.is_available():
        native_bf16 = torch.cuda.is_bf16_supported(including_emulation=False)
        enough_memory = torch.cuda.get_device_properties(0).total_memory >= 8 * 1024**3
        if native_bf16 and enough_memory:
            return "cuda"
        return "cpu"
    if sys.platform == "darwin" and torch.backends.mps.is_available():
        return "mps"
    return "cpu"


def load_model(model_path, device):
    from voxcpm import VoxCPM
    from voxcpm.model import voxcpm2
    # Compatibility adapter for the pinned upstream revision: generic AVX2
    # processors emulate BF16. Choose FP32 before construction so parameters,
    # KV caches and config agree, without modifying the verified model files.
    original = voxcpm2.pick_runtime_dtype
    if device == "cpu":
        voxcpm2.pick_runtime_dtype = lambda runtime, configured: "float32" if runtime == "cpu" else original(runtime, configured)
    try:
        return VoxCPM.from_pretrained(str(model_path), local_files_only=True,
                                     load_denoiser=False, optimize=False, device=device)
    finally:
        voxcpm2.pick_runtime_dtype = original


def story_lines(text):
    """Keep sentence/newline boundaries, with bounded pathological long lines."""
    lines, start = [], 0
    for index, char in enumerate(text):
        if char == '\n' or (char in '.!?。！？' and
                (index + 1 == len(text) or text[index + 1].isspace() or char in '。！？')):
            part = text[start:index + 1].strip()
            if part:
                lines.append(part)
            start = index + 1
    if text[start:].strip():
        lines.append(text[start:].strip())
    result = []
    for line in lines:
        while len(line) > 240:
            cut = line.rfind(' ', 0, 241)
            cut = cut if cut >= 80 else 240
            result.append(line[:cut].strip())
            line = line[cut:].strip()
        if line:
            result.append(line)
    return result


def atomic_json(path, value):
    temporary = path.with_suffix('.tmp')
    temporary.write_text(json.dumps(value, ensure_ascii=False), encoding='utf-8')
    temporary.replace(path)


def story_prompt(line, options, context):
    """Style belongs at the start of the *combined* text, never its transcript.

    VoxCPM concatenates prompt_text + target_text in continuation mode. Adding
    a new instruction to target_text puts it mid-sentence, where it can be read
    aloud, and storing it in the cache falsely says that the audio contains it.
    """
    description = options.get('description', '').strip()
    prefix = f'({description})' if description else ''
    if context and context.get('mode') in ('continuation', 'ref_continuation'):
        styled = dict(context)
        styled['prompt_text'] = prefix + context['prompt_text'].rstrip() + ' '
        return line, styled
    return prefix + line, context


def validate_story_audio(audio, features, tts, line):
    import numpy as np
    # Upstream retries exhausted still return the final bad sample. Do not
    # publish that sample or use it as conditioning for the rest of the story.
    tokens = len(tts.text_tokenizer(line))
    if features.shape[0] >= min(tokens * 6, 1499):
        raise ArithmeticError('invalid_output')
    if (not 480 <= audio.size <= 60 * 48000 or not np.isfinite(audio).all()
            or np.mean(np.abs(audio) > 1.0) > 0.01):
        raise ArithmeticError('invalid_output')


def generate_story(model, text, options, reference, output, progress_output=None):
    """One bounded continuation session, one final PCM clip, measured guides.

    Keep the original conditioning plus the first accepted passage fixed.
    Feeding later synthetic speech back into the next passage compounds drift.
    Checkpoints contain PCM/JSON only: no pickle or caller-supplied code.
    """
    import numpy as np
    import soundfile as sf
    tts = model.tts_model
    for method in ('build_prompt_cache', 'generate_with_prompt_cache', 'merge_prompt_cache'):
        if not callable(getattr(tts, method, None)):
            raise ValueError('story runtime is incompatible')
    lines = story_lines(text)
    progress_output=progress_output or output
    if not lines or len(lines) > 500:
        raise ValueError('invalid story')
    args = generation_arguments(text, options, reference)
    anchor_args = {key:args[key] for key in ('reference_wav_path', 'prompt_wav_path', 'prompt_text') if key in args}
    if options.get('mode') == 'ultimate':
        anchor_args['prompt_text'] = options['reference_text'].strip()
    anchor = tts.build_prompt_cache(**anchor_args) if reference else None
    context = anchor
    fingerprint = hashlib.sha256(json.dumps([4, text, options], sort_keys=True).encode()).hexdigest()
    state_path = output / 'story-state.json'
    state = json.loads(state_path.read_text(encoding='utf-8')) if state_path.exists() else {
        'fingerprint':fingerprint, 'seed':secrets.randbits(32), 'completed':[]}
    if state.get('fingerprint') != fingerprint:
        raise ValueError('story checkpoint changed')
    atomic_json(state_path, state)
    cues, total = [], 0
    atomic_json(progress_output / 'story-progress.json', {'completed':0,'total':len(lines)})
    with wave.open(str(output / 'story-output.tmp'), 'wb') as joined:
        joined.setparams((1,2,48000,0,'NONE','not compressed'))
        for index, line in enumerate(lines):
            path = output / f'story-{index}.wav'
            cached = state['completed'][index] if index < len(state['completed']) else None
            if cached:
                if cached['sha256'] != hashlib.sha256(path.read_bytes()).hexdigest():
                    raise ValueError('story checkpoint is damaged')
                # Restore audio/text conditioning without loading serialized tensors.
                if index == 0:
                    restored = tts.build_prompt_cache(prompt_text=line, prompt_wav_path=str(path))
                    context = tts.merge_prompt_cache(anchor, (' ' if anchor and anchor.get('prompt_text') else '') + line, restored['audio_feat'])
            else:
                target, conditioned = story_prompt(line, options, context)
                audio, _, features = tts.generate_with_prompt_cache(target_text=target, prompt_cache=conditioned,
                    seed=state['seed'], inference_timesteps=10,
                    retry_badcase=True, retry_badcase_max_times=2, max_len=1500)
                audio = np.asarray(audio.squeeze(0).cpu().numpy(), dtype=np.float32).reshape(-1)
                validate_story_audio(audio, features, tts, line)
                staged = path.with_suffix('.tmp')
                sf.write(str(staged), np.clip(audio,-1.0,1.0),48000, subtype='PCM_16', format='WAV')
                staged.replace(path)
                # Only the first passage becomes a continuation anchor. Every
                # later passage uses that same voice/context, without a chain
                # of increasingly noisy synthetic references or random seeds.
                if index == 0:
                    context = tts.merge_prompt_cache(anchor, (' ' if anchor and anchor.get('prompt_text') else '') + line, features)
                    successful_seed = getattr(tts, 'last_successful_seed', None)
                    if isinstance(successful_seed, int):
                        state['seed'] = successful_seed
                state['completed'].append({'sha256':hashlib.sha256(path.read_bytes()).hexdigest()})
                atomic_json(state_path, state)
            with wave.open(str(path), 'rb') as piece:
                frames = piece.getnframes()
                if (piece.getnchannels(),piece.getsampwidth(),piece.getframerate()) != (1,2,48000) or not 480<=frames<=60*48000:
                    raise ArithmeticError('invalid_output')
                pcm = piece.readframes(frames)
                if len(pcm) != frames * 2 or total + frames > 600 * 48000:
                    raise ArithmeticError('invalid_output')
                joined.writeframesraw(pcm)
            cues.append({'text':line,'start_samples':total,'end_samples':total+frames})
            total += frames
            atomic_json(progress_output / 'story-progress.json', {'completed':index+1,'total':len(lines)})
            (progress_output / 'voxcpm-progress.txt').write_text(str(index+1), encoding='ascii')
    (output / 'story-output.tmp').replace(output / 'voice-0.wav')
    atomic_json(output / 'story-cues.json', {'version':1,'sample_rate':48000,'total_samples':total,'cues':cues})


def run(request):
    # Enforce no network even if an optional upstream dependency tries fetching.
    import socket
    def no_network(*args, **kwargs):
        raise RuntimeError("network is disabled in the offline voice worker")
    socket.socket.connect = no_network
    socket.socket.connect_ex = no_network
    socket.create_connection = no_network
    if request.get("version") not in (1, 2):
        raise ValueError("unsupported worker protocol")
    model_path = Path(request["model"]).resolve(strict=True)
    output = Path(request["output"]).resolve(strict=True)
    config = json.loads((model_path / "config.json").read_text(encoding="utf-8"))
    if config.get("architecture", "").lower() != "voxcpm2":
        raise ValueError("expected VoxCPM2 model")
    options = request["options"]
    reference = Path(request["reference"]).resolve(strict=True) if request.get("reference") else None
    if reference:
        validate_reference(reference)
    utterances = request["utterances"]
    if not isinstance(utterances, list) or not 1 <= len(utterances) <= 5000:
        raise ValueError("invalid utterances")
    names = set()
    prepared = []
    for item in utterances:
        name = item["filename"]
        if not re.fullmatch(r"(?:natural|voice)-[0-9]+\.wav", name) or name in names:
            raise ValueError("invalid output filename")
        names.add(name)
        path = output / name
        if path.exists() and request['version'] != 2:
            raise ValueError("output already exists")
        prepared.append((path, generation_arguments(item["text"], options, reference)))
    import numpy as np
    import soundfile as sf
    import torch
    execution=options.get('execution')
    plan=None
    if execution is not None:
        from voxcpm_devices import plan_execution
        plan=plan_execution(torch,execution)
        if request.get('cpu_fallback'): plan['label']='CPU · GPU attempt failed'
        atomic_json(output / 'execution.json',plan)
    device = plan['device'] if plan else select_device(torch)
    if device == "cpu":
        torch.set_num_threads(min(os.cpu_count() or 1, 8))
    # Leave CPU headroom for the editor while its native job runs independently.
    torch.set_num_threads(min(os.cpu_count() or 1, 6))
    if plan:
        from voxcpm_devices import load_execution_model
        model=load_execution_model(model_path,plan,bool(execution.get('low_vram',True)),load_model)
        attempt=output / ('attempt-'+plan['mode']+'-'+str(execution.get('gpu_index',0)))
        attempt.mkdir(exist_ok=True)
    else:
        model = load_model(model_path, device)
        attempt=output
    rate = model.tts_model.sample_rate
    if rate != 48000:
        raise ValueError("expected native 48kHz VoxCPM2 output")
    if request['version'] == 2:
        if len(utterances) != 1 or utterances[0]['filename'] != 'voice-0.wav':
            raise ValueError('invalid story output')
        generate_story(model, utterances[0]['text'], options, reference, attempt,progress_output=output)
        if attempt!=output:
            for name in ('voice-0.wav','story-cues.json'):
                shutil.copyfile(attempt/name,output/name)
        return
    for index, (path, args) in enumerate(prepared):
        audio = np.asarray(model.generate(**args), dtype=np.float32).reshape(-1)
        if not 480 <= audio.size <= 600 * rate or not np.isfinite(audio).all():
            raise ArithmeticError("invalid_output")
        sf.write(str(attempt/path.name), np.clip(audio, -1.0, 1.0), rate, subtype="PCM_16")
        progress = output / "voxcpm-progress.tmp"
        progress.write_text(str(index + 1), encoding="ascii")
        progress.replace(output / "voxcpm-progress.txt")
    if attempt!=output:
        for path,_ in prepared: shutil.copyfile(attempt/path.name,path)


def main():
    if len(sys.argv)==3 and sys.argv[1]=='--probe':
        import torch
        from voxcpm_devices import probe_devices
        atomic_json(Path(sys.argv[2]),probe_devices(torch));return 0
    if len(sys.argv) != 2:
        return 2
    request_path = Path(sys.argv[1]).resolve(strict=True)
    try:
        if request_path.stat().st_size > 32 * 1024 * 1024:
            raise ValueError("request too large")
        request = json.loads(request_path.read_text(encoding="utf-8"))
        run(request)
        return 0
    except Exception as error:
        # Never echo text, reference transcripts, local paths, or model traces.
        code = "device_unavailable" if 'device_unavailable' in str(error) else ("out_of_memory" if isinstance(error, MemoryError) or "out of memory" in str(error).lower() else (
            "invalid_output" if isinstance(error, ArithmeticError) else (
                "incomplete_pack" if isinstance(error, (ImportError, FileNotFoundError)) else "inference_failed")))
        (request_path.parent / "voxcpm-error.txt").write_text(code, encoding="utf-8")
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
