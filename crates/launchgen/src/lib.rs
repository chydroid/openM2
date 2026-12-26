//! openm2-launchgen：登录器配置生成（F10，P5-T08）。
//!
//! 规格：docs/protocol/launchgen.md（证据：登录器/Config.ini [Setup] GBK 键值格式样本）。
//! 净室：不捆绑素材；不复制原版口令（更新密码/RunGatePassword 默认空，部署者自填）。
//! GBK↔UTF-8 仅在本 crate 边界（§2.5 纪律）；产物 LF 行尾。

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum GenError {
    /// (步骤号, 字段, 原因)
    #[error("step{0} field `{1}`: {2}")]
    Invalid(u8, &'static str, &'static str),
    #[error("io: {0}")]
    Io(String),
}

/// Step1 服务器信息。
#[derive(Debug, Clone)]
pub struct Step1 {
    pub name: String,
    pub ip: String,
    pub port: u16,
}

/// Step2 列表与更新。
#[derive(Debug, Clone)]
pub struct Step2 {
    /// 列表服务器 ip:port（P5-T07，默认 :1923）。
    pub list_addr: String,
    /// 远程配置 URL（Config.txt）。
    pub config_url: String,
    /// 微端网关 ip:port（可选，P5-T06）。
    pub update_addr: Option<String>,
}

/// Step3 显示与公告。
#[derive(Debug, Clone)]
pub struct Step3 {
    pub shortcut: String,
    pub homepage: String,
    pub notice: String,
    pub windowed: bool,
    pub multi_open: u8,
}

#[derive(Debug, Clone)]
pub struct Wizard {
    pub s1: Step1,
    pub s2: Step2,
    pub s3: Step3,
}

fn valid_host(s: &str) -> bool {
    !s.is_empty() && s.is_ascii() && !s.chars().any(|c| c.is_whitespace() || c == '|' || c == '=')
}

fn valid_endpoint(s: &str) -> bool {
    match s.rsplit_once(':') {
        Some((h, p)) => valid_host(h) && p.parse::<u16>().map(|n| n > 0).unwrap_or(false),
        None => false,
    }
}

impl Wizard {
    /// 三步校验（launchgen.md §1）：失败指明步骤与字段，不产出文件。
    pub fn validate(&self) -> Result<(), GenError> {
        if self.s1.name.trim().is_empty() || self.s1.name.contains('|') {
            return Err(GenError::Invalid(1, "name", "empty or contains |"));
        }
        if !valid_host(&self.s1.ip) {
            return Err(GenError::Invalid(1, "ip", "bad host"));
        }
        if self.s1.port == 0 {
            return Err(GenError::Invalid(1, "port", "must be 1..=65535"));
        }
        if !valid_endpoint(&self.s2.list_addr) {
            return Err(GenError::Invalid(2, "list", "expect ip:port"));
        }
        if !self.s2.config_url.starts_with("http://") && !self.s2.config_url.starts_with("https://")
        {
            return Err(GenError::Invalid(2, "config-url", "expect http(s) URL"));
        }
        if let Some(u) = &self.s2.update_addr {
            if !valid_endpoint(u) {
                return Err(GenError::Invalid(2, "update", "expect ip:port"));
            }
        }
        if self.s3.shortcut.trim().is_empty() {
            return Err(GenError::Invalid(3, "shortcut", "empty"));
        }
        if self.s3.multi_open == 0 || self.s3.multi_open > 16 {
            return Err(GenError::Invalid(3, "multi-open", "must be 1..=16"));
        }
        Ok(())
    }
}

/// UTF-8 → GBK（产物边界转码）。
pub fn to_gbk(text: &str) -> Vec<u8> {
    let (cow, _, _) = encoding_rs::GBK.encode(text);
    cow.into_owned()
}

