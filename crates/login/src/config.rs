//! login 配置：Logsrv.ini [Server] 开关映射（P1-T05，login.md §3.1/§3.2）。
//!
//! 键名与 LFM2 Logsrv.ini 一致（import-ini P1-T10 直接映射）；
//! ControlPassword 不导入默认值（净室约束）。INI 解析仅 ASCII 键值；
//! GBK 边界在 import-ini 层处理（§2.5）。

use std::collections::HashMap;

/// login 服务开关（默认值对齐 LFM2 出厂 Logsrv.ini 的语义安全侧）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginConfig {
    /// EnableMakingID：允许注册（0=拒绝，login.md 2002 分支）。
    pub enable_making_id: bool,
    /// GetbackPassword：允许找回密码（0=拒绝 509，login.md 2010 分支）。
    pub getback_password: bool,
    /// DisableIDSamePassword：口令不得与账号相同（-4）。
    pub disable_id_same_password: bool,
    /// DisableQuizSameAnswer：密保答案不得与账号相同（-5/-6）。
    pub disable_quiz_same_answer: bool,
    /// DisableIDSameL2Password：二级密码不得与账号相同。
    pub disable_id_same_l2_password: bool,
    /// DisablePasswordSameChr：口令不得全同字符（-18）。
    pub disable_password_same_chr: bool,
    /// DisablePasswordAllNum：口令不得纯数字（-19）。
    pub disable_password_all_num: bool,
    /// DisablePasswordAllLetter：口令不得纯字母（-20）。
    pub disable_password_all_letter: bool,
    /// EnabledL2Password：二级密码功能总开关。
    pub enabled_l2_password: bool,
    /// UnLockAccount：允许自助解锁。
    pub unlock_account: bool,
    /// TestServer：测试服模式（放宽部分限制，P1 仅记录）。
    pub test_server: bool,
    /// 登录失败错误计数上限（login.md §3.2：≥5 → 503）。
    pub max_login_errors: i64,
    /// 操作限频窗口毫秒（login.md §3：3000ms）。
    pub op_interval_ms: u64,
    /// 服务器名（ServerName）。
    pub server_name: String,
}

impl Default for LoginConfig {
    fn default() -> Self {
        Self {
            enable_making_id: true,
            getback_password: true,
            disable_id_same_password: false,
            disable_quiz_same_answer: false,
            disable_id_same_l2_password: false,
            disable_password_same_chr: false,
            disable_password_all_num: false,
            disable_password_all_letter: false,
            enabled_l2_password: false,
            unlock_account: true,
            test_server: false,
            max_login_errors: 5,
            op_interval_ms: 3000,
            server_name: "OpenM2".to_string(),
        }
    }
}

impl LoginConfig {
    /// 从 INI 文本解析（[Server] 组；键大小写不敏感；未知键忽略）。
    /// 值非 0 即 true（LFM2 布尔开关语义）。
    pub fn from_ini_str(text: &str) -> Self {
        let mut cfg = Self::default();
        let mut section = String::new();
        let mut server: HashMap<String, String> = HashMap::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
                continue;
            }
            if let Some(name) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                section = name.trim().to_ascii_lowercase();
                continue;
            }
            if section == "server" {
                if let Some((k, v)) = line.split_once('=') {
                    server.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
                }
            }
        }
        let flag = |key: &str, default: bool| -> bool {
            server
                .get(key)
                .map(|v| v.parse::<i64>().map(|n| n != 0).unwrap_or(default))
                .unwrap_or(default)
        };
        cfg.enable_making_id = flag("enablemakingid", cfg.enable_making_id);
        cfg.getback_password = flag("getbackpassword", cfg.getback_password);
        cfg.disable_id_same_password = flag("disableidsamepassword", cfg.disable_id_same_password);
        cfg.disable_quiz_same_answer = flag("disablequizsameanswer", cfg.disable_quiz_same_answer);
        cfg.disable_id_same_l2_password =
            flag("disableidsamel2password", cfg.disable_id_same_l2_password);
        cfg.disable_password_same_chr =
            flag("disablepasswordsamechr", cfg.disable_password_same_chr);
        cfg.disable_password_all_num = flag("disablepasswordallnum", cfg.disable_password_all_num);
        cfg.disable_password_all_letter =
            flag("disablepasswordallletter", cfg.disable_password_all_letter);
        cfg.enabled_l2_password = flag("enabledl2password", cfg.enabled_l2_password);
        cfg.unlock_account = flag("unlockaccount", cfg.unlock_account);
        cfg.test_server = flag("testserver", cfg.test_server);
        if let Some(v) = server.get("servername") {
            cfg.server_name = v.clone();
        }
        cfg
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_safe_side() {
        let c = LoginConfig::default();
        assert!(c.enable_making_id);
        assert!(!c.enabled_l2_password);
        assert_eq!(c.max_login_errors, 5);
        assert_eq!(c.op_interval_ms, 3000);
    }

    #[test]
    fn parse_lfm2_style_ini() {
        // 键名/布局仿 LFM2 Logsrv.ini（格式参考，非复制数据）
        let ini = "[Server]\n\
                   ServerName=OpenM2Test\n\
                   EnableMakingID=0\n\
                   GetbackPassword=1\n\
                   DisableIDSamePassword=1\n\
                   DisablePasswordAllNum=1\n\
                   EnabledL2Password=1\n\
                   TestServer=1\n\
                   ControlPassword=should-be-ignored\n\
                   [DB]\n\
                   IdDir=.\\DB\\\n"; // portability:allow INI 夹具数据（LFM2 格式含反斜杠，非 OS 路径拼接）
        let c = LoginConfig::from_ini_str(ini);
        assert!(!c.enable_making_id);
        assert!(c.getback_password);
        assert!(c.disable_id_same_password);
        assert!(c.disable_password_all_num);
        assert!(c.enabled_l2_password);
        assert!(c.test_server);
        assert_eq!(c.server_name, "OpenM2Test");
        // 未出现的键保持默认
        assert!(!c.disable_password_all_letter);
    }

    #[test]
    fn case_insensitive_and_comments() {
        let ini = "; comment\n[SERVER]\nenablemakingid=0\n# another\nENABLEDl2PASSWORD=2\n";
        let c = LoginConfig::from_ini_str(ini);
        assert!(!c.enable_making_id);
        assert!(c.enabled_l2_password); // 非 0 即 true
    }
}
