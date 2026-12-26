#!/usr/bin/env python3
"""sample-v1 生成脚本（C-T07，ADR 0005；C1 DoD 开源素材可玩）。

全部像素由本脚本确定性产出：自制素材，以 CC0-1.0 发布。
不含任何版权素材；重跑本脚本应得到逐字节一致的 .rgba 文件。
v1 = v0 三张 + 可玩所需：水 tile / 英雄攻击 2 帧 / 怪物行走 2 帧 / NPC / 物品图标 2 张。

用法：python assets/sample-v1/generate.py（在 openm2 仓库根目录）
"""
import json
import os

D = os.path.dirname(os.path.abspath(__file__))


def rgba(w, h, fn):
    return bytes(b for y in range(h) for x in range(w) for b in fn(x, y))


def save(name, data):
    with open(os.path.join(D, name), "wb") as f:
        f.write(data)


def main():
    # 草地 tile 32x32：绿色棋盘（与 v0 逐字节一致）
    save("grass.rgba", rgba(
        32, 32,
        lambda x, y: (34, 139, 34, 255) if (x // 8 + y // 8) % 2 == 0
        else (46, 160, 46, 255),
    ))
    # 水 tile 32x32：蓝色横纹（障碍地形渲染）
    save("water.rgba", rgba(
        32, 32,
        lambda x, y: (30, 90, 180, 255) if (y // 4) % 2 == 0
        else (50, 120, 210, 255),
    ))

    # 英雄行走 2 帧 32x48（与 v0 逐字节一致）
    def hero_walk(frame):
        def px(x, y):
            if 12 <= x < 20 and 4 <= y < 12:
                return (230, 190, 150, 255)
            if 10 <= x < 22 and 12 <= y < 30:
                return (60, 90, 200, 255)
            if frame == 0:
                if 11 <= x < 15 and 30 <= y < 44:
                    return (40, 40, 60, 255)
                if 17 <= x < 21 and 30 <= y < 40:
                    return (40, 40, 60, 255)
            else:
                if 11 <= x < 15 and 30 <= y < 40:
                    return (40, 40, 60, 255)
                if 17 <= x < 21 and 30 <= y < 44:
                    return (40, 40, 60, 255)
            return (0, 0, 0, 0)
        return rgba(32, 48, px)

    save("hero-walk-0.rgba", hero_walk(0))
    save("hero-walk-1.rgba", hero_walk(1))

    # 英雄攻击 2 帧 48x48：人形 + 右挥剑（帧1 剑平举，帧0 剑上扬）
    def hero_attack(frame):
        def px(x, y):
            if 12 <= x < 20 and 4 <= y < 12:
                return (230, 190, 150, 255)
            if 10 <= x < 22 and 12 <= y < 30:
                return (60, 90, 200, 255)
            if 11 <= x < 15 and 30 <= y < 44:
                return (40, 40, 60, 255)
            if 17 <= x < 21 and 30 <= y < 44:
                return (40, 40, 60, 255)
            if frame == 1:
                if 22 <= x < 44 and 16 <= y < 20:
                    return (200, 200, 210, 255)  # 剑平举
            else:
                if 24 <= x < 28 and 2 <= y < 18:
                    return (200, 200, 210, 255)  # 剑上扬
            return (0, 0, 0, 0)
        return rgba(48, 48, px)

    save("hero-attack-0.rgba", hero_attack(0))
    save("hero-attack-1.rgba", hero_attack(1))

    # 怪物行走 2 帧 32x32：红色史莱姆（底部两帧交替压扁/鼓起）
    def mob(frame):
        def px(x, y):
            top = 8 if frame == 0 else 12
            if 6 <= x < 26 and top <= y < 28:
                if 10 <= x < 13 and top + 4 <= y < top + 8:
                    return (255, 255, 255, 255)  # 左眼
                if 19 <= x < 22 and top + 4 <= y < top + 8:
                    return (255, 255, 255, 255)  # 右眼
                return (180, 40, 40, 255)
            return (0, 0, 0, 0)
        return rgba(32, 32, px)

    save("mob-walk-0.rgba", mob(0))
    save("mob-walk-1.rgba", mob(1))

    # NPC 站立 32x48：黄袍人形（与英雄同构不同色）
    def npc(x, y):
        if 12 <= x < 20 and 4 <= y < 12:
            return (230, 190, 150, 255)
        if 10 <= x < 22 and 12 <= y < 40:
            return (200, 170, 40, 255)
        if 11 <= x < 21 and 40 <= y < 44:
            return (90, 70, 20, 255)
        return (0, 0, 0, 0)

    save("npc-stand.rgba", rgba(32, 48, npc))

    # 物品图标 16x16：红药水 / 铁剑
    def potion(x, y):
        if 6 <= x < 10 and 2 <= y < 5:
            return (120, 80, 40, 255)  # 瓶塞
        if 4 <= x < 12 and 5 <= y < 14:
            return (220, 40, 40, 255)  # 瓶身
        return (0, 0, 0, 0)

    save("item-potion.rgba", rgba(16, 16, potion))

    def sword(x, y):
        if 7 <= x < 9 and 1 <= y < 11:
            return (200, 200, 210, 255)  # 剑刃
        if 4 <= x < 12 and 11 <= y < 13:
            return (140, 100, 30, 255)  # 护手
        if 7 <= x < 9 and 13 <= y < 16:
            return (90, 60, 20, 255)  # 柄
        return (0, 0, 0, 0)

    save("item-sword.rgba", rgba(16, 16, sword))

    entries = [
        ("tiles/grass", "grass.rgba", 32, 32),
        ("tiles/water", "water.rgba", 32, 32),
        ("hum/walk-0", "hero-walk-0.rgba", 32, 48),
        ("hum/walk-1", "hero-walk-1.rgba", 32, 48),
        ("hum/attack-0", "hero-attack-0.rgba", 48, 48),
        ("hum/attack-1", "hero-attack-1.rgba", 48, 48),
        ("mon/walk-0", "mob-walk-0.rgba", 32, 32),
        ("mon/walk-1", "mob-walk-1.rgba", 32, 32),
        ("npc/stand", "npc-stand.rgba", 32, 48),
        ("item/potion", "item-potion.rgba", 16, 16),
        ("item/sword", "item-sword.rgba", 16, 16),
    ]
    manifest = {
        "name": "openm2-sample-v1",
        "version": 1,
        "license": "CC0-1.0",
        "tile_size": 32,
        "entries": [
            {"name": n, "file": f, "width": w, "height": h}
            for n, f, w, h in entries
        ],
    }
    with open(os.path.join(D, "manifest.json"), "w", encoding="utf-8") as f:
        f.write(json.dumps(manifest, indent=2) + "\n")
    print("sample-v1 generated:", sorted(os.listdir(D)))


if __name__ == "__main__":
    main()