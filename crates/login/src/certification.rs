//! F2.8：实名认证 URL 对接（login.md §10；样本 Logsrv.ini 47-56 行 10 键）。
//!
//! 证据：LoginSrv 二进制 `https://eid.shumaidata.com/eid/check` + `idcard/name/code`
//! 字面量 + `Authorization:APPCODE ` 头 + `?`/`=`/`&` GET 拼接；样本 ini：
//! OpenCertification/CertificationURL/AppCode/Index/CardID/Name/RetFiled1/RetValue1/
//! RetFiled2/RetValue2（result.res 点路径）。
//!
//! 净室：不内置第三方端点与 APPCODE（凭据由部署者配置）；HTTP 发送经可插拔
//! [`CertTransport`]（同 m2 gold 网关风格），本模块只做请求构造与响应判定，
//! 不引入 HTTP 客户端依赖。查询值按 UTF-8 百分号编码（原版编码未确证，延后项）。

use crate::config::LoginConfig;

/// 实名认证错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CertError {
    /// OpenCertification=0：功能关闭。
    #[error("certification disabled")]
    Disabled,
    /// URL 或 APPCODE 未配置（净室：无出厂值）。
    #[error("certification not configured (url/appcode empty)")]
    NotConfigured,
    /// 输入为空（身份证号/姓名）。
    #[error("empty idcard or name")]
    EmptyInput,
    /// 传输层失败（由 transport 报告）。
    #[error("transport: {0}")]
    Transport(String),
    /// 响应非 JSON。
    #[error("response is not valid json")]
    BadJson,
    /// 判定字段不匹配（核验未通过）。
    #[error("verification mismatch: {0}")]
    Mismatch(String),
}

/// 可插拔 HTTP GET 传输：返回响应体文本。部署方注入真实客户端；测试用 Mock。
pub trait CertTransport {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<String, CertError>;
}

/// 测试传输：固定响应（或固定错误）。
pub struct MockTransport {
    pub body: Result<String, String>,
}

impl CertTransport for MockTransport {
    fn get(&self, _url: &str, _headers: &[(String, String)]) -> Result<String, CertError> {
        self.body.clone().map_err(CertError::Transport)
    }
}

/// 实名认证器：从 LoginConfig 构造，持有判定规则（不持有 HTTP 客户端）。
#[derive(Debug, Clone)]
pub struct Certifier {
    pub enabled: bool,
    pub url: String,
    pub app_code: String,
    pub card_id_param: String,
    pub name_param: String,
    pub ret_filed1: String,
    pub ret_value1: String,
    pub ret_filed2: String,
    pub ret_value2: String,
}

impl Certifier {
    pub fn from_config(cfg: &LoginConfig) -> Self {
        Self {
            enabled: cfg.open_certification,
            url: cfg.certification_url.clone(),
            app_code: cfg.certification_app_code.clone(),
            card_id_param: cfg.certification_card_id.clone(),
            name_param: cfg.certification_name.clone(),
            ret_filed1: cfg.certification_ret_filed1.clone(),
            ret_value1: cfg.certification_ret_value1.clone(),
            ret_filed2: cfg.certification_ret_filed2.clone(),
            ret_value2: cfg.certification_ret_value2.clone(),
        }
    }

    /// 构造 GET URL 与 Authorization 头（证据：`Authorization:APPCODE ` + `?=&`）。
    pub fn build_request(
        &self,
        idcard: &str,
        name: &str,
    ) -> Result<(String, Vec<(String, String)>), CertError> {
        if !self.enabled {
            return Err(CertError::Disabled);
        }
        if self.url.is_empty() || self.app_code.is_empty() {
            return Err(CertError::NotConfigured);
        }
        if idcard.is_empty() || name.is_empty() {
            return Err(CertError::EmptyInput);
        }
        let sep = if self.url.contains('?') { '&' } else { '?' };
        let url = format!(
            "{}{}{}={}&{}={}",
            self.url,
            sep,
            self.card_id_param,
            pct_encode(idcard),
            self.name_param,
            pct_encode(name)
        );
        let headers = vec![(
            "Authorization".to_string(),
            format!("APPCODE {}", self.app_code),
        )];
        Ok((url, headers))
    }

    /// 判定响应：RetFiled1/2 点路径取值须分别等于 RetValue1/2（样本 code=0 且 result.res=1）。
    /// 数值与字符串按 JSON 标量文本比较（0 与 "0" 等价）。
    pub fn judge(&self, body: &str) -> Result<(), CertError> {
        let v: serde_json::Value = serde_json::from_str(body).map_err(|_| CertError::BadJson)?;
        for (path, want) in [
            (&self.ret_filed1, &self.ret_value1),
            (&self.ret_filed2, &self.ret_value2),
        ] {
            if path.is_empty() {
                continue; // 未配置的判定字段跳过（样本两字段均配置）
            }
            let got =
                dot_path(&v, path).ok_or_else(|| CertError::Mismatch(format!("{path} missing")))?;
            let got_text = match got {
                serde_json::Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            if got_text != *want {
                return Err(CertError::Mismatch(format!(
                    "{path}={got_text}, want {want}"
                )));
            }
        }
        Ok(())
    }

    /// 全链路：构造请求 → transport GET → 判定。
    pub fn verify(
        &self,
        transport: &dyn CertTransport,
        idcard: &str,
        name: &str,
    ) -> Result<(), CertError> {
        let (url, headers) = self.build_request(idcard, name)?;
        let body = transport.get(&url, &headers)?;
        self.judge(&body)
    }
}

/// JSON 点路径取值（`result.res` → obj["result"]["res"]）。
fn dot_path<'a>(v: &'a serde_json::Value, path: &str) -> Option<&'a serde_json::Value> {
    let mut cur = v;
    for seg in path.split('.') {
        cur = cur.get(seg)?;
    }
    Some(cur)
}

