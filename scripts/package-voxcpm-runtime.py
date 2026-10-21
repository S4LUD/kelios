"""Publishable runtime-only artifact. Models continue to come from upstream.

Only reads the prepared pack. Writes a new tar.gz under the requested output
directory; never overwrites an existing artifact or includes user audio.
"""
import argparse
import gzip
import hashlib
import json
from pathlib import Path
import tarfile


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--pack', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    pack = args.pack.resolve(strict=True)
    manifest = json.loads((pack / 'bundle.json').read_text())
    if manifest['engine'] != 'voxcpm2' or manifest['target'] != 'windows-x86_64':
        raise ValueError('Expected the tested Windows x64 pack')
    files = ['bundle.json'] + [entry['path'] for entry in manifest['files'] if not entry['path'].startswith('model/')]
    if args.output.exists():
        raise ValueError('Output already exists; choose a new artifact path')
    args.output.parent.mkdir(parents=True, exist_ok=True)
    size = 0
    with args.output.open('xb') as output:
        with gzip.GzipFile(fileobj=output, mode='wb', mtime=0, filename='', compresslevel=6) as compressed:
            with tarfile.open(fileobj=compressed, mode='w|', format=tarfile.PAX_FORMAT) as archive:
                for relative in sorted(files):
                    path = (pack / relative).resolve(strict=True)
                    if not path.is_relative_to(pack) or not path.is_file():
                        raise ValueError('Unsafe pack entry')
                    info = archive.gettarinfo(str(path), arcname=relative)
                    info.uid = info.gid = 0
                    info.uname = info.gname = ''
                    info.mtime = 0
                    size += info.size
                    with path.open('rb') as source:
                        archive.addfile(info, source)
    digest = hashlib.file_digest(args.output.open('rb'), 'sha256').hexdigest()
    print(json.dumps({'path': str(args.output.resolve()), 'sha256': digest,
                     'bytes': args.output.stat().st_size, 'unpacked_bytes': size, 'files': len(files)}))


if __name__ == '__main__':
    main()
