# -*- coding: utf-8 -*-
"""完整交换探针：connect→greeting→2000→response。 generous 超时，逐段报告。
另测：不发任何帧只收 greeting（纯 s2c 会话，最简黄金回放候选）。"""
import socket, time, sys

def enc6(d):
    if isinstance(d,str): d=d.encode()
    o=bytearray();a=0;b=0
    for x in d:
        a|=x<<b;b+=8
        while b>=6:o.append(0x3C+(a&0x3F));a>>=6;b-=6
    if b:o.append(0x3C+(a&0x3F))
    return bytes(o)

def dec6(t):
    o=bytearray();a=0;b=0
    for c in t:
        if not(0x3C<=c<=0x7B):return None
        a|=(c-0x3C)<<b;b+=6
        if b>=8:o.append(a&0xFF);a>>=8;b-=8
    return bytes(o)

def frame(ident, body=b""):
    h=bytearray(16);h[0]=ident&0xFF;h[1]=(ident>>8)&0xFF
    return b'#'+enc6(bytes(h))+(enc6(body) if body else b"")+b'!'

def rd(s, wait):
    s.settimeout(wait); buf=b''
    try:
        while True:
            d=s.recv(4096)
            if not d: break
            buf+=d
    except socket.timeout: pass
    except Exception as e: print("  recv err:",e)
    return buf

mode = sys.argv[1] if len(sys.argv)>1 else "full"
s=socket.create_connection(('127.0.0.1',7000),timeout=5)
print("connected")
greet=rd(s,2.0)
print("greeting len",len(greet),"ascii",repr(greet))
gd=dec6(greet)
print("greeting dec6",gd.hex() if gd else "INVALID")
if mode=="greet_only":
    s.close(); print("closed (greet_only)"); sys.exit(0)
s.sendall(frame(2000)); print("sent 2000 (version=0)")
resp=rd(s,3.0)
print("resp2000 len",len(resp),"ascii",repr(resp))
if resp:
    # 拆 #...! 帧
    i=0
    while i<len(resp):
        a=resp.find(b'#',i); b=resp.find(b'!',a+1)
        if a<0 or b<0: print("  tail",repr(resp[i:])); break
        body=resp[a+1:b]
        h=dec6(body[:22]) if len(body)>=22 else None
        if h: print("  frame ident=%d(0x%x) p2=%d p3=%d head=%s body=%r"%(h[0]|h[1]<<8,h[0]|h[1]<<8,h[2],h[3],h.hex(),body[22:]))
        else: print("  raw",repr(body))
        i=b+1
# 再试 2001（若连接还在）
try:
    s.sendall(frame(2001)); print("sent 2001")
    r2=rd(s,2.0)
    print("resp2001 len",len(r2),"ascii",repr(r2))
except Exception as e:
    print("2001 failed (conn closed):",e)
s.close()