//! login 服务编排（P1-T05；login.md §3 流程语义）。
//!
//! 注册(2002)/登录(2009)/改密(2004)/找回(2010)/二级密码(2006 语义)。
//! 限频：每账号操作间隔 op_interval_ms（默认 3000ms，login.md §3）；
//! 登录失败计数 ≥ max_login_errors → TooManyErrors（503 分支）。
//! 时间注入（now_ms 参数）便于确定性测试。

use std::collections::HashMap;
use std::sync::Mutex;

use openm2_core::AccountId;
use openm2_db::{AccountStore, Moderation, NewAccount};

use crate::config::LoginConfig;
use crate::error::LoginError;
use crate::policy::{self, Registration};

/// 登录成功回执（2014 成功分支的数据部分；网关地址由 gate/center 层补充）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginOk {
    pub account_id: AccountId,
    pub must_change_pw: bool,
    pub l2_required: bool,
    /// F2.9：防沉迷状态（登录时在线时长按 0 起算；引擎侧累计后重判）。
    pub addiction: crate::addiction::AddictionState,
}

pub struct LoginService {
    store: AccountStore,
    cfg: LoginConfig,
    banned_words: Vec<String>,
    moderation: Moderation,
    /// 每账号最近一次操作时间（毫秒）。
    last_op: Mutex<HashMap<String, u64>>,
}

impl LoginService {
    pub fn new(store: AccountStore, cfg: LoginConfig) -> Self {
        Self {
            store,
            cfg,
            banned_words: Vec::new(),
            moderation: Moderation::default(),
            last_op: Mutex::new(HashMap::new()),
        }
    }

    pub fn with_banned_words(mut self, words: Vec<String>) -> Self {
        self.banned_words = words;
        self
    }

    /// 加载拒绝列表/开关组（P3-T02 F7.10）。
    pub fn with_moderation(mut self, moderation: Moderation) -> Self {
        self.moderation = moderation;
        self
    }

    pub fn config(&self) -> &LoginConfig {
        &self.cfg
    }

    pub fn store(&self) -> &AccountStore {
        &self.store
    }

    /// 限频检查并记录本次操作时间。
    fn touch_rate(&self, account: &str, now_ms: u64) -> Result<(), LoginError> {
        let mut map = self.last_op.lock().unwrap();
        if let Some(&last) = map.get(account)
            && now_ms.saturating_sub(last) < self.cfg.op_interval_ms
        {
            return Err(LoginError::RateLimited);
        }
        map.insert(account.to_string(), now_ms);
        Ok(())
    }

    /// 注册（CM_ADDNEWUSER 2002）：开关→限频→字段校验→禁用词→入库。
    pub async fn register(
        &self,
        reg: Registration<'_>,
        ip: &str,
        now_ms: u64,
    ) -> Result<AccountId, LoginError> {
        if !self.cfg.enable_making_id {
            return Err(LoginError::RegistrationDisabled);
        }
        self.touch_rate(reg.account, now_ms)?;
        policy::validate_registration(&self.cfg, &reg).map_err(LoginError::Validation)?;
        policy::check_banned_words(&self.banned_words, &reg).map_err(LoginError::Validation)?;
        let id = self
            .store
            .create(NewAccount {
                name: reg.account,
                password: reg.password,
                quiz1: reg.quiz1,
                answer1: reg.answer1,
                quiz2: reg.quiz2,
                answer2: reg.answer2,
                reg_ip: ip,
                reg_time: (now_ms / 1000) as i64,
            })
            .await?;
        Ok(id)
    }

    /// 登录（CM_IDPASSWORD 2009）：限频→封禁→错误计数上限→密码校验→记录。
    pub async fn login(
        &self,
        account: &str,
        password: &str,
        ip: &str,
        now_ms: u64,
    ) -> Result<LoginOk, LoginError> {
        self.touch_rate(account, now_ms)?;
        self.login_checked(account, password, ip, now_ms).await
    }

