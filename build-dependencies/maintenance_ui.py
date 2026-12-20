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
subprocess.run([old,*quiet,f'/CTRecordings={logs}','/TASKS=associations'], check=True,timeout=90)
print('Before',list(p.name for p in app.rglob('*')))
assert (app/'unins000.exe').is_file()
recording=logs/'sample.cctlog'
header=b'CCTLOG01\x01\0\0\0\x10\0\0\0'
recording.write_bytes(header)
profile=Path(os.environ['APPDATA'])/'CastleCrashersCommunity/CastleTelemetryStudio/config'
local=Path(os.environ['LOCALAPPDATA'])/'CastleTelemetryStudio'
assert local.is_dir() and profile.is_dir()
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
def inspect():
    return [(cls(d),name(d),visible(d),[name(x)[:180] for x in controls(d)][:8]) for d in controls()
            if 'telemetry' in name(d).lower() or cls(d) in ('#32770','TSetupForm','TWizardForm')]
def dialog(title, control):
    return next((d for d in controls() if name(d)==title and button(d,control)),None)
def remove_dialog():
    form=wait(lambda:dialog('Uninstall Studio','Uninstall Studio'))
    box,=[x for x in controls(form) if cls(x)=='TNewCheckBox']
    assert not u.SendMessageW(box,0xf0,0,0)
    return form,box
try:
    print('Dialog', inspect())
    form,check=remove_dialog()
    capture(form,'keep')
    click(button(form,'Uninstall Studio'))
    for n in range(48):
        time.sleep(.22)
        if proc.poll() is not None:break
        for d in controls():
            if cls(d)=='#32770' and name(d)=='Setup':
                print('Dialog',name(d),[name(x) for x in controls(d)])
                if button(d,'OK'):click(button(d,'OK'))
    print('Setup code',proc.poll(),'remaining',list(str(p.relative_to(app)) for p in app.rglob('*')),
          'folder',app.is_dir(),'settings',profile.exists(),local.exists())
    assert not app.exists() and not profile.exists() and not local.exists()
    assert recording.read_bytes()==header
    print('Installation of 0.9.0 removed, recording preserved')
    subprocess.run([new,*quiet,'/TASKS=associations',f'/CTRecordings={logs}'],check=True,timeout=90)
    proc=subprocess.Popen([app/'unins000.exe','/NORESTART'])
    d=wait(lambda:next((d for d in controls() if 'Castle Telemetry Studio' in name(d) and button(d,'Yes')),None))
    click(button(d,'Yes'))
    form,check=remove_dialog()
    click(check)
    assert u.SendMessageW(check,0xf0,0,0)
    click(button(form,'Uninstall Studio'))
    hold=wait(lambda:dialog('Uninstall Studio','Hold to delete recordings'))
    submit=button(hold,'Hold to delete recordings')
    capture(hold,'hold')
    click(submit)
    assert u.IsWindowVisible(hold) and recording.is_file()
    bar,=[x for x in controls(hold) if 'ProgressBar' in cls(x)]
    def progress():return u.SendMessageW(bar,0x408,0,0)
    u.SetForegroundWindow(hold)
    time.sleep(.2)
    assert u.GetForegroundWindow()==hold
    x,y,width,height=box(submit)
    u.SetCursorPos(x+width//2,y+height//2)
    time.sleep(.15)
    u.mouse_event(2,0,0,0,0)
    try:
        time.sleep(.55)
        print('Dialog mouse progress',progress())
        capture(hold,'progress')
        assert 0<progress()<65535
        u.SetCursorPos(x+width//2,y-10)
        time.sleep(.2)
        assert progress()==0
    finally:
        u.mouse_event(4,0,0,0,0)
    assert recording.is_file()
    def space(seconds):
        assert u.GetForegroundWindow()==hold
        u.keybd_event(32,0,0,0)
        try:time.sleep(seconds)
        finally:u.keybd_event(32,0,2,0)
        time.sleep(.25)
    space(.55)
    assert u.IsWindowVisible(hold) and progress()==0 and recording.is_file()
    space(2.35)
    assert not u.IsWindowVisible(hold)
    for n in range(50):
        time.sleep(.2)
        for d in controls():
            if 'Castle Telemetry Studio' in name(d) and button(d,'OK'):
                print('Dialog',name(d),[name(x) for x in controls(d)])
                click(button(d,'OK'))
        if not app.exists() and proc.poll() is not None:break
    assert not app.exists() and not logs.exists() and not profile.exists() and not local.exists()
    print('All hold tests passed, 0.9.2 removed with recordings and folder')
    subprocess.run([new,*quiet,'/TASKS=associations',f'/CTRecordings={logs}'],check=True,timeout=90)
    proc=subprocess.Popen([new,'/SP-','/LANG=fr','/NORESTART'])
    wizard=wait(lambda: next((h for h in controls() if cls(h)=='TWizardForm' and 'Castle Telemetry' in name(h)),None))
    time.sleep(.35)
    print('French Welcome',visible(wizard))
    click(wait(lambda:button(wizard,'Suivant')))
    rows=sorted((x for x in controls(wizard) if cls(x)=='TNewRadioButton'),key=lambda x:box(x)[1])
    print('French maintenance',visible(wizard))
    capture(wizard,'french')
    assert len(rows)==3
    assert [u.SendMessageW(x,0xf0,0,0) for x in rows]==[1,0,0]
    click(rows[2])
    click(button(wizard,'Suivant'))
    for n in range(100):
        time.sleep(.22)
        for d in controls():
            if 'Castle Telemetry Studio' in name(d) or name(d) in ('Uninstall Studio','Désinstaller Studio'):
                choice=button(d,'Yes') or button(d,'Oui') or button(d,'OK') or button(d,'Uninstall Studio') or button(d,'Désinstaller Studio')
                if choice and cls(d) in ('TSetupForm','#32770'):click(choice)
        if proc.poll() is not None:break
    assert not app.exists() and logs.exists() and proc.poll() is not None
    print('French repair and removal completed')

except Exception:
    print('Dialog on failure',inspect())
    raise
b.smoke_test('0.9.2',new,payload,verify_choices=True)
