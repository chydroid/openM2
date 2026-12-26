# DB 双链路协议（openm2-db serve，F7.5）

> 净室自定协议。原版 DBServer 监听 M2(:6000) 与 LoginSrv(:16300) 两条链路
> （规划 §端口表：M2→DBServer 6000 / LoginSrv→DBServer 16300，Logsrv.ini DBSPort 实测）；
> dump 字符串证据仅见 SQLite/MySQL 存储（TSqliteHumanDB/TMySqlHumanDB/SqliteFastSave）、
> 网关路由表（!GateList.ini）与 HumanUpdate/HeroUpdate 数据集名，**无命令字/帧格式证据**
> → 按净室惯例自定 JSON-lines 请求-响应（与 log.md §2 接收器同风格）。

## 1. 传输与帧

- TCP，UTF-8 JSON-lines：每行一条请求 JSON，服务端回一行响应 JSON（`\n` 结尾）。
- 单行上限 `MAX_LINE_BYTES=64KiB`；读取限长 2×上限，无换行洪水断开该连接（不影响其他连接）。
- 坏 JSON/未知 op/缺字段 → 错误响应（`ok:false`），**不断连接**。
- 请求：`{"id":<i64 回显>,"op":"<name>",...参数}`；
  响应：`{"id":<回显>,"ok":true,"data":{...}}` 或 `{"id":<回显>,"ok":false,"error":"<msg>"}`。

## 2. 链路隔离（对齐原版职责分离）

| 链路 | 默认端口 | op 集合 |
|---|---|---|
| Login（LoginSrv→DB 账号库） | 16300 | register / verify / change_password / set_l2 / verify_l2 / record_login / bump_error / set_ban / unlock / get_account / count |
| M2（M2→DB 角色库） | 6000 | create_char / list_chars / get_char / get_char_by_name / save_char / delete_char / set_mute / top |

- 跨链路 op → `wrong link` 错误；两链路共享同一账号/角色库（AccountStore 池，CharacterStore::from_pool 共池）。
- `get_account` 不下发 pass_hash/密保答案（校验走 verify/verify_l2）；`unlock` 语义 = UnLockAccount 清错误计数，解封走 `set_ban until=0`（account.rs 既有测试确证）。
- `get_char` 需 (char_id, account_id) 双匹配（越权拒绝）；`delete_char` 软删（deleted_at）。

## 3. op 参数速查

- register: name/password/quiz1/answer1/quiz2/answer2/ip/time → `{account_id}`
- verify: name/password → `{valid}`；verify_l2: name/l2 → `{valid}`
- change_password: name/password；set_l2: name/l2；record_login: name/ip/time
- bump_error: name → `{count}`；set_ban: name/until；unlock: name；count → `{count}`
- get_account: name → `{id,name,ban_until,must_change_pw,error_count,has_l2,quiz1,quiz2,last_login_ip,last_login_time}`
- create_char: account_id/name/job/sex/hair/map/x/y/time → `{char_id}`
- list_chars: account_id → `{chars:[...]}`；get_char: char_id/account_id；get_char_by_name: name
- save_char: char_id/map/x/y/level/hp/mp/exp/time → `{saved}`（last_online=time）
- delete_char: char_id/account_id/time → `{deleted}`；set_mute: char_id/until → `{muted}`
- top: kind=level|exp, limit → `{chars:[...]}`（同分按 id 升序，确定性）
- 角色 JSON：`{id,account_id,name,job,sex,hair,level,map,x,y,hp,mp,exp,create_time,last_online,mute_until}`

## 4. CLI 与 center 接线

```
openm2-db serve --db <URL> [--addr 127.0.0.1] [--m2-port 6000] [--login-port 16300]
openm2-db <port>          # center 拓扑位置端口风格（topology args=[port]）：
                          # 等价 serve --m2-port <port> --login-port 0
```

- `--login-port 0` = 不开 Login 链路：多区部署每区 db 实例只开 M2 链路（区 db_port），
  账号链路由共享实例提供，避免多区 16300 端口冲突（F1.6 端口唯一性）。
- 任一链路 serve 退出即进程报错退出 → center supervisor 退避拉活（P1-T08）。
- 注意：`--db sqlite::memory:` 经 open() 多连接池每连接独立内存库，服务化须用文件库
  （open_memory() 单连接仅供测试）。

## 5. 验收（tests/replay/db/*）

- `0001_login_register.jsonl`：Login 链路 注册→校验→取账号（3 请求/响应对）。
- `0002_m2_char.jsonl`：M2 链路 建角→存盘→查回（种子账号 id=1，3 对）。
- 回放方式：c2s 字节流重放到 TCP 服务，s2c 逐行 JSON 语义比对（键序无关；
  id/时间戳请求侧固定，argon2 哈希不下发 → 全响应确定性）。
- 单测：service::tests 6 例（账号全流程+隔离/角色全流程/双链路 TCP 共池/坏行+洪水/回放×2）；
  CLI 冒烟：位置端口 login=off + 显式双链路共池（.sinocode/smoke_db_serve.py）。