    /// 登录校验（不触碰跨操作 `touch_rate`）：供 5500 网络层使用——原版 LoginSrv 的
    /// 注册与登录限频相互独立（0003 实测注册后 629ms 即登录成功），同种操作间隔由
    /// 网络层按操作类型分别限速。
    pub async fn login_checked(
        &self,
        account: &str,
        password: &str,
        ip: &str,
        now_ms: u64,
    ) -> Result<LoginOk, LoginError> {
        // 拒绝列表（P3-T02）：账号/IP 命中即拒；机器码由网关注入（P3 扩展，此处空串跳过）
        if self.moderation.rejects_login(account, ip, "") {
            return Err(LoginError::Denied("account-or-ip"));
        }
        let acc = match self.store.get_by_name(account).await {
            Ok(a) => a,
            Err(openm2_db::DbError::NotFound(_)) => return Err(LoginError::InvalidCredentials),
            Err(e) => return Err(e.into()),
        };
        let now_s = (now_ms / 1000) as i64;
        if acc.ban_until > now_s {
            return Err(LoginError::Banned(acc.ban_until));
        }
        if acc.error_count >= self.cfg.max_login_errors {
            return Err(LoginError::TooManyErrors);
        }
        if !self.store.verify_password(account, password).await? {
            self.store.bump_error_count(account).await?;
            return Err(LoginError::InvalidCredentials);
        }
        self.store.record_login(account, ip, now_s).await?;
        Ok(LoginOk {
            account_id: acc.id,
            must_change_pw: acc.must_change_pw,
            l2_required: self.cfg.enabled_l2_password && !acc.l2_password.is_empty(),
            addiction: crate::addiction::classify(self.cfg.addiction_enabled, 0),
        })
    }

    /// 改密（CM_UPDATEUSER 2004）：限频→旧密码校验→更新。
    pub async fn change_password(
        &self,
        account: &str,
        old_pw: &str,
        new_pw: &str,
        now_ms: u64,
    ) -> Result<(), LoginError> {
        self.touch_rate(account, now_ms)?;
        if !self.store.verify_password(account, old_pw).await? {
            return Err(LoginError::InvalidCredentials);
        }
        // 新口令构成限制复用注册开关（账号名参与 -4 比较）
        let reg = Registration {
            account,
            password: new_pw,
            quiz1: "placeholder",
            answer1: "placeholder",
            quiz2: "placeholder",
            answer2: "placeholder",
        };
        policy::validate_registration(&self.cfg, &reg).map_err(LoginError::Validation)?;
        self.store.change_password(account, new_pw).await?;
        Ok(())
    }

    /// 找回密码（2010）：开关→限频→两组密保全对→重置口令。
    pub async fn getback_password(
        &self,
        account: &str,
        answer1: &str,
        answer2: &str,
        new_pw: &str,
        now_ms: u64,
    ) -> Result<(), LoginError> {
        if !self.cfg.getback_password {
            return Err(LoginError::Validation(509));
        }
        self.touch_rate(account, now_ms)?;
        let acc = self.store.get_by_name(account).await?;
        if !acc.answer1.eq_ignore_ascii_case(answer1) || !acc.answer2.eq_ignore_ascii_case(answer2)
        {
            return Err(LoginError::InvalidCredentials);
        }
        self.store.change_password(account, new_pw).await?;
        Ok(())
    }

    /// 设置/清除二级密码（EnabledL2Password 总开关）。
    pub async fn set_l2_password(
        &self,
        account: &str,
        login_pw: &str,
        l2: &str,
        now_ms: u64,
    ) -> Result<(), LoginError> {
        if !self.cfg.enabled_l2_password {
            return Err(LoginError::L2Disabled);
        }
        self.touch_rate(account, now_ms)?;
        if !self.store.verify_password(account, login_pw).await? {
            return Err(LoginError::InvalidCredentials);
        }
        if !l2.is_empty()
            && self.cfg.disable_id_same_l2_password
            && l2.eq_ignore_ascii_case(account)
        {
            return Err(LoginError::Validation(-4));
        }
        self.store.set_l2_password(account, l2).await?;
        Ok(())
    }

    /// 校验二级密码（2006 语义；未设置恒通过）。
    pub async fn verify_l2_password(&self, account: &str, l2: &str) -> Result<bool, LoginError> {
        if !self.cfg.enabled_l2_password {
            return Err(LoginError::L2Disabled);
        }
        Ok(self.store.verify_l2_password(account, l2).await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn service(cfg: LoginConfig) -> LoginService {
        let store = AccountStore::open_memory().await.unwrap();
        LoginService::new(store, cfg)
    }

    fn reg<'a>(account: &'a str) -> Registration<'a> {
        Registration {
            account,
            password: "pw123abc",
            quiz1: "qone",
            answer1: "aone",
            quiz2: "qtwo",
            answer2: "atwo",
        }
    }

