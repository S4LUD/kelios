"""Split a qualified runtime into GitHub-sized, hash-pinned download assets."""
import argparse
import hashlib
import json
from pathlib import Path

def split(path,maximum):
    if maximum<1:raise ValueError('Invalid part size')
    result=[]
    with path.open('rb') as source:
        remaining=path.stat().st_size;index=0
        while remaining:
            index+=1;part=path.with_name(path.name+f'.part{index:02}')
            size=min(maximum,remaining);left=size;digest=hashlib.sha256()
            with part.open('xb') as output:
                while left:
                    block=source.read(min(left,1024*1024))
                    if not block:raise ValueError('Truncated runtime')
                    output.write(block);digest.update(block);left-=len(block)
            result.append({'file':part.name,'bytes':size,'sha256':digest.hexdigest()});remaining-=size
    return result

if __name__=='__main__':
    parser=argparse.ArgumentParser();parser.add_argument('archive',type=Path)
    parser.add_argument('--maximum',type=int,default=1_500_000_000);args=parser.parse_args()
    print(json.dumps(split(args.archive,args.maximum),indent=2))
