# -*- coding: utf-8 -*-
"""刻画 LoginSrv 响应非确定性：
A) 连上不发任何字节，看服务端是否主动下发随机 greeting（会话密钥/挑战）。
B) 把已录 s2c 与两次新探针响应整体 6-bit 解码为字节，定位随机区域。
C) 版本字段扫描：尝试让 ident2000 走成功(502)分支，看是否确定。
依据 login.md §3/§4。只读探测，不改 EXE。"""
import socket, time, sys

def enc6(d):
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

def frame(ident, extra=None):
    h=bytearray(16);h[0]=ident&0xFF;h[1]=(ident>>8)&0xFF
    if extra:
        for pos,val in extra.items(): h[pos]=val
    return b'#'+enc6(bytes(h))+b'!'

def grab(payload, wait=2.5, port=7000):
    s=socket.create_connection(('127.0.0.1',port),timeout=5)
    if payload: s.sendall(payload)
    s.settimeout(wait);buf=b''
    try:
        while True:
            d=s.recv(4096)
            if not d:break
            buf+=d
    except Exception:pass
    s.close();return buf

print("=== A) connect, send NOTHING ===")
for k in range(2):
    b=grab(None,wait=2.5)
    print(f"  nosend#{k} len={len(b)} hex={b.hex()}")
    time.sleep(0.4)

print("=== B) decode s2c as 6-bit -> bytes ===")
import json
lines=[json.loads(l) for l in open('golden_0002.jsonl',encoding='utf-8')]
for fr in lines[1:]:
    if fr['dir']=='s2c':
        data=bytes.fromhex(fr['hex'])
        print("  golden s2c ascii:",repr(data))
        print("  golden s2c dec6:",dec6(data).hex() if dec6(data) else "INVALID")
for k in range(2):
    b=grab(frame(2000))
    print(f"  probe#{k} len={len(b)} ascii={b!r}")
    d=dec6(b)
    print(f"  probe#{k} dec6={d.hex() if d else 'INVALID'}")
    time.sleep(0.4)

print("=== C) version sweep (ident2000, set candidate version bytes high) ===")
# 候选：把 byte2..7 逐个/组合设高值，观察响应是否变化/确定
for label,extra in [("b2=255",{2:255}),("b4..7=255",{4:255,5:255,6:255,7:255}),
                    ("b2..5=100",{2:100,3:0,4:0,5:0}),("all2..15=1",{i:1 for i in range(2,16)})]:
    b=grab(frame(2000,extra))
    d=dec6(b)
    print(f"  {label}: len={len(b)} dec6={d.hex() if d else 'INVALID/'+b.hex()}")
    time.sleep(0.4)