    #[tokio::test]
    async fn register_login_flow() {
        let svc = service(LoginConfig::default()).await;
        let id = svc.register(reg("player01"), "127.0.0.1", 0).await.unwrap();
        let ok = svc
            .login("player01", "pw123abc", "127.0.0.1", 5000)
            .await
            .unwrap();
        assert_eq!(ok.account_id, id);
        assert!(!ok.must_change_pw);
        assert!(!ok.l2_required);
    }

    #[tokio::test]
    async fn registration_disabled_and_validation() {
        let cfg = LoginConfig {
            enable_making_id: false,
            ..Default::default()
        };
        let svc = service(cfg).await;
        assert!(matches!(
            svc.register(reg("player01"), "ip", 0).await,
            Err(LoginError::RegistrationDisabled)
        ));
        let svc = service(LoginConfig::default()).await;
        let mut r = reg("player01");
        r.account = "abc";
        assert!(matches!(
            svc.register(r, "ip", 0).await,
            Err(LoginError::Validation(-2))
        ));
    }

    #[tokio::test]
    async fn rate_limit_3000ms() {
        let svc = service(LoginConfig::default()).await;
        svc.register(reg("player01"), "ip", 10_000).await.unwrap();
        // 同账号 2999ms 内再操作 → 限频
        assert!(matches!(
            svc.login("player01", "pw123abc", "ip", 12_999).await,
            Err(LoginError::RateLimited)
        ));
        // 3000ms 边界放行
        assert!(
            svc.login("player01", "pw123abc", "ip", 13_000)
                .await
                .is_ok()
        );
    }

    #[tokio::test]
    async fn wrong_password_counts_to_lockout() {
        let svc = service(LoginConfig::default()).await;
        svc.register(reg("player01"), "ip", 0).await.unwrap();
        let mut t = 5000;
        for _ in 0..5 {
            assert!(matches!(
                svc.login("player01", "bad-pass", "ip", t).await,
                Err(LoginError::InvalidCredentials)
            ));
            t += 5000;
        }
        // 第 6 次：计数达上限 → TooManyErrors（503 分支）
        assert!(matches!(
            svc.login("player01", "pw123abc", "ip", t).await,
            Err(LoginError::TooManyErrors)
        ));
    }

    #[tokio::test]
    async fn unknown_account_and_ban() {
        let svc = service(LoginConfig::default()).await;
        assert!(matches!(
            svc.login("ghost", "x", "ip", 0).await,
            Err(LoginError::InvalidCredentials)
        ));
        svc.register(reg("player01"), "ip", 0).await.unwrap();
        svc.store.set_ban("player01", 100).await.unwrap();
        assert!(matches!(
            svc.login("player01", "pw123abc", "ip", 50_000).await,
            Err(LoginError::Banned(100))
        ));
        // 封禁到期放行
        assert!(
            svc.login("player01", "pw123abc", "ip", 101_000)
                .await
                .is_ok()
        );
    }

    #[tokio::test]
    async fn change_password_flow() {
        let svc = service(LoginConfig::default()).await;
        svc.register(reg("player01"), "ip", 0).await.unwrap();
        assert!(matches!(
            svc.change_password("player01", "wrong", "newpw123", 5000)
                .await,
            Err(LoginError::InvalidCredentials)
        ));
        svc.change_password("player01", "pw123abc", "newpw123", 10_000)
            .await
            .unwrap();
        assert!(
            svc.login("player01", "newpw123", "ip", 15_000)
                .await
                .is_ok()
        );
    }

    #[tokio::test]
    async fn getback_password_flow() {
        let svc = service(LoginConfig::default()).await;
        svc.register(reg("player01"), "ip", 0).await.unwrap();
        // 答案错
        assert!(matches!(
            svc.getback_password("player01", "aone", "wrong", "reset123", 5000)
                .await,
            Err(LoginError::InvalidCredentials)
        ));
        svc.getback_password("player01", "AONE", "atwo", "reset123", 10_000)
            .await
            .unwrap();
        assert!(
            svc.login("player01", "reset123", "ip", 15_000)
                .await
                .is_ok()
        );
        // 开关关闭 → 509
        let cfg = LoginConfig {
            getback_password: false,
            ..Default::default()
        };
        let svc2 = service(cfg).await;
        assert!(matches!(
            svc2.getback_password("x", "a", "b", "c", 0).await,
            Err(LoginError::Validation(509))
        ));
    }

