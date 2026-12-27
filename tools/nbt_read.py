import gzip, struct, sys, json

class R:
    def __init__(s,b): s.b=b; s.i=0
    def u1(s):
        v=s.b[s.i]; s.i+=1; return v
    def i1(s):
        v=struct.unpack_from('>b',s.b,s.i)[0]; s.i+=1; return v
    def i2(s):
        v=struct.unpack_from('>h',s.b,s.i)[0]; s.i+=2; return v
    def i4(s):
        v=struct.unpack_from('>i',s.b,s.i)[0]; s.i+=4; return v
    def i8(s):
        v=struct.unpack_from('>q',s.b,s.i)[0]; s.i+=8; return v
    def f4(s):
        v=struct.unpack_from('>f',s.b,s.i)[0]; s.i+=4; return v
    def f8(s):
        v=struct.unpack_from('>d',s.b,s.i)[0]; s.i+=8; return v
    def string(s):
        n=struct.unpack_from('>H',s.b,s.i)[0]; s.i+=2
        v=s.b[s.i:s.i+n].decode('utf-8','replace'); s.i+=n; return v

def payload(r,t):
    if t==1: return r.i1()
    if t==2: return r.i2()
    if t==3: return r.i4()
    if t==4: return r.i8()
    if t==5: return r.f4()
    if t==6: return r.f8()
    if t==7:
        n=r.i4(); v=r.b[r.i:r.i+n]; r.i+=n; return v
    if t==8: return r.string()
    if t==9:
        et=r.u1(); n=r.i4(); return [payload(r,et) for _ in range(n)]
    if t==10:
        d={}
        while True:
            tt=r.u1()
            if tt==0: return d
            name=r.string()
            d[name]=payload(r,tt)
    if t==11:
        n=r.i4(); return [r.i4() for _ in range(n)]
    if t==12:
        n=r.i4(); return [r.i8() for _ in range(n)]
    raise ValueError(t)

def load(path):
    raw=open(path,'rb').read()
    if raw[:2]==b'\x1f\x8b': raw=gzip.decompress(raw)
    r=R(raw)
    t=r.u1(); assert t==10
    r.string()
    return payload(r,10)

if __name__=='__main__':
    d=load(sys.argv[1])
    print(list(d.keys()))
    pal=d.get('palette',[]); blocks=d.get('blocks',[])
    print('palette',len(pal),'blocks',len(blocks))
    print('size',d.get('size'))
    print([p.get('Name') for p in pal][:20])
