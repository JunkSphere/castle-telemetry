"""Run after both builds. Python 3.11+ and pefile are required."""
from pathlib import Path
import argparse, hashlib, json, re, tomllib, zipfile
import pefile
from prepare_pack import check_vanilla_overlap
from update_index import LOADER_SHA256, OPTIONAL, write_index

root=Path(__file__).resolve().parent.parent
studio=root/'castle-telemetry-studio'
dll=root/'castle-telemetry'
version=tomllib.loads((studio/'Cargo.toml').read_text())['package']['version']
if not re.fullmatch(r'\d+\.\d+\.\d+', version):
    raise ValueError("Expected a numeric release version")
out=root/'releases'/version
out.mkdir(parents=True,exist_ok=True)
parser=argparse.ArgumentParser(description=__doc__)
parser.add_argument('--rust-build-dir', type=Path, default=studio/'target/x86_64-pc-windows-gnullvm/release')
selection = parser.add_mutually_exclusive_group()
selection.add_argument('--resource-packs', type=Path, default=root/'resource_packs',
                       help='Input directory for the SHA-256 verified Studio packs')
selection.add_argument('--without-packs', action='store_true', help='Build the software without the artwork files')
parser.add_argument('--essentials-only',action='store_true',help='Build only the portable Windows release')
parser.add_argument('--base-only',action='store_true',help='Include only Vanilla and Troll Mod for smaller transfers')
parser.add_argument('--source-only',action='store_true',help='Write only the source backup after validating binaries')
parser.add_argument('--max-compression',action='store_true',help='Use system libdeflate for the Windows archive (optional, Linux)')
args=parser.parse_args()
if (args.base_only and args.without_packs) or (args.essentials_only and args.source_only):
    parser.error('Choose only one package variant.')
rust=args.rust_build_dir

def sha_file(p):
    with p.open('rb') as fp:
        return hashlib.file_digest(fp,'sha256').hexdigest()

optional = [(root/'build-dependencies'/n, n) for n in sorted(OPTIONAL)]
if sha_file(root/'build-dependencies/cc-plugins/dinput8.dll') != LOADER_SHA256:
    raise ValueError('Expected the pinned cc-plugins loader')

# Immutable filenames belong to the pack format, not the current program version.
# Never enumerate the folder or copy unrelated data into a distribution.
pack_hashes = json.loads((root/'build-dependencies/packs.json').read_text(encoding='utf-8'))
for filename in pack_hashes:
    if not re.fullmatch(r'castle-[A-Za-z0-9_.-]+\.cctpack',filename) or '..' in filename:
        raise ValueError('Invalid pack filename')
packs = []
if not args.without_packs:
    for filename, expected in pack_hashes.items():
        if args.base_only and not filename.startswith(('castle-vanilla-','castle-troll-mod-','castle-playback-vanilla-','castle-playback-troll-')):
            continue
        path = args.resource_packs/filename
        if not path.is_file():
            parser.error(f'Missing {path}. Set --resource-packs DIR or choose --without-packs.')
        if sha_file(path) != expected:
            parser.error(f'Unexpected resource pack content in {path}')
        packs.append((path, 'resource_packs/'+filename))
check_vanilla_overlap(source for source, _ in packs)
guides=Path(__file__).resolve().parent
for guide in ['START_HERE.md','SOURCE_README.md']:
    (out/guide).write_text((guides/(guide+'.in')).read_text(encoding='utf-8').replace('@VERSION@',version),encoding='utf-8')

(out/'Rebuild-artwork.cmd').write_bytes((guides/'Rebuild-artwork.cmd.in').read_bytes().replace(b'@VERSION@',version.encode('ascii')))

