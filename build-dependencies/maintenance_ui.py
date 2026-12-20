"""One-off maintenance UI regression on an isolated Windows runner."""
import ctypes as c
from ctypes import wintypes as w
import os, shutil, subprocess, sys, time, zipfile, struct, winreg
from pathlib import Path
import build_installer as b

assert os.environ['RUNNER_ENVIRONMENT']=='github-hosted' and os.name=='nt'
u=c.windll.user32
g=c.windll.gdi32
u.SetProcessDPIAware()
app=Path(os.environ['LOCALAPPDATA'])/'Programs/Castle Telemetry Studio'
scratch=Path(os.environ['RUNNER_TEMP'])/'Maintenance test'
assert not app.exists() and not scratch.exists()
shots=Path('captures')
shots.mkdir()
payload=scratch/'payload'
with zipfile.ZipFile(next(Path('old').rglob('*-without-packs.zip'))) as z:
    z.extractall(payload)
(payload/'resource_packs').mkdir()
(payload/'resource_packs/test.cctpack').write_bytes(b'Pack fixture')
shutil.copyfile('previous/castle-telemetry/castle-telemetry.ini',payload/'castle-telemetry.ini')
b.language_file(payload)
b.previous_plugins('0.9.0',payload/'legacy-plugins.txt')
def compile_setup(root, version):
    out=scratch/version
    out.mkdir()
    subprocess.run([b.compiler(),f'/DAppVersion={version}', f'/DPayloadDir={payload}',
                    f'/O{out}',(root/'installer/setup.iss').resolve()],check=True)
    return out/b.SETUP
old=compile_setup(Path('previous'),'0.9.0')
with zipfile.ZipFile(next(Path('new').rglob('*-without-packs.zip'))) as z:
    z.extractall(payload)
shutil.copyfile('castle-telemetry/castle-telemetry.ini',payload/'castle-telemetry.ini')
b.previous_plugins('0.9.2',payload/'legacy-plugins.txt')
logs=scratch/'telemetry-logs'
new=compile_setup(Path('.'),'0.9.2')
quiet=['/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/LANG=enGB']
game=scratch/'owned'
game.mkdir()
(game/'castle.exe').write_bytes(b'Mock game')
subprocess.run([new,*quiet,f'/CTGame={game}',f'/CTRecordings={logs}',f'/LOG={scratch}/install.log'],check=True)
print('Installation of',list(p.name for p in game.rglob('*')))
with winreg.OpenKey(winreg.HKEY_CURRENT_USER,r'Software\CastleTelemetryStudio\Setup') as k:
    for i in range(winreg.QueryInfoKey(k)[1]):
        print('Installation key',winreg.EnumValue(k,i))
subprocess.run([app/'unins000.exe',*quiet,f'/LOG={scratch}/un.log'],check=True)
time.sleep(1)
for f in ('install.log','un.log'):
    for line in (scratch/f).read_text(encoding='utf-8-sig',errors='replace').splitlines():
        if any(n in line.lower() for n in ['probe','error','denied','dinput8','ownedloader','failed','setup step','exception','cannot','uninstall successful']):
            print('Dialog',line)
print('Setup code remaining',list(str(p.relative_to(game)) for p in game.rglob('*')))
assert not (game/'dinput8.dll').exists()
