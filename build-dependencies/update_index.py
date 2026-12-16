"""Build the public updater index from the exact finished player ZIP."""
from pathlib import Path
import hashlib,json,re,struct,sys,zipfile

# First-install only. Existing updater clients must never install a loader
# into the game directory, or overwrite a loader from a different plugin.
LOADER_SHA256 = "d3e40bab0073e0aa6714d3b462293ec4c411c19d4d80a4b6aff172a0f75484ab"
OPTIONAL = {"cc-plugins/dinput8.dll", "cc-plugins/README.txt"}

def verify_optional(z, entry):
    if entry.filename.endswith(".dll"):
        if entry.file_size != 7168 or hashlib.sha256(z.read(entry)).hexdigest() != LOADER_SHA256:
            raise ValueError("Unexpected cc-plugins loader")
    elif entry.file_size > 4096 or z.read(entry) != (Path(__file__).parent / entry.filename).read_bytes():
        raise ValueError("Unexpected loader instructions")

def read_pack(f):
    f.seek(-12,2)
    n,magic=struct.unpack('<I8s',f.read(12))
    if magic!=b'CCTMETA1' or n>4096:
        raise ValueError('Pack metadata missing or malformed')
    f.seek(-12-n,2)
    meta=json.loads(f.read(n))
    if not re.fullmatch('[a-z0-9-]{1,100}',meta['key']) or not meta['name'].strip():
        raise ValueError('Invalid pack name or ID')
    return meta

def write_index(archive,version):
    if not re.fullmatch(r'[0-9]+\.[0-9]+\.[0-9]+',version):
        raise ValueError('Expected a stable version')
    target=archive.with_name('castle-telemetry-update.json')
    with archive.open('rb') as raw,zipfile.ZipFile(archive) as z:
        output=dict(schema=1,version=version,zip_size=archive.stat().st_size,
                    zip_sha256=hashlib.file_digest(raw,'sha256').hexdigest(),files=[])
        expected={f'castle-telemetry-studio-v{version}.exe':'studio',
                  f'plugins/castle-telemetry-art-v{version}.exe':'helper',
                  f'plugins/castle-telemetry-v{version}.dll':'dll','NOTICES.txt':'notices'}
        keys=set()
        optional=set(OPTIONAL)
        for e in z.infolist():
            if e.compress_type!=8 or e.flag_bits&1:
                raise ValueError('Use unencrypted ZIP Deflate entries')
            name=e.filename
            if name in optional:
                verify_optional(z, e)
                optional.remove(name)
                continue
            kind=expected.pop(name,None)
            if kind is None:
                if not re.fullmatch(r'resource_packs/castle-[A-Za-z0-9_.-]+\.cctpack',name):
                    raise ValueError(f'Unexpected file {name}')
                kind='pack'
            raw.seek(e.header_offset)
            header=raw.read(30)
            if header[:4]!=b'PK\x03\x04':raise ValueError('Invalid local header')
            n,m=struct.unpack_from('<HH',header,26)
            start=e.header_offset+30+n+m
            with z.open(e) as f:
                digest=hashlib.file_digest(f,'sha256').hexdigest()
                item=dict(name=Path(name).name,kind=kind,offset=start,compressed=e.compress_size,
                          size=e.file_size,sha256=digest)
                if kind=='pack':
                    meta=read_pack(f)
                    if meta['key'].startswith('custom-'):raise ValueError('Use a stable official key for a published pack')
                    if meta['key'] in keys:raise ValueError('Duplicate official pack identifier')
                    keys.add(meta['key'])
                    item['pack']=meta
            output['files'].append(item)
        if expected or optional or 'vanilla' not in keys:raise ValueError('Incomplete player archive')
    target.write_text(json.dumps(output,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
    print(f'Upload {archive.name} and {target.name} together on v{version}.')
    return target

if __name__=='__main__':
    if len(sys.argv)!=3:raise SystemExit('Usage: update_index.py PATH-TO-PLAYER-ZIP 0.7.1')
    write_index(Path(sys.argv[1]),sys.argv[2])
