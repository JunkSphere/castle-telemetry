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
    subprocess.run([b.compiler(),'/Qp',f'/DAppVersion={version}', f'/DPayloadDir={payload}',
                    f'/O{out}',(root/'installer/setup.iss').resolve()],check=True)
    return out/b.SETUP
old=compile_setup(Path('previous'),'0.9.0')
# No installation from this second wizard. Only open maintenance and select the old uninstaller.
for path in list(payload.rglob('*0.9.0.*')):
    shutil.copyfile(path,path.with_name(path.name.replace('0.9.0','0.9.2')))
new=compile_setup(Path('.'),'0.9.2')
quiet=['/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/LANG=enGB']
subprocess.run([old,*quiet,'/TASKS=associations'], check=True,timeout=90)
print('Before',list(p.name for p in app.rglob('*')))
assert (app/'unins000.exe').is_file()
callback=c.WINFUNCTYPE(w.BOOL,w.HWND,w.LPARAM)
def controls(parent=0):
    items=[]
    @callback
    def add(hwnd,_):
        if u.IsWindowVisible(hwnd):
            items.append(hwnd)
        return True
    if parent: u.EnumChildWindows(parent,add,0)
    else: u.EnumWindows(add,0)
    return items
def name(hwnd):
    buf=c.create_unicode_buffer(512)
    u.GetWindowTextW(hwnd,buf,len(buf))
    return buf.value
def cls(hwnd):
    buf=c.create_unicode_buffer(128)
    u.GetClassNameW(hwnd,buf,len(buf))
    return buf.value
def box(hwnd):
    r=w.RECT()
    assert u.GetWindowRect(hwnd,c.byref(r))
    return r.left,r.top,r.right-r.left,r.bottom-r.top
def wait(fn,sec=15):
    t=time.monotonic()
    while time.monotonic()-t < sec:
        r=fn()
        if r:return r
        time.sleep(.12)
    print('Wizard windows:',[(cls(h),name(h)) for h in controls() if 'telemetry' in name(h).lower() or cls(h) in ['TWizardForm','#32770']])
    raise RuntimeError('Timed out')
def capture(hwnd,tag):
    _,_,width,height=box(hwnd)
    dc=u.GetWindowDC(hwnd)
    mem=g.CreateCompatibleDC(dc)
    bmp=g.CreateCompatibleBitmap(dc,width,height)
    oldbmp=g.SelectObject(mem,bmp)
    assert u.PrintWindow(hwnd,mem,2) or u.PrintWindow(hwnd,mem,0)
    g.SelectObject(mem,oldbmp)
    size=width*height*4
    hdr=struct.pack('<IiiHHIIiiII',40,width,height,1,32,0,size,0,0,0,0)
    data=c.create_string_buffer(size)
    assert g.GetDIBits(mem,bmp,0,height,data,c.create_string_buffer(hdr),0)
    (shots/f'{tag}.bmp').write_bytes(struct.pack('<2sIHHI',b'BM',54+size,0,0,54)+hdr+data.raw)
    g.DeleteObject(bmp)
    g.DeleteDC(mem)
    u.ReleaseDC(hwnd,dc)
def click(h):
    assert u.PostMessageW(h,0xf5,0,0)
    time.sleep(.35)
def visible(h):
    return [(cls(x),name(x),box(x)) for x in controls(h) if cls(x) in ['TNewButton','TNewRadioButton','Button']]
def button(h,label):
    return next((x for x in controls(h) if name(x).replace('&','')==label and u.IsWindowEnabled(x)),None)
proc=subprocess.Popen([new,'/SP-','/LANG=enGB','/NORESTART'])
wizard=wait(lambda: next((h for h in controls() if cls(h)=='TWizardForm' and 'Castle Telemetry' in name(h)),None))
time.sleep(.35)
print('Welcome',visible(wizard))
click(wait(lambda:button(wizard,'Next')))
print('Maintenance',visible(wizard))
capture(wizard,'update')
rows=sorted((x for x in controls(wizard) if cls(x)=='TNewRadioButton'),key=lambda x:box(x)[1])
assert len(rows)==3
assert all(box(h)[0]>box(u.GetParent(h))[0] for h in rows)
assert [u.SendMessageW(x,0xf0,0,0) for x in rows]==[1,0,0]
for i in (1,2):
    click(rows[i])
    assert [u.SendMessageW(x,0xf0,0,0) for x in rows]==[int(i==j) for j in range(3)]
capture(wizard,'remove')
click(button(wizard,'Next'))
# Click only the test wizard's and registered uninstaller's confirmations.
handled=set()
def pid(h):
    proc=w.DWORD()
    u.GetWindowThreadProcessId(h,c.byref(proc))
    return proc.value
owner=pid(wizard)
for step in range(55):
    time.sleep(.25)
    for d in controls():
        if d==wizard or not (pid(d)==owner or 'castle telemetry' in name(d).lower() or
                (cls(d)=='#32770' and any('Castle Telemetry Studio' in name(x) for x in controls(d)))):continue
        if d not in handled:
            print('Dialog',cls(d),name(d),visible(d),[name(x)[:130] for x in controls(d)][:8])
            handled.add(d)
        if cls(d) in ('#32770','TTaskDialogForm','TNewMessageForm'):
            choice=button(d,'Yes') or button(d,'OK')
            if choice:click(choice)
    if proc.poll() is not None and not (app/'unins000.exe').exists():break
time.sleep(1)
print('Setup code',proc.poll(),'remaining',list(str(p.relative_to(app)) for p in app.rglob('*')),'folder',app.is_dir())
assert not (app/'unins000.exe').exists()
assert not (app/'castle-telemetry-studio-v0.9.0.exe').exists()
