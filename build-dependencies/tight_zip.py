"""Optional Linux release compressor. The archive stays standard ZIP Deflate.

Python still writes headers, CRCs and the directory. package_release.py
reopens the result and checks each entry against its input file.
"""
import ctypes as c
import zipfile

lib=c.CDLL('libdeflate.so.0')
P=c.c_void_p;N=c.c_size_t
alloc=lib.libdeflate_alloc_compressor;alloc.argtypes=[c.c_int];alloc.restype=P
free=lib.libdeflate_free_compressor;free.argtypes=[P];free.restype=None
deflate=lib.libdeflate_deflate_compress;deflate.argtypes=[P,P,N,P,N];deflate.restype=N
def compress(raw,level=12):
 cp=alloc(level);assert cp
 try:
  size=len(raw)+len(raw)//32+100000;buf=c.create_string_buffer(size)
  n=deflate(cp,raw,len(raw),buf,size);assert n>0
  return buf[:n]
 finally:free(cp)

class Encoded:
    def __init__(self, data):
        self.data = data

    def compress(self, chunk):
        return b''

    def flush(self):
        return self.data

def add(z, path, name):
    raw = path.read_bytes()
    info = zipfile.ZipInfo(name)
    info.compress_type = zipfile.ZIP_DEFLATED
    info.create_system = 0
    info.external_attr = 32
    with z.open(info, 'w') as entry:
        if not hasattr(entry, '_compressor'):
            raise RuntimeError('Run without --max-compression on this Python version.')
        entry._compressor = Encoded(compress(raw))
        entry.write(raw)
    print('Packed', name, flush=True)
