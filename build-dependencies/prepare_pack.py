"""Make a local release copy of a Studio pack. This never uploads anything."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import struct

from update_index import read_pack

def prepare(source, key, folder):
    if (not re.fullmatch(r'[a-z0-9][a-z0-9-]{0,99}',key)
            or key.startswith('custom-') or key == 'vanilla'):
        raise ValueError('Choose a short stable key for the mod, such as example-mod.')
    with source.open('rb') as f:
        meta=read_pack(f)
        ver=meta['version']
        if (not re.fullmatch(r'[A-Za-z0-9][A-Za-z0-9_.-]{0,79}',ver) or '..' in ver
               or not ver.lstrip('vV')[:1].isdigit()):
            raise ValueError('Build a pack with a version in its name, such as Example Mod 1.2.')
        if not meta['key'].startswith('custom-') and meta['key'] != key:
            raise ValueError('An existing official key must stay the same.')
        f.seek(-12,2)
        end=f.tell()-struct.unpack('<I',f.read(4))[0]
        f.seek(0)
        header=f.read(12)
        magic,count=struct.unpack('<8sI',header)
        if magic!=b'CCTVAN01' or count==0 or 12+count*37>end:
            raise ValueError('Invalid pack header or page count.')
        index=f.read(count*36)
        if hashlib.sha256(header+index).hexdigest()!=meta['index']:
            raise ValueError('The page index does not match the label.')
        meta['key']=key
        folder.mkdir(parents=True,exist_ok=True)
        dest=folder/f'castle-{key}-{ver}.cctpack'
        with dest.open('xb') as out:
            try:
                out.write(header)
                out.write(index)
                seen=set()
                for expected,remaining in struct.iter_unpack('<32sI',index):
                    if not remaining or f.tell()+remaining>end or expected in seen:
                        raise ValueError('Invalid or duplicate page.')
                    seen.add(expected)
                    h=hashlib.sha256()
                    while remaining:
                        block=f.read(min(remaining,1024*1024))
                        if not block:
                            raise ValueError('Incomplete data.')
                        h.update(block)
                        out.write(block)
                        remaining-=len(block)
                    if h.digest()!=expected:
                        raise ValueError('A page did not match its SHA-256.')
                if f.tell()!=end:
                    raise ValueError('Unexpected payload after the last page.')
                label=json.dumps(meta,ensure_ascii=False,separators=(',',':')).encode()
                if len(label)>4096:
                    raise ValueError('Invalid metadata length.')
                out.write(label)
                out.write(struct.pack('<I8s',len(label),b'CCTMETA1'))
            except BaseException:
                out.close()
                dest.unlink(missing_ok=True)
                raise
    with dest.open('rb') as finished:
        digest=hashlib.file_digest(finished,'sha256').hexdigest()
    return {dest.name:digest}


def resource_pages(path):
    """Read the offsets from a release pack after its whole-file pin has passed."""
    with path.open('rb') as stream:
        meta = read_pack(stream)
        end = stream.seek(-12, 2) - struct.unpack("<I", stream.read(4))[0]
        stream.seek(0)
        header = stream.read(12)
        magic, count = struct.unpack('<8sI', header)
        if magic != b'CCTVAN01' or count == 0 or 12 + 37 * count > end:
            raise ValueError(f'Invalid page count in {path.name}')
        index = stream.read(count * 36)
        if hashlib.sha256(header + index).hexdigest() != meta['index']:
            raise ValueError(f'Incorrect page index in {path.name}')
        pages = {}
        position = stream.tell()
        for digest, length in struct.iter_unpack('<32sI', index):
            if not length or digest in pages:
                raise ValueError(f'Empty or duplicate page in {path.name}')
            pages[digest] = (position, length)
            position += length
        if position != end:
            raise ValueError(f'Incorrect payload size in {path.name}')
        return meta['key'], pages


def check_vanilla_overlap(paths):
    """Reject repeated resources in a release, including externally prepared packs."""
    paths = list(paths)
    if not paths:
        return
    base = []
    mods = []
    for path in paths:
        key, pages = resource_pages(path)
        if key == 'vanilla':
            base.append((path, pages))
        else:
            mods.append((path, pages))
    if len(base) != 1:
        raise ValueError('Every pack set requires exactly one Vanilla pack.')
    path, vanilla = base[0]
    with path.open('rb') as original:
        for mod, pages in mods:
            for digest in vanilla.keys() & pages.keys():
                off, size = vanilla[digest]
                dest, length = pages[digest]
                original.seek(off)
                with mod.open('rb') as other:
                    other.seek(dest)
                    if size != length or original.read(size) != other.read(size):
                        raise ValueError(f'Resource digest collision in {mod.name}.')
                raise ValueError(f'{mod.name} includes a duplicate Vanilla resource {digest.hex()}.')


if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('source',type=Path,help='Pack made in Resource packs, Build resource pack from data folder')
    parser.add_argument('key',help='Stable lowercase identifier with no version')
    parser.add_argument('--out',type=Path,default=Path(__file__).resolve().parent.parent/'resource_packs')
    args=parser.parse_args()
    print(json.dumps(prepare(args.source,args.key,args.out),indent=2))
