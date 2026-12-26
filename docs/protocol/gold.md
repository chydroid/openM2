# 元宝/充值接口规格 v0（P6-T04，F6）

净室声明：仅引用脱壳副本符号/键名作为**功能存在性证据**，规则与数值自定，
不翻译原版实现；不复制任何原版短信通道密钥/账号。证据源：
`.sinocode/dump_M2Server/M2Server_unpacked.exe`（原始 EXE 未改动）。

## 1. 证据（文件偏移，ASCII 符号/键名）

| 偏移 | 字符串 | 含义推断 |
|---|---|---|
| 0x79880b / 0x7989ea | `TAliyunSendSMSThread` / `TSendSMSConfig` | 短信充值通道（可插拔网关的原型） |
| 0x303d3c / 0x303db4 | `nGameGold` / `nGameGoldEx` | 元宝 / 绑定元宝双账 |
| 0x7a13e4 / 0x7a1ea1 | `IncGameGold` / `DecGameGold` | 增减元宝 |
| 0x5aa93a / 0x5aa95c | `TGameGoldDealDB` / `GameGoldDealDB` | 元宝交易流水持久化 |
| 0x304f1a | `TGameGoldDealState` | 交易状态机 |
| 0x304128 | `boGameGoldTrading` | 元宝交易开关 |
| 0x9bfa03 / 0x9bfc07 | `dwSellOffGameGoldTaxRate` / `dwJSOfGameGoldTaxRate` | 元宝寄售/交易税率 |
| 0x9ae0d3 | `sGameGoldName` | 元宝显示名可配置 |
| 0x79bc33–0x79bcd9 | `m_dwDecGameGoldTime/Tick` / `m_dwIncGameGoldTime/Tick` | 增减节流 tick |

## 2. 净室规则（OpenM2 自定）

- **双账**：`gold`（可交易元宝）+ `bound`（绑定元宝，充值赠送）；消费优先扣绑定。
- **充值网关可插拔**：`RechargeGateway` trait（`verify(order) -> Credit`）；
  内置 `MockGateway`（测试）与 `SmsGateway` 占位（签名校验由实现方注入，不含密钥）。
- **订单幂等**：订单号全局唯一；重复回调拒绝（防重放）；金额上限（自定单笔 100_000）。
- **到账**：验证通过 → `gold += amount`，`bound += bonus`（自定 10%）；写流水。
- **交易**：玩家间转账（可交易账），税 `tax_rate`%（自定 5%）入系统回收账；
  绑定元宝不可交易。
- **对账**：`总发放 = Σ充值订单`；`余额合计 + 消费 + 税回收 = 总发放 + 赠送`（不变量测试）。
- **流水**：每笔 inc/dec/transfer 记录 `(seq, who, kind, amount, order_id)`，可导出文本。

## 3. 验收（自动化）

幂等重放拒绝/金额上限；双账扣减顺序；转账税与绑定拒转；
对账不变量（proptest 随机操作序列后恒等式成立）；流水导出往返。

## 4. 待实机复核（deferred）

真实短信/支付网关对接需用户提供商户凭据；当前以 MockGateway 自动化替代。