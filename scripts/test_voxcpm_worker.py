"""Offline worker contract tests with a fake model, NOT synthesis qualification."""
import importlib.util
import json
from pathlib import Path
import socket
import sys
import tempfile
import types
import unittest
from unittest.mock import patch
import wave

spec = importlib.util.spec_from_file_location("worker", Path(__file__).with_name("voxcpm_worker.py"))
worker = importlib.util.module_from_spec(spec)
spec.loader.exec_module(worker)


class WorkerTests(unittest.TestCase):
    def test_narration_preserves_tagalog_and_context(self):
        args = worker.generation_arguments("Minikaniko ni Moniko ang makina.", {"mode":"narration"}, None)
        self.assertEqual(args["text"], "Minikaniko ni Moniko ang makina.")
        self.assertFalse(args["normalize"])
        self.assertFalse(args["denoise"])

    def test_design_and_controlled_clone(self):
        options = {"mode":"design", "description":"gentle, serious"}
        args = worker.generation_arguments("Kuya…", options, None)
        self.assertEqual(args["text"], "(gentle, serious)Kuya…")
        self.assertNotIn("reference_wav_path", args)
        options.update(mode="clone", consent=True)
        args = worker.generation_arguments("Kuya…", options, Path("reference.wav"))
        self.assertEqual(args["reference_wav_path"], "reference.wav")
        self.assertNotIn("prompt_wav_path", args)

    def test_ultimate_conditions_on_same_reference_and_exact_transcript(self):
        options = {"mode":"ultimate", "consent":True,"reference_text":"Ang eksaktong sinabi."}
        args = worker.generation_arguments("Bagong script.", options, Path("reference.wav"))
        self.assertEqual(args["reference_wav_path"], args["prompt_wav_path"])
        self.assertEqual(args["prompt_text"], options["reference_text"])
        self.assertEqual(args["text"], "Bagong script.")

    def test_invalid_modes_and_unconsented_cloning_fail(self):
        for options in [{"mode":"other"},{"mode":"design"},{"mode":"clone"},
                        {"mode":"ultimate","consent":True}, {"mode":"design","description":"(escape)"}]:
            with self.assertRaises(ValueError):
                worker.generation_arguments("Hello", options, None)

    def fake_run(self, rate=48000, filename="voice-0.wav"):
        calls = []
        class Array:
            size = 48000
            def reshape(self, _): return self
        array = Array()
        numpy = types.SimpleNamespace(float32="float32", asarray=lambda *a, **k:array,
            isfinite=lambda a:types.SimpleNamespace(all=lambda:True), clip=lambda *a:array)
        class Model:
            tts_model = types.SimpleNamespace(sample_rate=rate)
            def generate(self, **kwargs): calls.append(kwargs); return array
            @classmethod
            def from_pretrained(cls, path, **kwargs):
                self.assertTrue(Path(path).is_dir())
                self.assertEqual(kwargs, {"local_files_only":True,"load_denoiser":False,"optimize":False,"device":"cpu"})
                self.assertEqual(modules["voxcpm.model"].voxcpm2.pick_runtime_dtype("cpu","bfloat16"),"float32")
                return cls()
        def write(path, data, sample_rate, subtype):
            self.assertEqual((sample_rate, subtype), (48000, "PCM_16"))
            with wave.open(path, "wb") as audio:
                audio.setparams((1,2,sample_rate,0,"NONE","not compressed"))
                audio.writeframes(bytes(96000))
        torch=types.SimpleNamespace(cuda=types.SimpleNamespace(is_available=lambda:False),set_num_threads=lambda _:None,
            backends=types.SimpleNamespace(mps=types.SimpleNamespace(is_available=lambda:False)))
        modules = {"numpy":numpy,"soundfile":types.SimpleNamespace(write=write),"voxcpm":types.SimpleNamespace(VoxCPM=Model),"torch":torch,
            "voxcpm.model":types.SimpleNamespace(voxcpm2=types.SimpleNamespace(pick_runtime_dtype=lambda runtime,configured:configured))}
        with tempfile.TemporaryDirectory() as root, patch.dict(sys.modules, modules), patch.object(socket.socket,"connect"), patch.object(socket.socket,"connect_ex"), patch.object(socket,"create_connection"):
            path = Path(root)
            (path / "model").mkdir()
            (path / "model/config.json").write_text(json.dumps({"architecture":"voxcpm2"}))
            request = {"version":1,"model":str(path / "model"),"output":str(path),"options":{"mode":"narration"},
                "utterances":[{"text":"Kumusta!","filename":filename},{"text":"Pangalawa.","filename":"natural-1.wav"}]}
            worker.run(request)
            self.assertEqual(modules["voxcpm.model"].voxcpm2.pick_runtime_dtype("cpu","bfloat16"),"bfloat16")
            with wave.open(str(path / filename),"rb") as audio:
                self.assertEqual(audio.getframerate(),48000)
            with self.assertRaises(RuntimeError): socket.create_connection(("example.invalid",80))
        return calls

    def test_batch_loads_local_model_once_and_writes_native_48khz(self):
        calls = self.fake_run()
        self.assertEqual([c["text"] for c in calls],["Kumusta!","Pangalawa."])

    def test_wrong_sample_rate_and_output_traversal_fail(self):
        with self.assertRaises(ValueError): self.fake_run(rate=16000)
        with self.assertRaises(ValueError): self.fake_run(filename="../outside.wav")

    def test_gpu_requires_native_bf16_and_sufficient_memory(self):
        for supported, gb, expected in [(False,6,"cpu"),(True,6,"cpu"),(True,8,"cuda")]:
            torch=types.SimpleNamespace(cuda=types.SimpleNamespace(is_available=lambda:True,
                is_bf16_supported=lambda **_:supported,get_device_properties=lambda _:types.SimpleNamespace(total_memory=gb*1024**3)))
            self.assertEqual(worker.select_device(torch),expected)


if __name__ == "__main__":
    unittest.main()
