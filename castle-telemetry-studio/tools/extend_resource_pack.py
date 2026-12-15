"""Combine an existing art edition and XWMA in one CCTVAN01 file. Local release tooling."""
import hashlib, pathlib, struct, argparse

def add(pages,raw,base):
    key=hashlib.sha256(raw).digest()
    for source in (base,pages):
        if key in source:
            if source[key]!=raw:
                raise ValueError("Same SHA-256 but different bytes. Refusing to merge these resources.")
            return False
    pages[key]=raw
    return True

def load(path):
    pages={}
    with path.open('rb') as f:
        magic,count=struct.unpack('<8sI',f.read(12))
        if magic!=b'CCTVAN01':raise ValueError("Unexpected pack format")
        index=[struct.unpack('<32sI',f.read(36)) for _ in range(count)]
        for key,n in index:
            b=f.read(n)
            if len(b)!=n or hashlib.sha256(b).digest()!=key or not add(pages,b,{}):
                raise ValueError("Bad input pack")
        if f.read(1):raise ValueError("Trailing data")
    return pages

def build(art,data,output,base=None):
    parent=load(base) if base else {}
    pages={}
    for b in load(art).values():add(pages,b,parent)
    original=len(pages)
    total=0
    for folder in ("sounds","music"):
        for path in sorted((data/folder).glob("*.xma")):
            raw=path.read_bytes()
            if raw[:4]!=b"RIFF" or raw[8:12]!=b"XWMA":
                raise ValueError(f"Unexpected audio type in {path.name}")
            add(pages,raw,parent)
            total+=1
    header=b"CCTVAN01"+struct.pack("<I",len(pages))
    header+=b"".join(k+struct.pack("<I",len(pages[k])) for k in sorted(pages))
    with output.open("xb") as f:
        f.write(header)
        for key in sorted(pages):f.write(pages[key])
    if load(output)!=pages:raise ValueError("Pack round trip failed")
    print("files",total,"original",original,"pages",len(pages))
    print("index",hashlib.sha256(header).hexdigest())
    with output.open('rb') as f:print("pack",hashlib.file_digest(f,'sha256').hexdigest())

if __name__ == "__main__":
    p=argparse.ArgumentParser(description=__doc__)
    for arg in ("art","data","output"):p.add_argument(arg,type=pathlib.Path)
    p.add_argument("--base",type=pathlib.Path)
    args=p.parse_args()
    build(args.art,args.data,args.output,args.base)
