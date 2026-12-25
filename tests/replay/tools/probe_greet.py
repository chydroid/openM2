# -*- coding: utf-8 -*-
"""greeting 捕获探针：连接录制代理端口，只收服务端 on-connect greeting，不发送任何帧，然后关闭。
用于录制最简黄金回放（s2c-only），随机密钥区由 record --mask 声明。"""
import socket, sys

port = int(sys.argv[1]) if len(sys.argv) > 1 else 7001
s = socket.create_connection(("127.0.0.1", port), timeout=5)
s.settimeout(2.5)
buf = b""
try:
    while True:
        d = s.recv(4096)
        if not d:
            break
        buf += d
except socket.timeout:
    pass
except Exception as e:
    print("recv err:", e)
s.close()
print("greeting len", len(buf), "hex", buf.hex())
print("ascii", repr(buf))