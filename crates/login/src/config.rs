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
    // ---- F2.12：Logsrv.ini [Server] 前 40 键其余项（ControlPassword 不导入）----
    /// ShowBlockIPLog：记录封禁 IP 日志。
    pub show_block_ip_log: bool,
    /// GetbackPasswordCheckAll：找回密码须两组密保全对。
    pub getback_password_check_all: bool,
    /// sIdentDisableL2SamePassword：二级密码不得与账号相同（变体键）。
    pub ident_disable_l2_same_password: bool,
    /// AutoClearID：自动清理长期未登录账号。
    pub auto_clear_id: bool,
    /// AutoClearTime：自动清理阈值（天）。
    pub auto_clear_time: i64,
    /// UnLockAccountTime：自助解锁冷却（秒语义，样本未确证单位，仅记录）。
    pub unlock_account_time: i64,
    /// DynamicIPMode：动态 IP 模式。
    pub dynamic_ip_mode: bool,
    /// RandCodeLogin：登录验证码。
    pub rand_code_login: bool,
    /// RandCodeLoginReg：注册验证码。
    pub rand_code_login_reg: bool,
    /// RandCodePwdGetback：找回密码验证码。
    pub rand_code_pwd_getback: bool,
    /// RandCodePwdChange：改密验证码。
    pub rand_code_pwd_change: bool,
    /// LoginWaveValue：登录波动值（限流语义，仅记录）。
    pub login_wave_value: i64,
    /// OtherWaveValue：其它操作波动值。
    pub other_wave_value: i64,
    /// RandomCodeErrorMaxCount：验证码错误上限。
    pub random_code_error_max_count: i64,
    /// RandomCodeRefreshMaxCount：验证码刷新上限。
    pub random_code_refresh_max_count: i64,
    /// ReadyServers：就绪服务数。
    pub ready_servers: i64,
    /// 端口组（样本：GatePort=5500/ServerPort=5600/MonPort=3000/DBSPort=16300/FeePort=16301/LogPort=16301）。
    pub gate_port: u16,
    pub server_port: u16,
    pub mon_port: u16,
    pub control_port: u16,
    pub dbs_port: u16,
    pub fee_port: u16,
    pub log_port: u16,
    /// 地址组（DBServer/FeeServer/LogServer/GateAddr/ServerAddr/MonAddr）。
    pub db_server: String,
    pub fee_server: String,
    pub log_server: String,
    pub gate_addr: String,
    pub server_addr: String,
    pub mon_addr: String,
    /// F2.9：防沉迷开关（净室自定键 EnableAddictionCheck，LFM2 无对应证据）。
    pub addiction_enabled: bool,
    // ---- F2.8：实名认证（样本 Logsrv.ini [Server] 47-56 行 10 键）----
    /// OpenCertification：实名认证总开关（样本出厂 0）。
    pub open_certification: bool,
    /// CertificationURL：第三方核验接口（样本 eid.shumaidata.com/eid/check；
    /// 默认空，由部署者配置，不内置第三方端点）。
    pub certification_url: String,
    /// CertificationAppCode：阿里云市场 APPCODE（凭据；样本为空，绝不内置出厂值）。
    pub certification_app_code: String,
    /// CertificationIndex：核验通道序号（样本 1；语义未确证，仅记录）。
    pub certification_index: i64,
    /// CertificationCardID：身份证号查询参数名（样本 idcard）。
    pub certification_card_id: String,
    /// CertificationName：姓名查询参数名（样本 name）。
    pub certification_name: String,
    /// CertificationRetFiled1/RetValue1：响应判定字段 1（样本 code=0）。
    pub certification_ret_filed1: String,
    pub certification_ret_value1: String,
    /// CertificationRetFiled2/RetValue2：响应判定字段 2（样本 result.res=1，点路径）。
    pub certification_ret_filed2: String,
    pub certification_ret_value2: String,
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
            show_block_ip_log: false,
            getback_password_check_all: true,
            ident_disable_l2_same_password: false,
            auto_clear_id: false,
            auto_clear_time: 0,
            unlock_account_time: 0,
            dynamic_ip_mode: false,
            rand_code_login: false,
            rand_code_login_reg: false,
            rand_code_pwd_getback: false,
            rand_code_pwd_change: false,
            login_wave_value: 0,
            other_wave_value: 0,
            random_code_error_max_count: 5,
            random_code_refresh_max_count: 3,
            ready_servers: 0,
            gate_port: 5500,
            server_port: 5600,
            mon_port: 3000,
            control_port: 0,
            dbs_port: 16300,
            fee_port: 16301,
            log_port: 16301,
            db_server: "127.0.0.1".to_string(),
            fee_server: "127.0.0.1".to_string(),
            log_server: "127.0.0.1".to_string(),
            gate_addr: "127.0.0.1".to_string(),
            server_addr: "127.0.0.1".to_string(),
            mon_addr: "127.0.0.1".to_string(),
            addiction_enabled: false,
            open_certification: false,
            certification_url: String::new(),
            certification_app_code: String::new(),
            certification_index: 1,
            certification_card_id: "idcard".to_string(),
            certification_name: "name".to_string(),
            certification_ret_filed1: "code".to_string(),
            certification_ret_value1: "0".to_string(),
            certification_ret_filed2: "result.res".to_string(),
            certification_ret_value2: "1".to_string(),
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
        // F2.12：前 40 键其余项逐项映射
        cfg.show_block_ip_log = flag("showblockiplog", cfg.show_block_ip_log);
        cfg.getback_password_check_all =
            flag("getbackpasswordcheckall", cfg.getback_password_check_all);
        cfg.ident_disable_l2_same_password = flag(
            "sidentdisablel2samepassword",
            cfg.ident_disable_l2_same_password,
        );
        cfg.auto_clear_id = flag("autoclearid", cfg.auto_clear_id);
        cfg.dynamic_ip_mode = flag("dynamicipmode", cfg.dynamic_ip_mode);
        cfg.rand_code_login = flag("randcodelogin", cfg.rand_code_login);
        cfg.rand_code_login_reg = flag("randcodeloginreg", cfg.rand_code_login_reg);
        cfg.rand_code_pwd_getback = flag("randcodepwdgetback", cfg.rand_code_pwd_getback);
        cfg.rand_code_pwd_change = flag("randcodepwdchange", cfg.rand_code_pwd_change);
        cfg.addiction_enabled = flag("enableaddictioncheck", cfg.addiction_enabled);
        // F2.8：实名认证 10 键（AppCode 为凭据，仅显式配置时导入，无出厂值）
        cfg.open_certification = flag("opencertification", cfg.open_certification);
        let num = |key: &str, default: i64| -> i64 {
            server
                .get(key)
                .and_then(|v| v.parse::<i64>().ok())
                .unwrap_or(default)
        };
        cfg.auto_clear_time = num("autocleartime", cfg.auto_clear_time);
        cfg.unlock_account_time = num("unlockaccounttime", cfg.unlock_account_time);
        cfg.login_wave_value = num("loginwavevalue", cfg.login_wave_value);
        cfg.other_wave_value = num("otherwavevalue", cfg.other_wave_value);
        cfg.random_code_error_max_count =
            num("randomcodeerrormaxcount", cfg.random_code_error_max_count);
        cfg.random_code_refresh_max_count = num(
            "randomcoderefreshmaxcount",
            cfg.random_code_refresh_max_count,
        );
        cfg.ready_servers = num("readyservers", cfg.ready_servers);
        cfg.certification_index = num("certificationindex", cfg.certification_index);
        let port = |key: &str, default: u16| -> u16 {
            server
                .get(key)
                .and_then(|v| v.parse::<u16>().ok())
                .unwrap_or(default)
        };
        cfg.gate_port = port("gateport", cfg.gate_port);
        cfg.server_port = port("serverport", cfg.server_port);
        cfg.mon_port = port("monport", cfg.mon_port);
        cfg.control_port = port("controlport", cfg.control_port);
        cfg.dbs_port = port("dbsport", cfg.dbs_port);
        cfg.fee_port = port("feeport", cfg.fee_port);
        cfg.log_port = port("logport", cfg.log_port);
        let addr = |key: &str, default: &str| -> String {
            server
                .get(key)
                .cloned()
                .unwrap_or_else(|| default.to_string())
        };
        cfg.db_server = addr("dbserver", &cfg.db_server);
        cfg.fee_server = addr("feeserver", &cfg.fee_server);
        cfg.log_server = addr("logserver", &cfg.log_server);
        cfg.gate_addr = addr("gateaddr", &cfg.gate_addr);
        cfg.server_addr = addr("serveraddr", &cfg.server_addr);
        cfg.mon_addr = addr("monaddr", &cfg.mon_addr);
        cfg.certification_url = addr("certificationurl", &cfg.certification_url);
        cfg.certification_app_code = addr("certificationappcode", &cfg.certification_app_code);
        cfg.certification_card_id = addr("certificationcardid", &cfg.certification_card_id);
        cfg.certification_name = addr("certificationname", &cfg.certification_name);
        cfg.certification_ret_filed1 =
            addr("certificationretfiled1", &cfg.certification_ret_filed1);
        cfg.certification_ret_value1 =
            addr("certificationretvalue1", &cfg.certification_ret_value1);
        cfg.certification_ret_filed2 =
            addr("certificationretfiled2", &cfg.certification_ret_filed2);
        cfg.certification_ret_value2 =
            addr("certificationretvalue2", &cfg.certification_ret_value2);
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

    /// F2.12：Logsrv.ini [Server] 前 40 键逐项映射矩阵（真实样本键序）。
    /// ControlPassword（第 11 键）不导入；其余 39 键全部有落点。
    #[test]
    fn switch_matrix_first40() {
        let ini = "[Server]\n\
                   DBServer=10.0.0.1\n\
                   FeeServer=10.0.0.2\n\
                   LogServer=10.0.0.3\n\
                   GateAddr=10.0.0.4\n\
                   GatePort=5501\n\
                   ServerAddr=10.0.0.5\n\
                   ServerName=MatrixSrv\n\
                   ServerPort=5601\n\
                   MonAddr=10.0.0.6\n\
                   MonPort=3001\n\
                   ControlPassword=never-imported\n\
                   ControlPort=3002\n\
                   ShowBlockIPLog=1\n\
                   DBSPort=16310\n\
                   FeePort=16311\n\
                   LogPort=16312\n\
                   ReadyServers=3\n\
                   EnableMakingID=0\n\
                   TestServer=1\n\
                   GetbackPassword=0\n\
                   GetbackPasswordCheckAll=0\n\
                   DisableIDSamePassword=1\n\
                   DisableQuizSameAnswer=1\n\
                   DisableIDSameL2Password=1\n\
                   sIdentDisableL2SamePassword=1\n\
                   DisablePasswordSameChr=1\n\
                   DisablePasswordAllNum=1\n\
                   DisablePasswordAllLetter=1\n\
                   AutoClearID=1\n\
                   AutoClearTime=90\n\
                   UnLockAccount=0\n\
                   UnLockAccountTime=600\n\
                   DynamicIPMode=1\n\
                   RandCodeLogin=1\n\
                   RandCodeLoginReg=1\n\
                   RandCodePwdGetback=1\n\
                   RandCodePwdChange=1\n\
                   LoginWaveValue=7\n\
                   OtherWaveValue=9\n\
                   RandomCodeErrorMaxCount=4\n";
        let c = LoginConfig::from_ini_str(ini);
        // 地址组
        assert_eq!(c.db_server, "10.0.0.1");
        assert_eq!(c.fee_server, "10.0.0.2");
        assert_eq!(c.log_server, "10.0.0.3");
        assert_eq!(c.gate_addr, "10.0.0.4");
        assert_eq!(c.server_addr, "10.0.0.5");
        assert_eq!(c.mon_addr, "10.0.0.6");
        assert_eq!(c.server_name, "MatrixSrv");
        // 端口组
        assert_eq!(c.gate_port, 5501);
        assert_eq!(c.server_port, 5601);
        assert_eq!(c.mon_port, 3001);
        assert_eq!(c.control_port, 3002);
        assert_eq!(c.dbs_port, 16310);
        assert_eq!(c.fee_port, 16311);
        assert_eq!(c.log_port, 16312);
        // 布尔开关组
        assert!(c.show_block_ip_log);
        assert!(!c.enable_making_id);
        assert!(c.test_server);
        assert!(!c.getback_password);
        assert!(!c.getback_password_check_all);
        assert!(c.disable_id_same_password);
        assert!(c.disable_quiz_same_answer);
        assert!(c.disable_id_same_l2_password);
        assert!(c.ident_disable_l2_same_password);
        assert!(c.disable_password_same_chr);
        assert!(c.disable_password_all_num);
        assert!(c.disable_password_all_letter);
        assert!(c.auto_clear_id);
        assert!(!c.unlock_account);
        assert!(c.dynamic_ip_mode);
        assert!(c.rand_code_login);
        assert!(c.rand_code_login_reg);
        assert!(c.rand_code_pwd_getback);
        assert!(c.rand_code_pwd_change);
        // 数值组
        assert_eq!(c.ready_servers, 3);
        assert_eq!(c.auto_clear_time, 90);
        assert_eq!(c.unlock_account_time, 600);
        assert_eq!(c.login_wave_value, 7);
        assert_eq!(c.other_wave_value, 9);
        assert_eq!(c.random_code_error_max_count, 4);
        // 未出现的第 41 键保持默认；ControlPassword 无落点（净室）
        assert_eq!(c.random_code_refresh_max_count, 3);
        // 缺省全默认（39 键均有安全侧默认值）
        let d = LoginConfig::from_ini_str("[Server]\n");
        assert_eq!(d.gate_port, 5500);
        assert_eq!(d.server_port, 5600);
        assert!(!d.show_block_ip_log);
        assert!(d.getback_password_check_all);
    }
}
