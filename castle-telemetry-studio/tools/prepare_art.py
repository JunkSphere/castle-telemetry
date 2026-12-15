#!/usr/bin/env python3
"""Offline static PAK/SWF artwork importer. Never executes ActionScript or edits input.
Python 3 + blowfish (for PAK) + Java + Castle-Crashers-capable JPEXS required.
A new output folder contains an asset manifest consumed by Studio's Embed artwork.
Sprite selection is explicit because character/helmet mappings are mod-dependent.
"""
import argparse, json, math, shutil, struct, subprocess, sys, xml.etree.ElementTree as ET
from pathlib import Path

def svg_frame_bounds(path):
    """Get the world rect from a unit-zoom FFDec sprite export without loading its paths."""
    with Path(path).open("rb") as stream:
        tags = ET.iterparse(stream, events=("start",))
        root = next(tags)[1]
        layer = next(tags)[1]
        if root.tag.split("}")[-1] != "svg" or layer.tag.split("}")[-1] != "g":
            raise ValueError("Expected a frame and its outer transform")
        transform = layer.get("transform", "")
        if not transform.startswith("matrix(") or not transform.endswith(")"):
            raise ValueError("Expected the frame origin in an SVG matrix")
        a, b, c, d, tx, ty = map(float, transform[7:-1].replace(",", " ").split())
        width, height = (float(root.get(k, "").removesuffix("px")) for k in ("width", "height"))
        if (a,b,c,d) != (1,0,0,1) or not all(map(math.isfinite,(tx,ty,width,height))) or min(width,height) <= 0:
            raise ValueError("Expected a unit-zoom, translation-only frame")
        return [-tx, -ty, width-tx, height-ty]

def swf_for_export(data):
    """Correct a short FWS length in a decoded copy using its top-level End tag."""
    if data[:3] != b'FWS':
        return data  # Compressed SWF headers describe the uncompressed length.
    if len(data) < 9:
        raise ValueError('Truncated FWS header')
    declared = struct.unpack_from('<I', data, 4)[0]
    if declared > len(data):
        raise ValueError('FWS declares more bytes than the PAK contains')
    if declared == len(data):
        return data
    # The frame rectangle starts with a five-bit signed field width.
    rect_size = (5 + 4 * (data[8] >> 3) + 7) // 8
    pos = 8 + rect_size + 4  # rectangle, frame rate, frame count
    if pos > len(data):
        raise ValueError('Truncated FWS movie header')
    expected_frames = struct.unpack_from('<H', data, pos - 2)[0]
    frames = 0
    while pos + 2 <= len(data):
        header = struct.unpack_from('<H', data, pos)[0]
        pos += 2
        kind, size = header >> 6, header & 63
        if size == 63:
            if pos + 4 > len(data):
                break
            size = struct.unpack_from('<I', data, pos)[0]
            pos += 4
        if size > len(data) - pos:
            break
        pos += size
        if kind == 1:
            frames += 1
        if kind == 0:
            if size or frames != expected_frames:
                break
            # Retail PAKs can retain a pre-PIXL length and trailing alignment.
            # Only the temporary export copy needs the exact movie boundary.
            return data[:4] + struct.pack('<I', pos) + data[8:pos]
    raise ValueError('Could not verify the End tag and frame count of the short-header FWS')

def display(tags, frame):
    placed={};f=1
    for tag in tags:
        kind=tag.get('type','');depth=tag.get('depth')
        if kind=='ShowFrameTag':
            if f==frame:return placed
            f+=1
        elif kind.startswith('PlaceObject') and depth is not None:
            item=dict(placed.get(depth,{})) if tag.get('placeFlagMove')=='true' else {}
            item.update({k:v for k,v in tag.attrib.items() if k in ('characterId','name')})
            matrix=tag.find('matrix')
            if matrix is not None:item['matrix']=matrix.attrib
            placed[depth]=item
        elif kind.startswith('RemoveObject'):placed.pop(depth,None)
    return placed

def matrix(d):
    d=d or {};return (float(d.get('scaleX',1)),float(d.get('rotateSkew0',0)),float(d.get('rotateSkew1',0)),float(d.get('scaleY',1)),float(d.get('translateX',0)),float(d.get('translateY',0)))
def point(m,x,y):a,b,c,d,e,f=m;return (a*x+c*y+e,b*x+d*y+f)
def compose(a,b):
    x,y,z,w,e,f=b
    p=point(a,e,f);q=point(a,e+x,f+y);r=point(a,e+z,f+w)
    return (q[0]-p[0],q[1]-p[1],r[0]-p[0],r[1]-p[1],p[0],p[1])