    #[tokio::test]
    async fn l2_password_flow() {
        // 总开关关闭 → L2Disabled
        let svc = service(LoginConfig::default()).await;
        svc.register(reg("player01"), "ip", 0).await.unwrap();
        assert!(matches!(
            svc.set_l2_password("player01", "pw123abc", "l2pass", 5000)
                .await,
            Err(LoginError::L2Disabled)
        ));
        let cfg = LoginConfig {
            enabled_l2_password: true,
            disable_id_same_l2_password: true,
            ..Default::default()
        };
        let svc = service(cfg).await;
        svc.register(reg("player01"), "ip", 0).await.unwrap();
        // L2 == 账号名 → -4
        assert!(matches!(
            svc.set_l2_password("player01", "pw123abc", "PLAYER01", 5000)
                .await,
            Err(LoginError::Validation(-4))
        ));
        svc.set_l2_password("player01", "pw123abc", "l2pass99", 10_000)
            .await
            .unwrap();
        assert!(
            svc.verify_l2_password("player01", "l2pass99")
                .await
                .unwrap()
        );
        assert!(!svc.verify_l2_password("player01", "wrong").await.unwrap());
        // 登录回执标记 l2_required
        let ok = svc
            .login("player01", "pw123abc", "ip", 15_000)
            .await
            .unwrap();
        assert!(ok.l2_required);
        // 清除后不再要求
        svc.set_l2_password("player01", "pw123abc", "", 20_000)
            .await
            .unwrap();
        let ok = svc
            .login("player01", "pw123abc", "ip", 25_000)
            .await
            .unwrap();
        assert!(!ok.l2_required);
    }

    #[tokio::test]
    async fn deny_lists_block_login_per_switch() {
        use openm2_db::{DenyLists, ModerationSwitches, NameFilter};
        let m = Moderation::new(
            ModerationSwitches::default(),
            NameFilter::default(),
            DenyLists::from_lists("badacc", "", "1.2.3.4", "10.0.", ""),
        );
        let svc = service(LoginConfig::default()).await.with_moderation(m);
        svc.register(reg("badacc"), "9.9.9.9", 0).await.unwrap();
        svc.register(reg("goodacc"), "9.9.9.9", 5000).await.unwrap();
        // 账号名单命中
        assert!(matches!(
            svc.login("badacc", "pw123abc", "9.9.9.9", 10_000).await,
            Err(LoginError::Denied(_))
        ));
        // 精确 IP 命中
        assert!(matches!(
            svc.login("goodacc", "pw123abc", "1.2.3.4", 15_000).await,
            Err(LoginError::Denied(_))
        ));
        // IP 段命中
        assert!(matches!(
            svc.login("goodacc", "pw123abc", "10.0.7.7", 20_000).await,
            Err(LoginError::Denied(_))
        ));
        // 正常放行
        assert!(
            svc.login("goodacc", "pw123abc", "9.9.9.9", 25_000)
                .await
                .is_ok()
        );
        // 开关全关 → 名单失效
        let off = Moderation::new(
            ModerationSwitches {
                deny_account: false,
                deny_ip: false,
                deny_ip_local: false,
                ..ModerationSwitches::default()
            },
            NameFilter::default(),
            DenyLists::from_lists("badacc", "", "1.2.3.4", "10.0.", ""),
        );
        let svc2 = service(LoginConfig::default()).await.with_moderation(off);
        svc2.register(reg("badacc"), "1.2.3.4", 0).await.unwrap();
        assert!(
            svc2.login("badacc", "pw123abc", "1.2.3.4", 5000)
                .await
                .is_ok()
        );
    }

    #[tokio::test]
    async fn banned_words_rejected() {
        let svc = service(LoginConfig::default())
            .await
            .with_banned_words(vec!["admin".into()]);
        let mut r = reg("player01");
        r.account = "admin01";
        assert!(matches!(
            svc.register(r, "ip", 0).await,
            Err(LoginError::Validation(-21))
        ));
    }
}
