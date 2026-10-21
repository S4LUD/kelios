"""Opt-in actual synthesis smoke test. Requires a local model and prepared runtime.

Uses only generated synthetic reference audio. Never reads user recordings.
WAV structure/signal checks cannot certify pronunciation or voice identity.
"""
import argparse
import array
import hashlib
import json
import math
from pathlib import Path
import subprocess
import sys
import time
import wave

ROOT = Path(__file__).resolve().parent.parent


def inspect(path):
    with wave.open(str(path), "rb") as audio:
        info = dict(rate=audio.getframerate(), channels=audio.getnchannels(), width=audio.getsampwidth(), frames=audio.getnframes())
        samples = array.array("h", audio.readframes(audio.getnframes()))
    if sys.byteorder != "little": samples.byteswap()
    assert info["rate"] == 48000 and info["channels"] == 1 and info["width"] == 2, info
    info["seconds"] = info["frames"] / info["rate"]
    info["rms"] = math.sqrt(sum(s*s for s in samples) / max(len(samples),1)) / 32768
    info["peak"] = max((abs(s) for s in samples), default=0) / 32768
    assert 0.5 <= info["seconds"] <= 30, info
    assert info["rms"] > 0.001, "Silent or invalid synthesis"
    info["sha256"] = hashlib.sha256(path.read_bytes()).hexdigest()
    return info


def reference_from_generated(source, destination):
    # Test-fixture preparation, NOT the application's reference decoder.
    import numpy as np
    from scipy.signal import resample_poly
    with wave.open(str(source), "rb") as audio:
        samples = array.array("h", audio.readframes(audio.getnframes()))
    if sys.byteorder != "little": samples.byteswap()
    mono=np.clip(np.rint(resample_poly(np.asarray(samples,dtype=np.float64),1,3)),-32768,32767).astype('<i2')
    with wave.open(str(destination), "wb") as audio:
        audio.setparams((1,2,16000,0,"NONE","not compressed"))
        audio.writeframes(mono.tobytes())


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--model",type=Path,required=True)
    parser.add_argument("--output",type=Path,required=True)
    parser.add_argument("--executable",type=Path,help="Frozen worker; otherwise use this Python environment")
    parser.add_argument("--timeout",type=int,default=600)
    args=parser.parse_args()
    model=args.model.resolve(strict=True)
    output=args.output.resolve()
    output.mkdir(parents=True,exist_ok=False)
    report={"model":str(model),"worker":"frozen" if args.executable else "python", "results":[],
        "reference":"synthetic generated narration only", "excluded":["human listening review","voice identity verification","editor UI and publication","macOS/CUDA qualification"]}
    narration="Magandang araw. Ako si Moniko."
    cases=[("narration",narration,{"mode":"narration"}),
           ("design","The little doll began to move.",{"mode":"design","description":"An adult woman, warm gentle voice, calm storytelling"}),
           ("clone","Kaya ko itong ayusin, Monika.",{"mode":"clone","description":"gentle, reassuring tone","consent":True}),
           ("ultimate","Masaya na ulit si Monika.",{"mode":"ultimate","consent":True,"reference_text":narration})]
    try:
        for mode,text,options in cases:
            folder=output / mode
            folder.mkdir()
            reference=output / "synthetic-reference-16k.wav" if mode in ("clone","ultimate") else None
            request={"version":1,"model":str(model),"output":str(folder),"options":options,
                "reference":str(reference) if reference else None,"utterances":[{"text":text,"filename":"voice-0.wav"}]}
            request_file=folder / "request.json"
            request_file.write_text(json.dumps(request,ensure_ascii=False),encoding="utf-8")
            command=[str(args.executable.resolve()),str(request_file)] if args.executable else [sys.executable,"-I",str(ROOT / "scripts/voxcpm_worker.py"),str(request_file)]
            print(f"Starting {mode} actual synthesis…",flush=True)
            started=time.monotonic()
            with (folder / "worker.log").open("wb") as log:
                result=subprocess.run(command,stdout=log,stderr=subprocess.STDOUT,timeout=args.timeout,check=False,
                    creationflags=0x00004000 if sys.platform=="win32" else 0)
            elapsed=time.monotonic()-started
            row={"mode":mode,"exit_code":result.returncode,"elapsed_seconds":round(elapsed,3)}
            report["results"].append(row)
            if result.returncode:
                row["error"]=(folder / "voxcpm-error.txt").read_text() if (folder / "voxcpm-error.txt").exists() else "worker failed"
                raise RuntimeError(f"{mode} failed: {row['error']}; see {folder / 'worker.log'}")
            row.update(inspect(folder / "voice-0.wav"))
            row["real_time_factor"]=round(elapsed/row["seconds"],3)
            print(json.dumps(row),flush=True)
            if mode=="narration":
                reference_from_generated(folder / "voice-0.wav",output / "synthetic-reference-16k.wav")
        report["passed"]=True
    except Exception as error:
        report["passed"]=False
        report["error"]=str(error)
        raise
    finally:
        (output / "report.json").write_text(json.dumps(report,indent=2),encoding="utf-8")


if __name__=="__main__":
    main()