def union(rects):
    r=[v for v in rects if v is not None]
    return [min(v[0] for v in r),min(v[1] for v in r),max(v[2] for v in r),max(v[3] for v in r)] if r else None

def literal_type(node):
    # Both known encodings assign one integer to n_type, with no branches.
    # One names the property directly inside ActionPush, the other uses a pool.
    prefixes = (b'\x96\x0d\x00\x00n_type\x00\x07',
                bytes.fromhex('88090001006e5f7479706500960200080096050007'))
    for action in node.findall('./subTags/item[@type="DoActionTag"]'):
        b=bytes.fromhex(action.get('actionBytes',''))
        for prefix in prefixes:
            if b.startswith(prefix) and b[len(prefix)+4:]==b'\x1d\0':
                return struct.unpack_from('<i',b,len(prefix))[0]
    return 0

class Movie:
    def __init__(self,root):
        self.root=root;self.defs={}
        for tag in root.findall('./tags/item'):
            for key in ('spriteId','shapeId','characterID','characterId'):
                if tag.get('type','').startswith('Define') and tag.get(key):self.defs[int(tag.get(key))]=tag;break
        self.cache={}
    def tags(self,id):return self.defs[id].find('subTags')
    def bounds(self,id,seen=()):
        if id in self.cache:return self.cache[id]
        if id in seen or len(seen)>32:return None
        node=self.defs.get(id)
        if node is None:return None
        rect=node.find('shapeBounds')
        if rect is None:rect=node.find('bounds')
        if rect is not None:return [float(rect.get(k,0)) for k in ('Xmin','Ymin','Xmax','Ymax')]
        tags=node.find('subTags');result=[]
        if tags is not None:
            for f in range(1,min(int(node.get('frameCount',1)),10000)+1):
                for obj in display(tags,f).values():
                    b=self.bounds(int(obj.get('characterId',0)),seen+(id,))
                    if b is None:continue
                    m=matrix(obj.get('matrix'));p=[point(m,x,y) for x in (b[0],b[2]) for y in (b[1],b[3])]
                    result.append([min(x for x,y in p),min(y for x,y in p),max(x for x,y in p),max(y for x,y in p)])
        self.cache[id]=union(result);return self.cache[id]
    def game(self):
        tags=self.root.find('tags');id=None
        for _ in range(8):
            obj=next((o for o in display(tags,1).values() if o.get('name')=='game'),None)
            if not obj:break
            id=int(obj['characterId']);tags=self.tags(id)
        if id is None:raise ValueError('No authored game instance found; use --sprite-id')
        return id
    def geometry(self,id):
        lines=[];points=[]
        def walk(id,m,path,depth):
            if depth>32:raise ValueError('Nested BSP objects exceed limit')
            node=self.defs.get(id)
            if node is None or node.find('subTags') is None:return
            children=display(node.find('subTags'),1);named={o.get('name'):o for o in children.values() if o.get('name')}
            if 'bsp1' in named and 'bsp2' in named:
                ends=[]
                for n in ('bsp1','bsp2'):
                    mm=compose(m,matrix(named[n].get('matrix')));p=point(mm,0,0);ends.append([p[0]/20,p[1]/20])
                lines.append(dict(a=ends[0],b=ends[1],kind=literal_type(node),label=path));return
            if 'trailnode' in named:
                p=point(compose(m,matrix(named['trailnode'].get('matrix'))),0,0);points.append(dict(xy=[p[0]/20,p[1]/20],label=path));return
            for d,o in children.items():walk(int(o.get('characterId',0)),compose(m,matrix(o.get('matrix'))),path+'/'+o.get('name','depth'+d),depth+1)
        for depth,o in display(self.tags(id),2).items():walk(int(o.get('characterId',0)),matrix(o.get('matrix')),o.get('name','depth'+depth),0)
        return lines,points

