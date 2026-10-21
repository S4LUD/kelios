"""Opt-in pack builder. No network downloads and no Kelios app/release build.

Requires a dedicated Python environment with the pinned upstream revision and
PyInstaller installed, plus a previously downloaded pinned model snapshot.
"""
import argparse
import hashlib
import json
from pathlib import Path
import platform
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parent.parent


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def verify_model(model, lock):
    for entry in lock["files"]:
        path = model / entry["path"]
        if not path.is_file() or path.stat().st_size != entry["size"] or digest(path) != entry["sha256"]:
            raise ValueError(f"Model checksum mismatch: {entry['path']}")


def runtime_copy_ignore(directory, names):
    # Inference uses prebuilt shared libraries, with torch.compile disabled.
    # C++ headers/static linker archives are build-only (multiple GB on Windows).
    return [name for name in names if Path(name).suffix.lower() in ('.lib','.a','.pdb')
            or (Path(directory).name=='torch' and name=='include')]


def check_frozen_source(pack, python):
    executable=pack / "runtime" / ("kelios-voxcpm-worker.exe" if platform.system()=="Windows" else "kelios-voxcpm-worker")
    checker="""from PyInstaller.archive.readers import CArchiveReader
import marshal,pathlib,sys
archive=CArchiveReader(sys.argv[1])
code=marshal.loads(archive.extract('voxcpm_worker'))
assert code==compile(pathlib.Path(sys.argv[2]).read_text(encoding='utf-8'),code.co_filename,'exec'), 'Frozen worker does not match source'
"""
    subprocess.run([str(python),"-I","-c",checker,str(executable),str(ROOT / "scripts/voxcpm_worker.py")],check=True)


def verify_runtime_profile(python):
    probe="""import importlib.metadata as m,json,sys
print(json.dumps({'python':list(sys.version_info[:2]),'platform':sys.platform,
 'packages':{d.metadata['Name'].lower().replace('_','-'):d.version for d in m.distributions() if d.metadata['Name'].lower()!='voxcpm'}}))
"""
    actual=json.loads(subprocess.check_output([str(python),'-I','-c',probe],text=True))
    if actual['platform']!='win32' or not actual['packages'].get('torch','').endswith('+cpu'):
        print('WARNING: this runtime is not the qualified Windows CPU profile.')
        return 'unqualified'
    import re
    expected=dict(re.findall(r'^([A-Za-z0-9_.-]+)==([^\s]+)',(ROOT / 'scripts/voxcpm-runtime-windows-cpu.requirements.txt').read_text(),re.M))
    expected={name.lower().replace('_','-'):version for name,version in expected.items()}
    if actual['python']!=[3,13] or actual['packages']!=expected:
        raise ValueError('Runtime differs from the tested Windows CPU profile. Use the hash-locked requirements in a dedicated Python 3.13 environment.')
    return 'windows-x86_64-cpu-python313'


