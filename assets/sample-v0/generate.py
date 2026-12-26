#!/usr/bin/env python3
"""sample-v0 生成脚本（C-T03，ADR 0005）。

全部像素由本脚本确定性产出：自制素材，以 CC0-1.0 发布。
不含任何版权素材；重跑本脚本应得到逐字节一致的 .rgba 文件。

用法：python assets/sample-v0/generate.py（在 openm2 仓库根目录）
"""
import json
import os

D = os.path.join(os.path.dirname(os.path.abspath(__file__)))


def rgba(w, h, fn):
    return bytes(b for y in range(h) for x in range(w) for b in fn(x, y))


def main():
    # 草地 tile 32x32：绿色棋盘
    grass = rgba(
        32, 32,
        lambda x, y: (34, 139, 34, 255) if (x // 8 + y // 8) % 2 == 0
        else (46, 160, 46, 255),
    )
    with open(os.path.join(D, "grass.rgba"), "wb") as f:
        f.write(grass)

    # 英雄行走 2 帧 32x48：简笔人形（头/身/腿交替），透明背景
    def hero(frame):
        def px(x, y):
            if 12 <= x < 20 and 4 <= y < 12:
                return (230, 190, 150, 255)  # 头
            if 10 <= x < 22 and 12 <= y < 30:
                return (60, 90, 200, 255)  # 身
            if frame == 0:
                if 11 <= x < 15 and 30 <= y < 44:
                    return (40, 40, 60, 255)  # 左腿前
                if 17 <= x < 21 and 30 <= y < 40:
                    return (40, 40, 60, 255)
            else:
                if 11 <= x < 15 and 30 <= y < 40:
                    return (40, 40, 60, 255)
                if 17 <= x < 21 and 30 <= y < 44:
                    return (40, 40, 60, 255)  # 右腿前
            return (0, 0, 0, 0)

        return rgba(32, 48, px)

    with open(os.path.join(D, "hero-walk-0.rgba"), "wb") as f:
        f.write(hero(0))
    with open(os.path.join(D, "hero-walk-1.rgba"), "wb") as f:
        f.write(hero(1))

    manifest = {
        "name": "openm2-sample-v0",
        "version": 0,
        "license": "CC0-1.0",
        "tile_size": 32,
        "entries": [
            {"name": "tiles/grass", "file": "grass.rgba", "width": 32, "height": 32},
            {"name": "hum/walk-0", "file": "hero-walk-0.rgba", "width": 32, "height": 48},
            {"name": "hum/walk-1", "file": "hero-walk-1.rgba", "width": 32, "height": 48},
        ],
    }
    with open(os.path.join(D, "manifest.json"), "w", encoding="utf-8") as f:
        f.write(json.dumps(manifest, indent=2) + "\n")
    print("sample-v0 generated:", sorted(os.listdir(D)))


if __name__ == "__main__":
    main()