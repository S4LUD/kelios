"""Record a hash-locked Windows CPU wheel profile from the tested environment.

Queries public package metadata only, not user projects or voice recordings.
VoxCPM itself stays separately pinned to its verified upstream Git revision.
"""
from concurrent.futures import ThreadPoolExecutor
import hashlib
import html
import importlib.metadata
import json
from pathlib import Path
import re
import sys
import urllib.parse
import urllib.request
from packaging.tags import sys_tags
from packaging.utils import parse_wheel_filename


def wheel_matches(filename, name, version):
    try:
        parsed_name, parsed_version, _, tags = parse_wheel_filename(filename)
        return str(parsed_name).replace('_','-').lower() == name.replace('_','-').lower() and str(parsed_version) == version and bool(tags & TAGS)
    except Exception:
        return False


TAGS = set(sys_tags())


def resolve(package):
    name, version = package
    candidates = []
    if name.lower() in ('torch','torchaudio'):
        with urllib.request.urlopen(f'https://download.pytorch.org/whl/cpu/{name}/', timeout=60) as response:
            page = response.read().decode('utf-8')
        for url in re.findall(r'href="([^"]+)"', page):
            url = html.unescape(url)
            filename = urllib.parse.unquote(urllib.parse.urlsplit(url).path.rsplit('/',1)[-1])
            if wheel_matches(filename,name,version):
                checksum = urllib.parse.parse_qs(urllib.parse.urlsplit(url).fragment).get('sha256',[''])[0]
                candidates.append(dict(filename=filename,sha256=checksum,url=url.split('#')[0]))
    else:
        with urllib.request.urlopen(f'https://pypi.org/pypi/{name}/{version}/json',timeout=60) as response:
            metadata=json.load(response)
        for file in metadata['urls']:
            if wheel_matches(file['filename'],name,version):
                candidates.append(dict(filename=file['filename'],sha256=file['digests']['sha256'],url=file['url']))
    if not candidates or any(not re.fullmatch('[a-f0-9]{64}',f['sha256']) for f in candidates):
        raise ValueError(f'No verified compatible wheel for {name}=={version}')
    return dict(name=name,version=version,wheels=candidates)


def main():
    if len(sys.argv)!=3:
        raise SystemExit('Usage: python lock-voxcpm-runtime.py OUTPUT_REQUIREMENTS OUTPUT_JSON')
    packages=sorted((d.metadata['Name'],d.version) for d in importlib.metadata.distributions() if d.metadata['Name'].lower()!='voxcpm')
    with ThreadPoolExecutor(max_workers=6) as pool:
        rows=list(pool.map(resolve,packages))
    text='# Windows x64 CPU / Python 3.13. Install with --require-hashes --no-deps.\n'
    text+='--extra-index-url https://download.pytorch.org/whl/cpu\n'
    for row in rows:
        hashes=' '.join('--hash=sha256:'+w['sha256'] for w in row['wheels'])
        text+=f"{row['name']}=={row['version']} {hashes}\n"
    Path(sys.argv[1]).write_text(text,encoding='utf-8')
    Path(sys.argv[2]).write_text(json.dumps({'schema':1,'profile':'windows-x86_64-cpu-python313','packages':rows,
        'requirements_sha256':hashlib.sha256(text.encode()).hexdigest()},indent=2),encoding='utf-8')
    print(f'Locked {len(rows)} packages with official wheel hashes; VoxCPM Git revision is pinned separately.')


if __name__=='__main__':
    main()
