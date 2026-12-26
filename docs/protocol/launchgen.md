# 登录器配置生成规格 v0（P5-T08，F10）

> 净室声明：仅按格式自建生成器；不捆绑素材、不复制原版口令
> （样本中 `更新密码=haom2`、PAK `Password=V8M2` 一律不采用，口令由部署者自填）。
> 证据：`登录器/Config.ini`（[Setup] GBK 键值格式样本）、`登录器/GUI_Config.ini`（PAK 节格式）、
> `.sinocode/dump_MakeGameLogin/strings_interesting.txt:111`「翎风登录器配置器」。

## 1. 三步配置（向导）

- Step1 服务器信息：服务器名 / 网关 IP / 网关端口（必填，端口 1..=65535）。
- Step2 列表与更新：列表服务器地址 ip:port（默认 :1923，P5-T07）、
  远程配置 URL（Config.txt）、微端网关地址（可选，P5-T06）。
- Step3 显示与公告：快捷方式名 / 官方首页 / 公告地址 / 窗口模式 / 多开数量（1..=16）。

任一步校验失败 → 报错指明步骤与字段，不产出文件。

## 2. 产物（全部 GBK 编码、LF 行尾）

1. `Config.ini`：`[Setup]` 节，键名沿用样本格式（客户端文件/快捷方式/配置文件/
   备用地址/公告地址/官方首页/WindowMode/多开数量/ReadLocalSvrList/更新密码/RunGatePassword）。
   口令默认空串（部署者自填）。
2. `Config.txt`：远程配置（Config.ini `配置文件=` 指向它）。无实样证据 →
   自定为同 [Setup] 键值子集（ServerName/ServerIP/ServerPort/ListAddr/UpdateAddr），
   **待实机登录器复核（延后项）**。
3. `serverinfo.txt`：微端线路表（P5-T06 格式 `ip:port 关键字`），仅在提供微端地址时生成。
4. `list.txt`：服务器列表（P5-T07 格式，10 字段条目 + 注释填充至 ≥1KB）。
5. `GUI_Config.ini`（F10.5，仅在提供 `--ui-pak` 时生成）：样本 `登录器/GUI_Config.ini`
   格式——`[Setup] ImageLibrary/ResourcesDir` + 每 PAK 一节 `[NewUIN_PAK] FileName/Password`。
   界面 PAK（如 NewopUI.Pak，登录器必备补丁）仅生成**文件名引用**，不捆绑素材；
   `ImageLibrary`（素材库目录）与 `Password` 留空由部署者自填（样本 V8M2 不采用）。
   同时 Config.ini 增 `补丁文件=<首个 PAK>` 键（样本同名键证据）。

## 3. CLI（非交互，便于自动化测试）

```
openm2-launchgen --name <名> --ip <IP> --port <端口> --list <ip:port> \
  [--config-url URL] [--update <ip:port>] [--shortcut 名] [--homepage URL] \
  [--notice URL] [--windowed] [--multi-open N] [--ui-pak 文件名]... [--out DIR]
```

## 4. 延后项

- 「生成配置被现有 GameLogin.exe 加载」实机验收 → 以格式单测 + GBK 回读断言替代
  （用户决策：自动化集中测试）；Config.txt 键名待实机复核。