# File names, version resources and the helper path in the plugin must agree.
# Reject mixed builds before creating either ZIP.
def artifact(stem,component,plugin=False):
    ext='dll' if plugin else 'exe'
    filename=f'{stem}-v{version}.{ext}'
    path=dll/'plugins'/filename if plugin else rust/f'{stem}.exe'
    data=path.read_bytes()
    pe=pefile.PE(data=data,fast_load=True)
    pe.parse_data_directories(directories=[pefile.DIRECTORY_ENTRY['IMAGE_DIRECTORY_ENTRY_RESOURCE']])
    info=pe.VS_FIXEDFILEINFO[0]
    meta=pe.FileInfo[0][0].StringTable[0].entries
    title=f'Castle Telemetry {component} v{version}'
    major,minor,patch=map(int,version.split('.'))
    fixed=(major<<16|minor,patch<<16)
    valid=(pe.FILE_HEADER.Machine==(0x14c if plugin else 0x8664)
           and (info.FileVersionMS,info.FileVersionLS)==fixed
           and (info.ProductVersionMS,info.ProductVersionLS)==fixed
           and info.FileType==(2 if plugin else 1)
           and meta[b'OriginalFilename']==filename.encode()
           and meta[b'FileDescription']==title.encode()
           and meta[b'ProductVersion']==meta[b'FileVersion']==version.encode())
    if not valid:
        raise ValueError(f'Incorrect release, title or architecture in {path}')
    if not plugin and pe.OPTIONAL_HEADER.Subsystem != 2:
        raise ValueError(f'{component} must use the Windows GUI subsystem to avoid a console window')
    if plugin and f'castle-telemetry-art-v{version}.exe\0'.encode("utf-16le") not in data:
        raise ValueError("The plugin does not reference its matching helper")
    if component=="Studio" and title.encode() not in data:
        raise ValueError("The versioned Studio window title is missing")
    dest=filename if component=="Studio" else 'plugins/'+filename
    return path,dest,dict(path=dest,description=title,bytes=len(data),sha256=hashlib.sha256(data).hexdigest())

bins=[artifact('castle-telemetry','Plugin',True),artifact('castle-telemetry-art','Artwork Helper'),artifact('castle-telemetry-studio','Studio')]
manifest=dict(release=version,platform="Windows x64 Studio and helper, x86 plugin",
              artifacts=[item for _,_,item in bins],
              resource_packs=[dict(path=name,bytes=path.stat().st_size,sha256=pack_hashes[path.name])
                              for path,name in packs])
(out/'build-manifest.json').write_text(json.dumps(manifest,indent=2)+'\n',encoding='utf-8')
# Only the verified packs may be bundled. Raw game files, captures and caches stay out.
def collect(folder,prefix,skip=()):
 for p in sorted(folder.rglob('*')):
  rel=p.relative_to(folder)
  if any(x in skip for x in rel.parts) or not p.is_file():continue
  if folder not in (studio,dll):
   yield p,(Path(prefix)/rel).as_posix()
   continue
  if p.is_symlink() or any(x.lower() in {'telemetry-logs','resource_packs','data','.venv'} for x in rel.parts):continue
  if p.name.startswith('.env') or p.suffix.lower() in {'.exe','.dll','.pdb','.pak','.swf','.xma','.zip','.7z','.ctactions','.cctpack','.cctpart','.dmp','.log','.key','.pem','.pfx','.jsonl','.rng'}:continue
  if p.suffix.lower()=='.cctlog':continue
  yield p,(Path(prefix)/rel).as_posix()
def make(name,entries,software=False):
 entries=list(entries);assert len({n for _,n in entries})==len(entries)
 sums=''.join(sha_file(p)+'  '+n+'\n' for p,n in entries)
 with zipfile.ZipFile(out/name,'w',compression=zipfile.ZIP_DEFLATED,compresslevel=9) as z:
  for p,n in entries:
   if software and args.max_compression:
    from tight_zip import add
    add(z,p,n)
   else:
    z.write(p,n,compresslevel=9)
  if not software: z.writestr('SHA256SUMS',sums)
 with zipfile.ZipFile(out/name) as z:
  assert len(z.namelist()) == len(entries)+(not software)
  if not software: assert z.read('SHA256SUMS') == sums.encode()
  for p,n in entries:
   with z.open(n) as fh:
    assert hashlib.file_digest(fh,'sha256').hexdigest()==sha_file(p), n
  if software:
   assert {n for n in z.namelist() if n.endswith('.cctpack')} == {n for _,n in packs}
  else:
   assert all(not n.endswith('.cctpack') for n in z.namelist())
 return {'name':name,'bytes':(out/name).stat().st_size,'sha256':sha_file(out/name),'files':len(entries)+(not software)}