def finalize_pack(pack, python):
    check_frozen_source(pack, python)
    profile=verify_runtime_profile(python)
    provenance=json.loads((pack / 'provenance.json').read_text(encoding='utf-8'))
    provenance.update(runtime_profile=profile,worker_source_sha256=digest(ROOT / 'scripts/voxcpm_worker.py'))
    (pack / 'provenance.json').write_text(json.dumps(provenance,indent=2),encoding='utf-8')
    shutil.copy2(ROOT / "scripts/voxcpm-runtime-windows-cpu.requirements.txt",pack / "runtime-windows-cpu.requirements.txt")
    # Preserve upstream and dependency notices alongside the frozen runtime.
    notice_script = """
import importlib.metadata as m,json
rows=[]
for d in m.distributions():
    rows.append({'name':d.metadata.get('Name','unknown'),'version':d.version,
  'license':d.metadata.get('License-Expression') or d.metadata.get('License',''),
  'notices':[{'path':str(d.locate_file(f)),'name':str(f)} for f in (d.files or [])
    if any(word in str(f).lower() for word in ('license','copying','notice')) and d.locate_file(f).is_file()]})
print(json.dumps(rows))
"""
    distributions=json.loads(subprocess.check_output([str(python),"-I","-c",notice_script],text=True))
    for distribution in distributions:
        name=__import__('re').sub(r'[^A-Za-z0-9_.-]','_',distribution['name'])
        for index,notice in enumerate(distribution.pop('notices')):
            folder=pack / "licenses" / name
            folder.mkdir(parents=True,exist_ok=True)
            shutil.copy2(notice['path'],folder / f"{index}-{Path(notice['path']).name}")
    (pack / "dependencies.json").write_text(json.dumps(distributions,indent=2),encoding="utf-8")
    machine = {"amd64":"x86_64","x86_64":"x86_64","arm64":"aarch64","aarch64":"aarch64"}.get(platform.machine().lower())
    system = {"windows":"windows","darwin":"macos","linux":"linux"}.get(platform.system().lower())
    if not machine or not system:
        raise ValueError("Unsupported pack build platform")
    files = []
    for path in sorted(pack.rglob("*")):
        if path.is_symlink():
            raise ValueError("Pack contains symbolic links; materialize runtime files before distribution")
        if path.is_file() and path != pack / "bundle.json":
            files.append({"path":path.relative_to(pack).as_posix(),"sha256":digest(path)})
    (pack / "bundle.json").write_text(json.dumps({"version":1,"engine":"voxcpm2","target":f"{system}-{machine}","files":files},indent=2),encoding="utf-8")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--model", type=Path, required=True)
    parser.add_argument("--python", type=Path, required=True, help="Dedicated, prepared build environment")
    parser.add_argument("--destination", type=Path, required=True, help="New pack folder; never overwrite an installed pack")
    args = parser.parse_args()
    verify_runtime_profile(args.python)
    model = args.model.resolve(strict=True)
    destination = args.destination.resolve()
    if destination.exists():
        raise ValueError("Destination already exists. Use a new staging folder; no installed pack is overwritten.")
    lock = json.loads((ROOT / "scripts/voxcpm-model.lock.json").read_text())
    verify_model(model, lock)
    # Refuse an unpinned pip package even when it has the same version number.
    provenance = subprocess.check_output([str(args.python), "-I", "-c",
        "import importlib.metadata as m; print(m.distribution('voxcpm').read_text('direct_url.json') or '{}')"], text=True)
    source = json.loads(provenance)
    if source.get("vcs_info", {}).get("commit_id") != lock["codeRevision"]:
        raise ValueError("Install voxcpm from the exact Git revision in voxcpm-model.lock.json before packaging.")
    destination.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="kelios-voxcpm-pack-", dir=destination.parent) as staging:
        stage = Path(staging)
        pack = stage / "pack"
        pack.mkdir()
        subprocess.run([str(args.python), "-I", "-m", "PyInstaller", "--noconfirm", "--clean", "--onedir",
            "--name", "kelios-voxcpm-worker", "--collect-all", "voxcpm", "--collect-all", "transformers",
            "--collect-all", "torch", "--collect-all", "torchaudio", "--collect-all", "soundfile",
            "--copy-metadata", "voxcpm", "--distpath", str(stage / "dist"), "--workpath", str(stage / "build"),
            "--specpath", str(stage), str(ROOT / "scripts/voxcpm_worker.py")], check=True,
            env={**__import__('os').environ, "HF_HUB_OFFLINE":"1", "TRANSFORMERS_OFFLINE":"1"})
        shutil.copytree(stage / "dist/kelios-voxcpm-worker", pack / "runtime",ignore=runtime_copy_ignore)
        (pack / "model").mkdir()
        for entry in lock["files"]:
            shutil.copy2(model / entry["path"], pack / "model" / entry["path"])
        verify_model(pack / "model", lock)
        (pack / "provenance.json").write_text(json.dumps({"model":lock,"source":source}, indent=2))
        (pack / "python-environment.txt").write_text(subprocess.check_output([str(args.python), "-I", "-m", "pip", "freeze", "--all"], text=True))
        shutil.copy2(ROOT / "scripts/voxcpm_worker.py", pack / "kelios-worker-source.py")
        finalize_pack(pack,args.python)
        pack.rename(destination)
    print(f"Staged offline pack: {destination}. Runtime smoke tests and distribution signing are still required.")


if __name__ == "__main__":
    main()
