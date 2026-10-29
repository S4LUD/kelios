"""Stage a worker-only update from an already verified frozen runtime.

Reuses existing dependency binaries without downloads. Never edits the source
pack or model; the destination must be new. Python and PyInstaller must match
the pack's Python 3.13 archive format. Qualify real speech before installation.
"""
import argparse
import hashlib
import json
import marshal
import os
from pathlib import Path
import shutil
import struct
import sys
import tempfile
import time
import zlib

from PyInstaller.archive.readers import CArchiveReader
from PyInstaller.archive.writers import CArchiveWriter
from PyInstaller.utils.win32.winutils import update_exe_pe_checksum

ROOT = Path(__file__).resolve().parent.parent


def digest(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def refresh(source, destination):
    source = source.resolve(strict=True)
    destination = destination.resolve()
    if destination.exists() or source in destination.parents or destination in source.parents:
        raise ValueError('Use a new destination outside the installed pack')
    if sys.version_info[:2] != (3, 13):
        raise ValueError('The frozen runtime requires Python 3.13')
    manifest = json.loads((source / 'bundle.json').read_text(encoding='utf-8'))
    executable = source / 'runtime/kelios-voxcpm-worker.exe'
    archive = CArchiveReader(str(executable))
    # Keep the exact interpreter ABI recorded by the original bootloader.
    with executable.open('rb') as stream:
        stream.seek(archive._end_offset - CArchiveWriter._COOKIE_LENGTH)
        cookie = struct.unpack(CArchiveWriter._COOKIE_FORMAT, stream.read(CArchiveWriter._COOKIE_LENGTH))
    if cookie[-2] != 313:
        raise ValueError('Incompatible frozen interpreter')
    for entry in manifest['files']:
        relative = Path(entry['path'])
        if relative.is_absolute() or '..' in relative.parts:
            raise ValueError('Invalid bundle path')
        if relative.parts[0] == 'model':
            continue
        path = (source / relative).resolve(strict=True)
        if not path.is_relative_to(source) or digest(path) != entry['sha256']:
            raise ValueError('Source runtime failed integrity verification')
    destination.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix='worker-update-', dir=destination.parent) as temporary:
        stage = Path(temporary) / 'pack'
        def reuse(src, dst):
            try:
                os.link(src, dst)
            except OSError:
                shutil.copy2(src, dst)
        shutil.copytree(source, stage, copy_function=reuse)
        worker = ROOT / 'scripts/voxcpm_worker.py'
        original = marshal.loads(archive.extract('voxcpm_worker'))
        code = compile(worker.read_text(encoding='utf-8'), original.co_filename, 'exec')
        # Older CPU story packs predate the execution adapter. Add only this
        # Kelios module; preserve every upstream module's original bytecode.
        pyz = archive.open_embedded_archive('PYZ.pyz')
        device_source = ROOT / 'scripts/voxcpm_devices.py'
        device_code = compile(device_source.read_text(encoding='utf-8'), 'voxcpm_devices.py', 'exec')
        payload = archive.extract('PYZ.pyz')
        toc_offset = struct.unpack('!i', payload[8:12])[0]
        module_blob = zlib.compress(marshal.dumps(device_code), 6)
        toc = [(name, entry) for name, entry in pyz.toc.items() if name != 'voxcpm_devices']
        toc.append(('voxcpm_devices', (0, toc_offset, len(module_blob))))
        updated_pyz = payload[:8] + struct.pack('!i', toc_offset + len(module_blob)) + payload[12:toc_offset] + module_blob + marshal.dumps(toc)

        class Writer(CArchiveWriter):
            def _write_entry(self, stream, entry):
                if isinstance(entry, tuple):
                    return super()._write_entry(stream, entry)
                name = entry
                _, _, _, compress, kind = archive.toc[name]
                data = marshal.dumps(code) if name == 'voxcpm_worker' else updated_pyz if name == 'PYZ.pyz' else archive.extract(name)
                return self._write_blob(stream, data, name, kind, compress=compress)

        package = Path(temporary) / 'worker.pkg'
        # Runtime options are stored separately from the archive table.
        entries = list(archive.toc) + [(option, '', False, 'o') for option in archive.options]
        Writer(str(package), entries, cookie[-1].rstrip(b'\0').decode('ascii'))
        updated = stage / 'runtime/kelios-voxcpm-worker.exe'
        updated.unlink()  # Break the hardlink before writing; source stays intact.
        with executable.open('rb') as old, updated.open('wb') as new:
            new.write(old.read(archive._start_offset))
            with package.open('rb') as payload:
                shutil.copyfileobj(payload, new)
        update_exe_pe_checksum(str(updated))
        check = CArchiveReader(str(updated))
        if marshal.loads(check.extract('voxcpm_worker')) != code:
            raise ValueError('Frozen worker/source mismatch')
        if check.options != archive.options:
            raise ValueError('Bootloader options changed')
        for name in archive.toc:
            if name not in ('voxcpm_worker', 'PYZ.pyz') and check.extract(name) != archive.extract(name):
                raise ValueError('Dependency archive changed')
        checked_pyz = check.open_embedded_archive('PYZ.pyz')
        for name in pyz.toc:
            if pyz.toc[name][2] == 0:
                if checked_pyz.toc[name] != pyz.toc[name]:
                    raise ValueError('Namespace module changed')
                continue
            if name != 'voxcpm_devices' and checked_pyz.extract(name, raw=True) != pyz.extract(name, raw=True):
                raise ValueError('Upstream module changed')
        if checked_pyz.extract('voxcpm_devices') != device_code:
            raise ValueError('Execution adapter/source mismatch')
        def replace_json(path, value):
            path.unlink(missing_ok=True)
            path.write_text(json.dumps(value, indent=2), encoding='utf-8')
        worker_copy = stage / 'kelios-worker-source.py'
        worker_copy.unlink(missing_ok=True)
        shutil.copy2(worker, worker_copy)
        device_copy = stage / 'kelios-devices-source.py'
        device_copy.unlink(missing_ok=True)
        shutil.copy2(device_source, device_copy)
        provenance = json.loads((source / 'provenance.json').read_text(encoding='utf-8'))
        provenance.update(worker_source_sha256=digest(worker), device_source_sha256=digest(device_source), derived_from_bundle_sha256=digest(source / 'bundle.json'))
        replace_json(stage / 'provenance.json', provenance)
        for entry in manifest['files']:
            if entry['path'] in ('runtime/kelios-voxcpm-worker.exe', 'kelios-worker-source.py', 'kelios-devices-source.py', 'provenance.json'):
                entry['sha256'] = digest(stage / entry['path'])
        if not any(entry['path'] == 'kelios-devices-source.py' for entry in manifest['files']):
            manifest['files'].append({'path':'kelios-devices-source.py', 'sha256':digest(device_copy)})
        manifest['device_protocol'] = 1
        manifest['story_prompt_revision'] = 4
        replace_json(stage / 'bundle.json', manifest)
        for attempt in range(20):
            try:
                stage.rename(destination)
                break
            except PermissionError:
                if attempt == 19:
                    raise
                time.sleep(0.5)  # Windows antivirus can briefly hold the new EXE.
    print(f'Staged worker update: {destination}')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source', type=Path, required=True)
    parser.add_argument('--destination', type=Path, required=True)
    args = parser.parse_args()
    refresh(args.source, args.destination)
