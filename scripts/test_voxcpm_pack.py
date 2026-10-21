"""Pack-builder regressions. Tiny synthetic fixtures; never build/download a pack."""
import ast
import hashlib
import importlib.util
from pathlib import Path
import tempfile
import unittest

SOURCE=Path(__file__).with_name('prepare-voxcpm-pack.py')
spec=importlib.util.spec_from_file_location('pack_builder',SOURCE)
builder=importlib.util.module_from_spec(spec)
spec.loader.exec_module(builder)


class PackTests(unittest.TestCase):
    def test_runtime_copy_drops_only_build_time_assets(self):
        files=['include','torch_cpu.dll','dnnl.lib','debug.pdb','archive.a','config.json']
        self.assertEqual(set(builder.runtime_copy_ignore('/pack/torch',files)),{'include','dnnl.lib','debug.pdb','archive.a'})
        self.assertNotIn('include',builder.runtime_copy_ignore('/pack/scipy',files))

    def test_model_integrity_requires_size_and_digest(self):
        with tempfile.TemporaryDirectory() as folder:
            model=Path(folder)
            (model/'test.bin').write_bytes(b'pinned model')
            lock={'files':[{'path':'test.bin','size':12,'sha256':hashlib.sha256(b'pinned model').hexdigest()}]}
            builder.verify_model(model,lock)
            (model/'test.bin').write_bytes(b'bad model xx')
            with self.assertRaises(ValueError): builder.verify_model(model,lock)

    def test_embedded_probe_programs_are_valid_python(self):
        tree=ast.parse(SOURCE.read_text(encoding='utf-8'))
        programs=[n.value for n in ast.walk(tree) if isinstance(n,ast.Constant) and isinstance(n.value,str)
                  and (n.value.lstrip().startswith('import importlib.metadata') or n.value.lstrip().startswith('from PyInstaller.archive'))]
        self.assertGreaterEqual(len(programs),3)
        for program in programs: ast.parse(program)

    def test_windows_cpu_profile_has_hashes_for_every_dependency(self):
        lines=Path(__file__).with_name('voxcpm-runtime-windows-cpu.requirements.txt').read_text().splitlines()
        packages=[line for line in lines if line and not line.startswith(('#','--'))]
        self.assertGreater(len(packages),40)
        for line in packages:
            self.assertIn('==',line)
            self.assertIn('--hash=sha256:',line)
        self.assertTrue(any(line.startswith('torch==2.8.0+cpu ') for line in packages))


if __name__=='__main__':
    unittest.main()
