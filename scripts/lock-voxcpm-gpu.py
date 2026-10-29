"""Create the CUDA profile from locally downloaded official PyTorch wheels."""
import argparse
import hashlib
from pathlib import Path
parser=argparse.ArgumentParser();parser.add_argument('--wheels',type=Path,required=True);args=parser.parse_args()
root=Path(__file__).resolve().parent
lines=[line for line in (root/'voxcpm-runtime-windows-cpu.requirements.txt').read_text().splitlines()
       if not line.startswith(('#','--extra-index-url','torch==','torchaudio=='))]
lines=['# Windows x64 CUDA 12.6 / Python 3.13. Install with --require-hashes --no-deps.',
       '--extra-index-url https://download.pytorch.org/whl/cu126']+lines
for name in ('torch','torchaudio'):
    path=args.wheels/f'{name}-2.8.0+cu126-cp313-cp313-win_amd64.whl'
    with path.open('rb') as file: digest=hashlib.file_digest(file,'sha256').hexdigest()
    lines.append(f'{name}==2.8.0+cu126 --hash=sha256:{digest}')
(root/'voxcpm-runtime-windows-gpu.requirements.txt').write_text('\n'.join(lines)+'\n',encoding='utf-8')
