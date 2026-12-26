//! 元宝/充值（P6-T04，规格 docs/protocol/gold.md）。
//!
//! 净室自定规则：双账（可交易 gold + 绑定 bound）、订单幂等、可插拔充值网关、
//! 转账税入系统回收账、对账不变量。确定性状态机，无 I/O。

use std::collections::BTreeMap;

/// 配置（数值自定，见规格 §2）。
#[derive(Debug, Clone)]
pub struct GoldConfig {
    /// 单笔充值上限。
    pub max_order: u64,
    /// 充值赠送绑定元宝比例（%）。
    pub bonus_rate: u32,
    /// 玩家转账税率（%）。
    pub tax_rate: u32,
}

impl Default for GoldConfig {
    fn default() -> Self {
        Self {
            max_order: 100_000,
            bonus_rate: 10,
            tax_rate: 5,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum GoldError {
    #[error("no-such-account")]
    NoSuchAccount,
    #[error("duplicate-order")]
    DuplicateOrder,
    #[error("amount-limit")]
    AmountLimit,
    #[error("invalid-amount")]
    InvalidAmount,
    #[error("insufficient")]
    Insufficient,
    #[error("bound-not-tradable")]
    BoundNotTradable,
    #[error("self-transfer")]
    SelfTransfer,
    #[error("gateway-rejected")]
    GatewayRejected,
    #[error("trading-disabled")]
    TradingDisabled,
}

/// 充值订单（网关回调载荷）。
#[derive(Debug, Clone)]
pub struct RechargeOrder {
    pub order_id: String,
    pub who: String,
    pub amount: u64,
    /// 网关签名（由具体网关校验；本模块不持有密钥）。
    pub signature: String,
}

/// 可插拔充值网关：只负责验签/验单，不碰账本。
pub trait RechargeGateway {
    fn verify(&self, order: &RechargeOrder) -> Result<(), GoldError>;
}

/// 测试网关：恒通过（签名非空即可）。
#[derive(Debug, Default)]
pub struct MockGateway;

impl RechargeGateway for MockGateway {
    fn verify(&self, order: &RechargeOrder) -> Result<(), GoldError> {
        if order.signature.is_empty() {
            return Err(GoldError::GatewayRejected);
        }
        Ok(())
    }
}

/// 短信网关占位：验签函数由部署方注入（对应原版 TSendSMSConfig 通道，
/// 净室不复制任何原版密钥/账号）。
pub struct SmsGateway {
    pub verify_fn: Box<dyn Fn(&RechargeOrder) -> bool>,
}

impl RechargeGateway for SmsGateway {
    fn verify(&self, order: &RechargeOrder) -> Result<(), GoldError> {
        if (self.verify_fn)(order) {
            Ok(())
        } else {
            Err(GoldError::GatewayRejected)
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Account {
    pub gold: u64,
    pub bound: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DealKind {
    RechargeGold,
    RechargeBound,
    Spend,
    TransferOut,
    TransferIn,
    Tax,
}

impl DealKind {
    fn tag(self) -> &'static str {
        match self {
            Self::RechargeGold => "recharge-gold",
            Self::RechargeBound => "recharge-bound",
            Self::Spend => "spend",
            Self::TransferOut => "transfer-out",
            Self::TransferIn => "transfer-in",
            Self::Tax => "tax",
        }
    }

    fn from_tag(s: &str) -> Option<Self> {
        Some(match s {
            "recharge-gold" => Self::RechargeGold,
            "recharge-bound" => Self::RechargeBound,
            "spend" => Self::Spend,
            "transfer-out" => Self::TransferOut,
            "transfer-in" => Self::TransferIn,
            "tax" => Self::Tax,
            _ => return None,
        })
    }
}

/// 流水记录（对应 TGameGoldDealDB 的存在性证据，格式自定）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deal {
    pub seq: u64,
    pub who: String,
    pub kind: DealKind,
    pub amount: u64,
    pub order_id: String,
}

impl Deal {
    pub fn to_line(&self) -> String {
        format!(
            "{}|{}|{}|{}|{}",
            self.seq,
            self.who,
            self.kind.tag(),
            self.amount,
            self.order_id
        )
    }

    pub fn parse_line(line: &str) -> Option<Self> {
        let mut it = line.split('|');
        Some(Self {
            seq: it.next()?.parse().ok()?,
            who: it.next()?.to_string(),
            kind: DealKind::from_tag(it.next()?)?,
            amount: it.next()?.parse().ok()?,
            order_id: it.next()?.to_string(),
        })
    }
}

fn key(s: &str) -> String {
    s.trim().to_ascii_lowercase()
}

/// 元宝世界：账本 + 订单表 + 流水 + 对账计数。
#[derive(Debug)]
pub struct GoldWorld {
    pub cfg: GoldConfig,
    pub trading: bool,
    accounts: BTreeMap<String, Account>,
    orders: BTreeMap<String, u64>,
    deals: Vec<Deal>,
    seq: u64,
    issued_gold: u64,
    issued_bound: u64,
    spent: u64,
    tax_pool: u64,
}

impl Default for GoldWorld {
    fn default() -> Self {
        Self {
            cfg: GoldConfig::default(),
            trading: true,
            accounts: BTreeMap::new(),
            orders: BTreeMap::new(),
            deals: Vec::new(),
            seq: 0,
            issued_gold: 0,
            issued_bound: 0,
            spent: 0,
            tax_pool: 0,
        }
    }
}

impl GoldWorld {
    pub fn balance(&self, who: &str) -> Option<Account> {
        self.accounts.get(&key(who)).copied()
    }

    pub fn deals(&self) -> &[Deal] {
        &self.deals
    }

    pub fn tax_pool(&self) -> u64 {
        self.tax_pool
    }

    fn record(&mut self, who: &str, kind: DealKind, amount: u64, order_id: &str) {
        self.seq += 1;
        self.deals.push(Deal {
            seq: self.seq,
            who: key(who),
            kind,
            amount,
            order_id: order_id.to_string(),
        });
    }

    /// 充值到账：验单 → 幂等检查 → 双账入账 + 流水。
    pub fn recharge(
        &mut self,
        gw: &dyn RechargeGateway,
        order: &RechargeOrder,
    ) -> Result<Account, GoldError> {
        if order.amount == 0 {
            return Err(GoldError::InvalidAmount);
        }
        if order.amount > self.cfg.max_order {
            return Err(GoldError::AmountLimit);
        }
        let oid = key(&order.order_id);
        if oid.is_empty() || self.orders.contains_key(&oid) {
            return Err(GoldError::DuplicateOrder);
        }
        gw.verify(order)?;
        let who = key(&order.who);
        if who.is_empty() {
            return Err(GoldError::NoSuchAccount);
        }
        let bonus = order.amount * u64::from(self.cfg.bonus_rate) / 100;
        let acc = self.accounts.entry(who.clone()).or_default();
        acc.gold += order.amount;
        acc.bound += bonus;
        self.orders.insert(oid, order.amount);
        self.issued_gold += order.amount;
        self.issued_bound += bonus;
        self.record(&who, DealKind::RechargeGold, order.amount, &order.order_id);
        if bonus > 0 {
            self.record(&who, DealKind::RechargeBound, bonus, &order.order_id);
        }
        Ok(*self.accounts.get(&who).unwrap())
    }

    /// 消费：优先扣绑定，不足部分扣可交易账。
    pub fn spend(&mut self, who: &str, amount: u64) -> Result<Account, GoldError> {
        if amount == 0 {
            return Err(GoldError::InvalidAmount);
        }
        let k = key(who);
        let acc = self.accounts.get_mut(&k).ok_or(GoldError::NoSuchAccount)?;
        if acc.gold + acc.bound < amount {
            return Err(GoldError::Insufficient);
        }
        let from_bound = acc.bound.min(amount);
        acc.bound -= from_bound;
        acc.gold -= amount - from_bound;
        self.spent += amount;
        let out = *acc;
        self.record(&k, DealKind::Spend, amount, "");
        Ok(out)
    }

    /// 玩家转账（仅可交易账；税入系统回收账）。
    pub fn transfer(&mut self, from: &str, to: &str, amount: u64) -> Result<u64, GoldError> {
        if !self.trading {
            return Err(GoldError::TradingDisabled);
        }
        if amount == 0 {
            return Err(GoldError::InvalidAmount);
        }
        let (fk, tk) = (key(from), key(to));
        if fk == tk {
            return Err(GoldError::SelfTransfer);
        }
        if !self.accounts.contains_key(&tk) {
            return Err(GoldError::NoSuchAccount);
        }
        let src = self.accounts.get(&fk).ok_or(GoldError::NoSuchAccount)?;
        if src.gold < amount {
            // 绑定元宝不可交易：总额够但可交易账不够时给出明确错误。
            if src.gold + src.bound >= amount {
                return Err(GoldError::BoundNotTradable);
            }
            return Err(GoldError::Insufficient);
        }
        let tax = amount * u64::from(self.cfg.tax_rate) / 100;
        self.accounts.get_mut(&fk).unwrap().gold -= amount;
        self.accounts.get_mut(&tk).unwrap().gold += amount - tax;
        self.tax_pool += tax;
        self.record(&fk, DealKind::TransferOut, amount, "");
        self.record(&tk, DealKind::TransferIn, amount - tax, "");
        if tax > 0 {
            self.record("*system", DealKind::Tax, tax, "");
        }
        Ok(tax)
    }

    /// 对账不变量：余额合计 + 消费 + 税回收 == 总发放（含赠送）。
    pub fn reconcile(&self) -> bool {
        let balances: u64 = self.accounts.values().map(|a| a.gold + a.bound).sum();
        balances + self.spent + self.tax_pool == self.issued_gold + self.issued_bound
    }

    /// 流水导出（文本，每行一笔）。
    pub fn export_deals(&self) -> String {
        self.deals
            .iter()
            .map(Deal::to_line)
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(id: &str, who: &str, amount: u64) -> RechargeOrder {
        RechargeOrder {
            order_id: id.into(),
            who: who.into(),
            amount,
            signature: "sig-ok".into(),
        }
    }

    #[test]
    fn recharge_idempotent_and_limit() {
        let mut w = GoldWorld::default();
        let gw = MockGateway;
        let acc = w.recharge(&gw, &order("o1", "Alpha", 1000)).unwrap();
        assert_eq!(
            acc,
            Account {
                gold: 1000,
                bound: 100
            }
        );
        // 重放拒绝
        assert_eq!(
            w.recharge(&gw, &order("o1", "alpha", 1000)),
            Err(GoldError::DuplicateOrder)
        );
        // 上限
        assert_eq!(
            w.recharge(&gw, &order("o2", "alpha", 100_001)),
            Err(GoldError::AmountLimit)
        );
        assert_eq!(
            w.recharge(&gw, &order("o3", "alpha", 0)),
            Err(GoldError::InvalidAmount)
        );
        assert!(w.reconcile());
    }

    #[test]
    fn spend_bound_first() {
        let mut w = GoldWorld::default();
        w.recharge(&MockGateway, &order("o1", "a", 1000)).unwrap();
        // 100 绑定 + 1000 可交易；消费 300 → 绑定清零 + 扣 200
        let acc = w.spend("a", 300).unwrap();
        assert_eq!(
            acc,
            Account {
                gold: 800,
                bound: 0
            }
        );
        assert_eq!(w.spend("a", 801), Err(GoldError::Insufficient));
        assert_eq!(w.spend("nobody", 1), Err(GoldError::NoSuchAccount));
        assert!(w.reconcile());
    }

    #[test]
    fn transfer_tax_and_bound_reject() {
        let mut w = GoldWorld::default();
        w.recharge(&MockGateway, &order("o1", "a", 1000)).unwrap();
        w.recharge(&MockGateway, &order("o2", "b", 100)).unwrap();
        let tax = w.transfer("a", "b", 200).unwrap();
        assert_eq!(tax, 10);
        assert_eq!(w.balance("a").unwrap().gold, 800);
        assert_eq!(w.balance("b").unwrap().gold, 100 + 190);
        assert_eq!(w.tax_pool(), 10);
        // 自转/禁用/绑定拒转
        assert_eq!(w.transfer("a", "A", 1), Err(GoldError::SelfTransfer));
        // 绑定优先扣：a 剩 gold 800 + bound 100，消费 900 才清零
        w.spend("a", 900).unwrap();
        assert_eq!(w.balance("a").unwrap(), Account { gold: 0, bound: 0 });
        w.recharge(&MockGateway, &order("o3", "c", 100)).unwrap();
        w.spend("c", 100).unwrap(); // 扣绑定 100 → gold 100, bound 0
                                    // 直接构造：d 充值后把 gold 花掉只剩 bound 不可行（spend 先扣 bound），
                                    // 用转账把 d 的 gold 移走：d gold=1000 bound=100 → 转 1000 给 b 后剩 bound 100
        w.recharge(&MockGateway, &order("o4", "d", 1000)).unwrap();
        w.transfer("d", "b", 1000).unwrap();
        assert_eq!(
            w.balance("d").unwrap(),
            Account {
                gold: 0,
                bound: 100
            }
        );
        assert_eq!(w.transfer("d", "b", 50), Err(GoldError::BoundNotTradable));
        w.trading = false;
        assert_eq!(w.transfer("b", "a", 1), Err(GoldError::TradingDisabled));
        assert!(w.reconcile());
    }

    #[test]
    fn gateway_reject_and_sms_placeholder() {
        let mut w = GoldWorld::default();
        let mut bad = order("o1", "a", 100);
        bad.signature = String::new();
        assert_eq!(
            w.recharge(&MockGateway, &bad),
            Err(GoldError::GatewayRejected)
        );
        let sms = SmsGateway {
            verify_fn: Box::new(|o| o.signature == "vendor-sig"),
        };
        let mut o = order("o2", "a", 100);
        o.signature = "wrong".into();
        assert_eq!(w.recharge(&sms, &o), Err(GoldError::GatewayRejected));
        o.signature = "vendor-sig".into();
        assert!(w.recharge(&sms, &o).is_ok());
        assert!(w.reconcile());
    }

    #[test]
    fn reconcile_random_ops() {
        // 确定性 LCG 随机操作序列（不引入额外依赖）。
        let mut w = GoldWorld::default();
        let mut state = 0x1234_5678_u64;
        let mut next = || {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (state >> 33) as u32
        };
        let names = ["a", "b", "c", "d"];
        for i in 0..500u64 {
            let who = names[(next() % 4) as usize];
            match next() % 3 {
                0 => {
                    let amt = u64::from(next() % 5000) + 1;
                    let _ = w.recharge(&MockGateway, &order(&format!("r{i}"), who, amt));
                }
                1 => {
                    let _ = w.spend(who, u64::from(next() % 3000) + 1);
                }
                _ => {
                    let to = names[(next() % 4) as usize];
                    let _ = w.transfer(who, to, u64::from(next() % 2000) + 1);
                }
            }
            assert!(w.reconcile(), "invariant broken at step {i}");
        }
        assert!(!w.deals().is_empty());
    }

    #[test]
    fn deals_export_roundtrip() {
        let mut w = GoldWorld::default();
        w.recharge(&MockGateway, &order("o1", "a", 1000)).unwrap();
        w.recharge(&MockGateway, &order("o2", "b", 500)).unwrap();
        w.transfer("a", "b", 100).unwrap();
        w.spend("b", 50).unwrap();
        let text = w.export_deals();
        let parsed: Vec<Deal> = text.lines().map(|l| Deal::parse_line(l).unwrap()).collect();
        assert_eq!(parsed, w.deals());
        assert!(Deal::parse_line("garbage").is_none());
    }
}
