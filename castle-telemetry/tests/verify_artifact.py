"""Check the generated DLL export/dependency/profile contract (requires pefile)."""
import hashlib,json,sys
from pathlib import Path
import pefile
root=Path(__file__).resolve().parents[1];p=pefile.PE(str(root/'bin/dinput8.dll'))
assert p.FILE_HEADER.Machine==0x14c and p.OPTIONAL_HEADER.Magic==0x10b
names={s.name.decode() for s in p.DIRECTORY_ENTRY_EXPORT.symbols}
expected={'DirectInput8Create','DllCanUnloadNow','DllGetClassObject','DllRegisterServer','DllUnregisterServer','CastleTelemetry_Stop','plugin_init','plugin_deinit'}
assert names==expected,names
imports=sorted(x.dll.decode() for x in p.DIRECTORY_ENTRY_IMPORT)
assert not any(s.lower() in {'ws2_32.dll','wininet.dll','winhttp.dll','libstdc++-6.dll','libgcc_s_dw2-1.dll','libwinpthread-1.dll'} for s in imports)
assert p.OPTIONAL_HEADER.DllCharacteristics&0x140==0x140
profile=json.loads((root/'docs/profile.json').read_text())
assert len(profile['blocks'])==31
for b in profile['blocks']:assert len(bytes.fromhex(b['bytes']))==len(bytes.fromhex(b['mask']))==b['size']
print(json.dumps({'dll_sha256':hashlib.sha256((root/'bin/dinput8.dll').read_bytes()).hexdigest(),'architecture':'PE32/i386','exports':sorted(names),'dependencies':imports,'ASLR':True,'NX':True,'guard_regions':len(profile['blocks']),'guard_bytes':sum(b['size'] for b in profile['blocks']),'status':'PASS'},indent=2))