/// Config.ini（[Setup]，键名沿用样本格式；口令留空由部署者自填）。
pub fn render_config_ini(w: &Wizard) -> String {
    let s3 = &w.s3;
    format!(
        "[Setup]\n\
客户端文件=Client.dat\n\
Resources目录=Resources\n\
快捷方式={shortcut}\n\
配置文件={url}\n\
备用地址={url}\n\
公告地址={notice}\n\
官方首页={homepage}\n\
WindowMode={wm}\n\
多开数量={multi}\n\
ReadLocalSvrList=1\n\
自动刷新=0\n\
刷新速度=120\n\
更新密码=\n\
RunGatePassword=\n",
        shortcut = s3.shortcut,
        url = w.s2.config_url,
        notice = s3.notice,
        homepage = s3.homepage,
        wm = u8::from(s3.windowed),
        multi = s3.multi_open,
    )
}

/// Config.txt 远程配置（自定最小键集，待实机复核，launchgen.md §2.2）。
pub fn render_config_txt(w: &Wizard) -> String {
    format!(
        "[Setup]\n\
ServerName={name}\n\
ServerIP={ip}\n\
ServerPort={port}\n\
ListAddr={list}\n\
UpdateAddr={update}\n",
        name = w.s1.name,
        ip = w.s1.ip,
        port = w.s1.port,
        list = w.s2.list_addr,
        update = w.s2.update_addr.as_deref().unwrap_or(""),
    )
}

/// serverinfo.txt（P5-T06 格式；仅微端地址存在时有内容）。
pub fn render_serverinfo(w: &Wizard) -> Option<String> {
    w.s2.update_addr
        .as_ref()
        .map(|u| format!(";微端IP:微端端口 关键字\n{u} 默认\n"))
}

/// list.txt（P5-T07 格式：10 字段条目 + 注释填充至 ≥1KB）。
pub fn render_list(w: &Wizard) -> String {
    let (micro_ip, micro_port) = match &w.s2.update_addr {
        Some(u) => match u.rsplit_once(':') {
            Some((h, p)) => (h.to_string(), p.to_string()),
            None => ("127.0.0.1".into(), "0".into()),
        },
        None => ("127.0.0.1".into(), "0".into()),
    };
    let mut s = format!(
        "[Server]\n\
; OpenM2 generated list\n\
251=默认分组|{name}|{name}|{ip}|{port}|1|{mip}|{mport}|0|0\n",
        name = w.s1.name,
        ip = w.s1.ip,
        port = w.s1.port,
        mip = micro_ip,
        mport = micro_port,
    );
    while to_gbk(&s).len() < 1024 {
        s.push_str("; padding padding padding padding padding padding padding padding\n");
    }
    s
}