/// 查询值百分号编码（UTF-8；保留 unreserved 字符）。
fn pct_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg_on() -> LoginConfig {
        let ini = "[Server]\n\
                   OpenCertification=1\n\
                   CertificationURL=https://eid.example.test/eid/check\n\
                   CertificationAppCode=test-app-code\n\
                   CertificationIndex=1\n\
                   CertificationCardID=idcard\n\
                   CertificationName=name\n\
                   CertificationRetFiled1=code\n\
                   CertificationRetValue1=0\n\
                   CertificationRetFiled2=result.res\n\
                   CertificationRetValue2=1\n";
        LoginConfig::from_ini_str(ini)
    }

    /// 样本 10 键映射（含点路径字段名与出厂安全侧）。
    #[test]
    fn config_maps_ten_keys() {
        let c = cfg_on();
        assert!(c.open_certification);
        assert_eq!(c.certification_url, "https://eid.example.test/eid/check");
        assert_eq!(c.certification_app_code, "test-app-code");
        assert_eq!(c.certification_index, 1);
        assert_eq!(c.certification_card_id, "idcard");
        assert_eq!(c.certification_name, "name");
        assert_eq!(c.certification_ret_filed1, "code");
        assert_eq!(c.certification_ret_value1, "0");
        assert_eq!(c.certification_ret_filed2, "result.res");
        assert_eq!(c.certification_ret_value2, "1");
        // 出厂安全侧：关闭、无端点、无凭据
        let d = LoginConfig::default();
        assert!(!d.open_certification);
        assert!(d.certification_url.is_empty());
        assert!(d.certification_app_code.is_empty());
    }

    /// 请求构造：GET ?idcard=&name= + Authorization:APPCODE 头（二进制证据）。
    #[test]
    fn build_request_get_and_appcode_header() {
        let cert = Certifier::from_config(&cfg_on());
        let (url, headers) = cert.build_request("110101199001011234", "张三").unwrap();
        assert!(
            url.starts_with("https://eid.example.test/eid/check?idcard=110101199001011234&name=")
        );
        assert!(url.contains("%E5%BC%A0%E4%B8%89")); // UTF-8 百分号编码
        assert_eq!(headers.len(), 1);
        assert_eq!(headers[0].0, "Authorization");
        assert_eq!(headers[0].1, "APPCODE test-app-code");
        // 已有查询串时用 & 续接
        let mut c2 = cfg_on();
        c2.certification_url = "https://eid.example.test/check?v=2".into();
        let (u2, _) = Certifier::from_config(&c2)
            .build_request("x1", "n")
            .unwrap();
        assert!(u2.contains("?v=2&idcard=x1&name=n"));
    }

    /// 判定：code=0 且 result.res=1 通过；任一不符/缺失/坏 JSON 拒绝。
    #[test]
    fn judge_dot_path_both_fields() {
        let cert = Certifier::from_config(&cfg_on());
        assert!(cert.judge(r#"{"code":0,"result":{"res":1}}"#).is_ok());
        assert!(cert.judge(r#"{"code":"0","result":{"res":"1"}}"#).is_ok()); // 标量文本等价
        assert!(matches!(
            cert.judge(r#"{"code":0,"result":{"res":2}}"#),
            Err(CertError::Mismatch(_))
        ));
        assert!(matches!(
            cert.judge(r#"{"code":1,"result":{"res":1}}"#),
            Err(CertError::Mismatch(_))
        ));
        assert!(matches!(
            cert.judge(r#"{"code":0}"#),
            Err(CertError::Mismatch(_))
        ));
        assert!(matches!(cert.judge("not json"), Err(CertError::BadJson)));
    }

    /// 全链路：Mock transport 通过/拒绝；开关/未配置/空输入前置拒绝。
    #[test]
    fn verify_full_flow_and_guards() {
        let cert = Certifier::from_config(&cfg_on());
        let ok = MockTransport {
            body: Ok(r#"{"code":0,"result":{"res":1}}"#.into()),
        };
        assert!(cert.verify(&ok, "110101199001011234", "张三").is_ok());
        let bad = MockTransport {
            body: Ok(r#"{"code":0,"result":{"res":2}}"#.into()),
        };
        assert!(matches!(
            cert.verify(&bad, "x", "n"),
            Err(CertError::Mismatch(_))
        ));
        let down = MockTransport {
            body: Err("connection refused".into()),
        };
        assert!(matches!(
            cert.verify(&down, "x", "n"),
            Err(CertError::Transport(_))
        ));
        // 关闭
        let off = Certifier::from_config(&LoginConfig::default());
        assert!(matches!(
            off.verify(&ok, "x", "n"),
            Err(CertError::Disabled)
        ));
        // 开启但未配置 URL/APPCODE（净室无出厂值）
        let mut c = cfg_on();
        c.certification_app_code = String::new();
        assert!(matches!(
            Certifier::from_config(&c).verify(&ok, "x", "n"),
            Err(CertError::NotConfigured)
        ));
        // 空输入
        assert!(matches!(
            cert.verify(&ok, "", "n"),
            Err(CertError::EmptyInput)
        ));
        assert!(matches!(
            cert.verify(&ok, "x", ""),
            Err(CertError::EmptyInput)
        ));
    }
}
