"""Frozen optional Kelios sidecar. Loads local files only; never a web server."""
import json
import os
from pathlib import Path
import re
import sys
import wave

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


def run(request):
    # Enforce no network even if an optional upstream dependency tries fetching.
    import socket
    def no_network(*args, **kwargs):
        raise RuntimeError("network is disabled in the offline voice worker")
    socket.socket.connect = no_network
    socket.socket.connect_ex = no_network
    socket.create_connection = no_network
    if request.get("version") != 1:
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
        if path.exists():
            raise ValueError("output already exists")
        prepared.append((path, generation_arguments(item["text"], options, reference)))
    import numpy as np
    import soundfile as sf
    import torch
    device = select_device(torch)
    if device == "cpu":
        torch.set_num_threads(min(os.cpu_count() or 1, 8))
    model = load_model(model_path, device)
    rate = model.tts_model.sample_rate
    if rate != 48000:
        raise ValueError("expected native 48kHz VoxCPM2 output")
    for index, (path, args) in enumerate(prepared):
        audio = np.asarray(model.generate(**args), dtype=np.float32).reshape(-1)
        if not 480 <= audio.size <= 600 * rate or not np.isfinite(audio).all():
            raise ArithmeticError("invalid_output")
        sf.write(str(path), np.clip(audio, -1.0, 1.0), rate, subtype="PCM_16")
        progress = output / "voxcpm-progress.tmp"
        progress.write_text(str(index + 1), encoding="ascii")
        progress.replace(output / "voxcpm-progress.txt")


def main():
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
        code = "out_of_memory" if isinstance(error, MemoryError) or "out of memory" in str(error).lower() else (
            "invalid_output" if isinstance(error, ArithmeticError) else (
                "incomplete_pack" if isinstance(error, (ImportError, FileNotFoundError)) else "inference_failed"))
        (request_path.parent / "voxcpm-error.txt").write_text(code, encoding="utf-8")
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