def windows_files():
    # A single notice file keeps the install folder small. Copy complete license text.
    texts = [
        (studio/'LICENSE','Castle Telemetry'),
        (studio/'THIRD_PARTY.md','Rust crate inventory'),
        (studio/'tools/vendor/LICENSE.ethteck','tools/vendor/LICENSE.ethteck'),
        (dll/'third_party/CastleBots-LICENSE.txt','CastleBots'),
        (dll/'third_party/minhook/LICENSE.txt','MinHook'),
        (dll/'third_party/zstd/LICENSE','Zstandard'),
    ]
    texts.extend(collect(dll/'third_party/compiler-runtime','compiler-runtime'))
    texts.extend(collect(studio/'third_party_licenses','third_party_licenses'))
    notices=out/'NOTICES.txt'
    with notices.open('wb') as f:
        f.write(f'Castle Telemetry {version}\n\n'.encode())
        f.write(b'These licenses cover the software components. Game and mod assets remain subject to their own terms.\n')
        f.write(b'The optional third-party cc-plugins loader is supplied separately from the project code. See cc-plugins/README.txt.\n')
        f.write(b'The listed license files are reproduced below. Search this document for a filename to read it.\n')
        for path,title in texts:
            f.write(('\n\n---- '+title+' ----\n\n').encode())
            f.write(path.read_bytes())
    return [(p,name) for p,name,_ in bins]+packs+[(notices,'NOTICES.txt')]+optional

def source_files():
    result=[(out/'START_HERE.md','START_HERE.md'),(out/'build-manifest.json','BUILD_MANIFEST.json')]
    result.extend((p,'build-dependencies/'+name) for p,name in optional)
    for n in ['README.md','BUILDING.md','PUBLISHING.md','FEATURES.md','CHANGELOG.md','RELEASE_NOTES.md','LICENSE','.gitignore','.gitattributes']:
        result.append((root/n,n))
    for name in ['package_release.py','measure_intra_tick.py','enemy_spawns.py','build_installer.py','localize_studio.py','subset_studio_fonts.py','release_notes.py','packs.json','update_index.py','prepare_pack.py','build_playback.py','make_examples.py','restore_packs.py','tight_zip.py','START_HERE.md.in','SOURCE_README.md.in','Rebuild-artwork.cmd.in']:
        result.append((guides/name,'build-dependencies/'+name))
    if (guides/'pack-source.txt').is_file():
        result.append((guides/'pack-source.txt','build-dependencies/pack-source.txt'))
    installer = root/'installer'
    for path in sorted(installer.rglob('*')):
        if path.is_file() and not path.is_symlink() and path.suffix.lower() in {'.iss', '.isl', '.isi', '.ico', '.bmp', '.md', '.txt'}:
            result.append((path,path.relative_to(root).as_posix()))
    workflow=root/'.github/workflows/windows-release.yml'
    if workflow.is_file():
        result.append((workflow,'.github/workflows/windows-release.yml'))
    result+=list(collect(dll,'castle-telemetry',skip=('bin','build','plugins','__pycache__','.git','core_test','SHA256SUMS','artwork-test')))
    result+=list(collect(studio,'castle-telemetry-studio',skip=('target','dependency-metadata.json','__pycache__','.git')))
    return result

report=[]
if not args.source_only:
    # Use the same asset name for every tag so the latest-release link remains stable.
    filename='castle-telemetry-windows.zip'
    if args.without_packs: filename=f'castle-telemetry-windows-{version}-without-packs.zip'
    if args.base_only: filename=f'castle-telemetry-windows-{version}-base.zip'
    report.append(make(filename,windows_files(),software=True))
    if not args.without_packs and not args.base_only:
        write_index(out/filename,version)
if not args.essentials_only:
    report.append(make(f'castle-telemetry-community-source-{version}.zip',source_files()))
(out/'PACKAGE_MANIFEST.json').write_text(json.dumps(report,indent=2));print(json.dumps(report,indent=2))