/// 生成全部产物到 out_dir（先整体校验；返回写出的文件路径）。
pub fn generate(w: &Wizard, out_dir: &Path) -> Result<Vec<PathBuf>, GenError> {
    w.validate()?;
    std::fs::create_dir_all(out_dir).map_err(|e| GenError::Io(e.to_string()))?;
    let mut files: Vec<(&str, String)> = vec![
        ("Config.ini", render_config_ini(w)),
        ("Config.txt", render_config_txt(w)),
        ("list.txt", render_list(w)),
    ];
    if let Some(si) = render_serverinfo(w) {
        files.push(("serverinfo.txt", si));
    }
    let mut written = Vec::new();
    for (name, text) in files {
        let path = out_dir.join(name);
        std::fs::write(&path, to_gbk(&text)).map_err(|e| GenError::Io(e.to_string()))?;
        written.push(path);
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wizard() -> Wizard {
        Wizard {
            s1: Step1 {
                name: "OpenM2Test".into(),
                ip: "127.0.0.1".into(),
                port: 7000,
            },
            s2: Step2 {
                list_addr: "127.0.0.1:1923".into(),
                config_url: "http://127.0.0.1/Config.txt".into(),
                update_addr: Some("127.0.0.1:7008".into()),
            },
            s3: Step3 {
                shortcut: "OpenM2".into(),
                homepage: "http://example.invalid".into(),
                notice: "http://example.invalid/notice".into(),
                windowed: true,
                multi_open: 6,
            },
        }
    }

    #[test]
    fn step_validation() {
        assert!(wizard().validate().is_ok());
        let mut w = wizard();
        w.s1.name = " ".into();
        assert!(matches!(w.validate(), Err(GenError::Invalid(1, "name", _))));
        let mut w = wizard();
        w.s1.ip = "bad host".into();
        assert!(matches!(w.validate(), Err(GenError::Invalid(1, "ip", _))));
        let mut w = wizard();
        w.s1.port = 0;
        assert!(matches!(w.validate(), Err(GenError::Invalid(1, "port", _))));
        let mut w = wizard();
        w.s2.list_addr = "127.0.0.1".into();
        assert!(matches!(w.validate(), Err(GenError::Invalid(2, "list", _))));
        let mut w = wizard();
        w.s2.config_url = "ftp://x".into();
        assert!(matches!(
            w.validate(),
            Err(GenError::Invalid(2, "config-url", _))
        ));
        let mut w = wizard();
        w.s2.update_addr = Some("1.2.3.4:0".into());
        assert!(matches!(
            w.validate(),
            Err(GenError::Invalid(2, "update", _))
        ));
        let mut w = wizard();
        w.s3.multi_open = 17;
        assert!(matches!(
            w.validate(),
            Err(GenError::Invalid(3, "multi-open", _))
        ));
        let mut w = wizard();
        w.s3.shortcut = "".into();
        assert!(matches!(
            w.validate(),
            Err(GenError::Invalid(3, "shortcut", _))
        ));
    }

    #[test]
    fn render_lf_and_no_secrets() {
        let w = wizard();
        for text in [
            render_config_ini(&w),
            render_config_txt(&w),
            render_list(&w),
        ] {
            assert!(!text.contains('\r'), "LF only");
            // 净室：不携带原版口令
            assert!(!text.contains("haom2"));
            assert!(!text.contains("V8M2"));
        }
        let ini = render_config_ini(&w);
        assert!(ini.starts_with("[Setup]\n"));
        assert!(ini.contains("快捷方式=OpenM2\n"));
        assert!(ini.contains("WindowMode=1\n"));
        assert!(ini.contains("多开数量=6\n"));
        assert!(ini.contains("更新密码=\n"));
        assert!(render_serverinfo(&w)
            .unwrap()
            .contains("127.0.0.1:7008 默认"));
        let mut no_update = wizard();
        no_update.s2.update_addr = None;
        assert!(render_serverinfo(&no_update).is_none());
        assert!(render_list(&no_update).contains("|127.0.0.1|0|0|0\n"));
    }

    /// 产物 GBK 回读 + 交叉验证：list.txt 可被 listsrv 加载、serverinfo 可被 update 解析。
    #[test]
    fn generate_cross_loadable() {
        let dir = std::env::temp_dir().join(format!("openm2-launchgen-{}", std::process::id()));
        let w = wizard();
        let files = generate(&w, &dir).unwrap();
        assert_eq!(files.len(), 4);
        // GBK 回读一致
        let ini_bytes = std::fs::read(dir.join("Config.ini")).unwrap();
        let (cow, _, had_errors) = encoding_rs::GBK.decode(&ini_bytes);
        assert!(!had_errors);
        assert_eq!(cow, render_config_ini(&w));
        // list.txt ≥1KB 且 listsrv 可加载（验收：原列表格式可加载）
        let list_bytes = std::fs::read(dir.join("list.txt")).unwrap();
        assert!(list_bytes.len() >= 1024);
        let (list, _) = openm2_listsrv::load_list_file(&dir.join("list.txt")).unwrap();
        assert_eq!(list.entries.len(), 1);
        assert_eq!(list.entries[0].name, "OpenM2Test");
        assert_eq!(list.entries[0].port, 7000);
        assert_eq!(list.entries[0].micro_port, 7008);
        // serverinfo.txt 可被 update 解析
        let si = std::fs::read(dir.join("serverinfo.txt")).unwrap();
        let (si_text, _, _) = encoding_rs::GBK.decode(&si);
        let lines = openm2_update::parse_serverinfo(&si_text).unwrap();
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].endpoint(), "127.0.0.1:7008");
        // 校验失败不产出
        let mut bad = wizard();
        bad.s1.port = 0;
        let dir2 = dir.join("never");
        assert!(generate(&bad, &dir2).is_err());
        assert!(!dir2.exists());
        std::fs::remove_dir_all(&dir).ok();
    }
}