def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('input',type=Path);p.add_argument('--ffdec',type=Path,required=True);p.add_argument('--output',type=Path,required=True)
    p.add_argument('--scene');p.add_argument('--sprite-id',type=int);p.add_argument('--frame',type=int);p.add_argument('--role',choices=['player','enemy','ally']);p.add_argument('--match',default='{}',help='Exact appearance JSON selectors')
    p.add_argument('--size',nargs=2,type=float,default=[45,65]);p.add_argument('--profile',default='castle_crashers');p.add_argument('--java',default='java')
    a=p.parse_args();a.output.mkdir(parents=True,exist_ok=False);work=a.output/'work';work.mkdir()
    source=a.input.resolve();swf=source
    if source.suffix.lower()=='.pak':
        sys.path.insert(0,str(Path(__file__).resolve().parent/'vendor'));import decrypt_asset as d
        name,data=d.unzip_to_cok6_nrec(source);raw=d.blowfish_decrypt(name,data);d.validate_checksum(raw)
        if raw[:4] in (b'PDAG',b'GADP'):
            dest=a.output/(source.stem+'.pdag');dest.write_bytes(raw);print('Decrypted BSP:',dest,'; import with Studio import-bsp');return
        swf=work/(source.stem+'.swf');swf.write_bytes(swf_for_export(d.decrypted_to_swf(raw)))
    command=[a.java,'-Djava.io.tmpdir='+str(work.resolve()),'-jar',str(a.ffdec.resolve()),'-swfProfile',a.profile]
    xml=work/'movie.xml'
    subprocess.run(command+['-swf2xml',str(swf),str(xml)],check=True,stdout=subprocess.DEVNULL)
    movie=Movie(ET.parse(xml).getroot());id=a.sprite_id if a.sprite_id is not None else movie.game()
    rect=movie.bounds(id)
    if not rect:raise ValueError('Sprite has no statically readable bounds; inspect this PAK in JPEXS')
    frames=int(movie.defs[id].get('frameCount',1));frame=a.frame or (3 if frames>=3 else 1)
    if frame<1 or frame>frames:raise ValueError('Requested frame outside sprite')
    width=(rect[2]-rect[0])/20;height=(rect[3]-rect[1])/20
    if width<=0 or height<=0:raise ValueError('Invalid sprite bounds')
    zoom=min(1.,4096/max(width,height))
    dest=work/'export'
    subprocess.run(command+['-selectid',str(id),'-select',f'{id}:{frame}','-zoom',str(zoom),'-format','sprite:png','-export','sprite',str(dest),str(swf)],check=True,stdout=subprocess.DEVNULL)
    pngs=list(dest.rglob('*.png'))
    if len(pngs)!=1:raise ValueError('Expected exactly one static PNG; inspect JPEXS export')
    image=a.output/'art.png';shutil.copyfile(pngs[0],image)
    m=dict(version=1,images=[dict(id='art',file='art.png')],scenes=[],sprites=[])
    if a.role:
        m['sprites']=[dict(image='art',role=a.role,scene=a.scene or '',properties=json.loads(a.match),size=a.size,pivot=[.5,1.])]
    else:
        lines,points=movie.geometry(id)
        placement=[x/20 for x in rect]
        with image.open('rb') as f:
            header=f.read(24)
        if not header.startswith(b'\x89PNG\r\n\x1a\n') or len(header)<24:
            raise ValueError('Missing exported PNG header')
        raster=struct.unpack_from('>II',header,16)
        def fits(r):
            return all(abs((r[i+2]-r[i])*zoom-raster[i]) <= 1.05 for i in (0,1))
        # Some nested clips extend beyond the simple union of SWF shape
        # bounds. Recover the exporter's own origin instead of stretching.
        if not fits(placement):
            frame_dir=work/'frame'
            subprocess.run(command+['-selectid',str(id),'-select',f'{id}:{frame}','-zoom','1','-format','sprite:svg','-export','sprite',str(frame_dir),str(swf)],check=True,stdout=subprocess.DEVNULL,timeout=90)
            frames=list(frame_dir.rglob('*.svg'))
            if len(frames)!=1:
                raise ValueError('Expected exactly one frame for the sprite rectangle')
            placement=svg_frame_bounds(frames[0])
            if not fits(placement):
                raise ValueError('Raster and vector frame sizes disagree. Verify the level bounds in JPEXS.')
        m['scenes']=[dict(name=a.scene or source.stem.lower(),source='Authored static game object, frame-2 BSP endpoints before runtime snapping, '+source.name,layers=[dict(image='art',rect=placement)],lines=lines,points=points)]
    (a.output/'manifest.json').write_text(json.dumps(m,indent=2)+'\n')
    print('Created',a.output/'manifest.json','sprite',id,'frame',frame,'; verify alignment in Studio before sharing')
if __name__=='__main__':main()
