//! release-gate：发布前 GitHub Actions 全绿机械门禁。
//!
//! 规则：指定提交（默认 HEAD）在 `CI` workflow 下必须存在已完成的 push/dispatch run，
//! 且 run conclusion=success，且 `ubuntu-latest`、`macos-latest`、`windows-latest`、
//! `security-audit` 四个必需 job 均存在且 conclusion=success（其余 job 允许 skipped，
//! 但不得 failure/cancelled）。支持 `--wait` 轮询与 `--from-json` 离线复核。

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

/// 默认必需的发布门禁 job（与 .github/workflows/ci.yml 中 job `name` 一致）。
pub const REQUIRED_JOBS: [&str; 4] = [
    "ubuntu-latest",
    "macos-latest",
    "windows-latest",
    "security-audit",
];

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct WorkflowRun {
    pub id: u64,
    pub head_sha: String,
    pub status: String,
    pub conclusion: Option<String>,
    #[serde(default)]
    pub event: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct JobInfo {
    pub name: String,
    pub status: String,
    pub conclusion: Option<String>,
}

/// 离线门禁输入包（也是 `--from-json` 的文件格式）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GateBundle {
    pub runs: Vec<WorkflowRun>,
    /// key 为 run.id 的十进制字符串，value 为该 run 的全部 jobs。
    pub jobs: BTreeMap<String, Vec<JobInfo>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GateStatus {
    /// 所有必需检查全绿，可发布。
    Green(String),
    /// CI 仍在排队/执行或结果尚未完整上报（`--wait` 可继续等待）。
    Pending(String),
    /// CI 已失败、被取消或缺少必需 job 成功结果，禁止发布。
    Blocked(String),
}

/// 纯函数判定：从给定提交的全部 workflow runs 中挑选候选 run 并核验 jobs。
pub fn evaluate(bundle: &GateBundle, sha: &str) -> GateStatus {
    // 只接受非 schedule 事件（定时任务不是发布验证），按 id 取最新一次。
    let mut candidates: Vec<&WorkflowRun> = bundle
        .runs
        .iter()
        .filter(|r| {
            r.head_sha.eq_ignore_ascii_case(sha) && !matches!(r.event.as_deref(), Some("schedule"))
        })
        .collect();
    if candidates.is_empty() {
        return GateStatus::Pending(format!(
            "提交 {sha} 尚无 CI workflow 运行记录（可能刚推送，Actions 尚未建 run）"
        ));
    }
    candidates.sort_by_key(|r| std::cmp::Reverse(r.id));

    // 若最新 run 仍在运行，优先报告它（避免旧的成功 run 掩盖新推送触发的未完成 run）。
    // 若最新 run 已被 concurrency 取消且存在更早/其它非取消 run，则依次找可用 run。
    let mut last_pending: Option<String> = None;
    for run in candidates {
        let short = &run.head_sha[..run.head_sha.len().min(12)];
        if run.status != "completed" {
            last_pending = Some(format!(
                "run {} 状态为 {}（提交 {short}），CI 尚未完成",
                run.id, run.status
            ));
            continue;
        }
        let conclusion = run.conclusion.as_deref().unwrap_or("");
        if conclusion == "cancelled" {
            // 被新推送取代而取消的 run 不作为发布依据，继续检查其它已完成 run。
            continue;
        }
        if conclusion != "success" {
            let mut reasons = vec![format!("run {} conclusion={conclusion}", run.id)];
            if let Some(jobs) = bundle.jobs.get(&run.id.to_string()) {
                for j in jobs {
                    if !matches!(
                        j.conclusion.as_deref(),
                        None | Some("success") | Some("skipped")
                    ) {
                        reasons.push(format!(
                            "job {}={}",
                            j.name,
                            j.conclusion.as_deref().unwrap_or("null")
                        ));
                    }
                }
            }
            return GateStatus::Blocked(format!(
                "提交 {short} 的 CI 未通过：{}",
                reasons.join("；")
            ));
        }

        let jobs = match bundle.jobs.get(&run.id.to_string()) {
            Some(j) => j,
            None => {
                last_pending = Some(format!("run {} 的 jobs 列表尚未拉取/生成", run.id));
                continue;
            }
        };
        let mut missing_or_pending = Vec::new();
        let mut hard_failed = Vec::new();
        for req in REQUIRED_JOBS {
            match jobs.iter().find(|j| j.name == req) {
                Some(j)
                    if j.status == "completed" && j.conclusion.as_deref() == Some("success") => {}
                Some(j) if j.status == "completed" => {
                    hard_failed.push(format!(
                        "{req}(conclusion={})",
                        j.conclusion.as_deref().unwrap_or("null")
                    ));
                }
                Some(j) => missing_or_pending.push(format!("{req}(status={})", j.status)),
                None => missing_or_pending.push(format!("{req}(缺失)")),
            }
        }
        if !hard_failed.is_empty() {
            return GateStatus::Blocked(format!(
                "run {} 必需 job 未成功：{}",
                run.id,
                hard_failed.join(", ")
            ));
        }
        if !missing_or_pending.is_empty() {
            last_pending = Some(format!(
                "run {} conclusion=success 但必需 job 尚未全部确认 success：{}",
                run.id,
                missing_or_pending.join(", ")
            ));
            continue;
        }
        // 额外防御：不允许其它已执行 job 出现非 success/skipped 结论。
        let bad_other: Vec<String> = jobs
            .iter()
            .filter(|j| !matches!(j.conclusion.as_deref(), Some("success") | Some("skipped")))
            .map(|j| format!("{}={:?}", j.name, j.conclusion))
            .collect();
        if !bad_other.is_empty() {
            return GateStatus::Blocked(format!(
                "run {} 存在非绿 job：{}",
                run.id,
                bad_other.join(", ")
            ));
        }
        return GateStatus::Green(format!(
            "CI 全绿：run {}（提交 {short}） conclusion=success，必需 jobs {:?} 全部 success",
            run.id, REQUIRED_JOBS
        ));
    }

    if let Some(msg) = last_pending {
        GateStatus::Pending(msg)
    } else {
        GateStatus::Blocked(format!(
            "提交 {sha} 的所有 CI run 均已被取消（cancelled），无有效全绿结果；请推送或手动触发新 CI"
        ))
    }
}

fn fetch_json(url: &str, token: Option<&str>) -> Result<serde_json::Value, String> {
    let mut cmd = Command::new("curl");
    cmd.args([
        "-sS",
        "-f",
        "--connect-timeout",
        "20",
        "--max-time",
        "60",
        "-H",
        "Accept: application/vnd.github+json",
        "-H",
        "X-GitHub-Api-Version: 2022-11-28",
        "-H",
        "User-Agent: openm2-xtask-release-gate",
    ]);
    if let Some(t) = token.filter(|t| !t.trim().is_empty()) {
        cmd.arg("-H").arg(format!("Authorization: Bearer {t}"));
    }
    let out = cmd
        .arg(url)
        .output()
        .map_err(|e| format!("启动 curl 失败（需要 curl 访问 GitHub API）: {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let body = String::from_utf8_lossy(&out.stdout);
        return Err(format!(
            "GitHub API 请求失败（HTTP 非 2xx，url={url}）：{}{}",
            stderr.trim(),
            if body.is_empty() {
                String::new()
            } else {
                format!(" {body}")
            }
        ));
    }
    serde_json::from_slice(&out.stdout)
        .map_err(|e| format!("解析 GitHub API JSON 失败（url={url}）: {e}"))
}

fn fetch_bundle(
    repo: &str,
    workflow: &str,
    sha: &str,
    token: Option<&str>,
) -> Result<GateBundle, String> {
    let wf = if workflow.chars().all(|c| c.is_ascii_digit()) {
        workflow.to_string()
    } else if workflow.ends_with(".yml") || workflow.ends_with(".yaml") {
        urlencode(workflow)
    } else {
        let list_url =
            format!("https://api.github.com/repos/{repo}/actions/workflows?per_page=100");
        let list_val = fetch_json(&list_url, token)?;
        let arr = list_val
            .get("workflows")
            .and_then(|v| v.as_array())
            .ok_or("GitHub 响应缺少 workflows 列表")?;
        let found = arr.iter().find(|w| {
            w.get("name").and_then(|n| n.as_str()) == Some(workflow)
                || w.get("path")
                    .and_then(|p| p.as_str())
                    .map(|p| p.ends_with(&format!("/{workflow}")))
                    == Some(true)
        });
        match found.and_then(|w| w.get("id")).and_then(|id| id.as_u64()) {
            Some(id) => id.to_string(),
            None => {
                return Err(format!(
                    "仓库 {repo} 中找不到名为 `{workflow}` 的 Actions workflow"
                ));
            }
        }
    };
    let runs_url = format!(
        "https://api.github.com/repos/{repo}/actions/workflows/{wf}/runs?head_sha={sha}&per_page=20"
    );
    let runs_val = fetch_json(&runs_url, token)?;
    let mut runs: Vec<WorkflowRun> = serde_json::from_value(
        runs_val
            .get("workflow_runs")
            .cloned()
            .ok_or("GitHub 响应缺少 workflow_runs 字段")?,
    )
    .map_err(|e| format!("解析 workflow_runs 失败: {e}"))?;
    // 优先只保留非 schedule 的最新候选，减少 jobs 请求数。
    runs.sort_by_key(|r| std::cmp::Reverse(r.id));
    let mut jobs = BTreeMap::new();
    for r in runs.iter().take(5) {
        let jobs_url = format!(
            "https://api.github.com/repos/{repo}/actions/runs/{}/jobs?per_page=100",
            r.id
        );
        let jobs_val = fetch_json(&jobs_url, token)?;
        let list: Vec<JobInfo> = serde_json::from_value(
            jobs_val
                .get("jobs")
                .cloned()
                .ok_or("GitHub 响应缺少 jobs 字段")?,
        )
        .map_err(|e| format!("解析 jobs 失败: {e}"))?;
        jobs.insert(r.id.to_string(), list);
    }
    Ok(GateBundle { runs, jobs })
}

fn urlencode(s: &str) -> String {
    let mut out = String::new();
    for b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(*b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn parse_repo_from_remote(url: &str) -> Option<String> {
    let u = url.trim().trim_end_matches(".git").trim_end_matches('/');
    if let Some(rest) = u.strip_prefix("git@github.com:") {
        return Some(rest.to_string());
    }
    if let Some(idx) = u.find("github.com/") {
        return Some(u[idx + "github.com/".len()..].to_string());
    }
    None
}

fn resolve_repo(root: &Path, explicit: Option<String>) -> Result<String, String> {
    if let Some(r) = explicit {
        return Ok(r);
    }
    if let Some(r) = std::env::var("GITHUB_REPOSITORY")
        .ok()
        .filter(|r| !r.is_empty())
    {
        return Ok(r);
    }
    let out = Command::new("git")
        .args(["remote", "get-url", "origin"])
        .current_dir(root)
        .output()
        .map_err(|e| format!("执行 git remote get-url origin 失败: {e}"))?;
    if !out.status.success() {
        return Err("无法从 git origin 推断仓库，请传 --repo <owner/repo>".into());
    }
    let url = String::from_utf8_lossy(&out.stdout);
    parse_repo_from_remote(&url)
        .ok_or_else(|| format!("无法从 origin URL `{url}` 解析 GitHub owner/repo"))
}

fn resolve_sha(root: &Path, reference: &str) -> Result<String, String> {
    let out = Command::new("git")
        .args(["rev-parse", "--verify", &format!("{reference}^{{commit}}")])
        .current_dir(root)
        .output()
        .map_err(|e| format!("执行 git rev-parse 失败: {e}"))?;
    if !out.status.success() {
        return Err(format!("无法解析 git 引用 `{reference}` 为提交 SHA"));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

struct Options {
    repo: Option<String>,
    workflow: String,
    reference: String,
    wait: bool,
    interval_secs: u64,
    timeout_secs: u64,
    from_json: Option<PathBuf>,
}

fn parse_opts(args: &[String]) -> Result<Options, String> {
    let mut o = Options {
        repo: None,
        workflow: "CI".to_string(),
        reference: "HEAD".to_string(),
        wait: false,
        interval_secs: 30,
        timeout_secs: 7200,
        from_json: None,
    };
    let mut i = 0;
    while i < args.len() {
        let next_val = |i: &mut usize, flag: &str| -> Result<String, String> {
            *i += 1;
            args.get(*i)
                .cloned()
                .ok_or_else(|| format!("{flag} 缺少参数"))
        };
        match args[i].as_str() {
            "--repo" => o.repo = Some(next_val(&mut i, "--repo")?),
            "--workflow" => o.workflow = next_val(&mut i, "--workflow")?,
            "--ref" | "--sha" => o.reference = next_val(&mut i, "--ref/--sha")?,
            "--wait" => o.wait = true,
            "--interval" => {
                let v = next_val(&mut i, "--interval")?;
                o.interval_secs = v
                    .parse::<u64>()
                    .map_err(|_| format!("--interval 非法: {v}"))?;
            }
            "--timeout" => {
                let v = next_val(&mut i, "--timeout")?;
                o.timeout_secs = v
                    .parse::<u64>()
                    .map_err(|_| format!("--timeout 非法: {v}"))?;
            }
            "--from-json" => o.from_json = Some(PathBuf::from(next_val(&mut i, "--from-json")?)),
            other => return Err(format!("release-gate 未知参数: {other}")),
        }
        i += 1;
    }
    Ok(o)
}

/// 核心门禁入口（供 `xtask release-gate` 与 `release-pack --require-ci` 复用）。
fn resolve_github_token() -> Option<String> {
    for var in ["GITHUB_TOKEN", "GH_TOKEN"] {
        if let Some(t) = std::env::var(var).ok().filter(|t| !t.trim().is_empty()) {
            return Some(t);
        }
    }
    // 未设置环境变量时回退到 git 凭据管理器，避免长时间 --wait 轮询耗尽匿名 IP 限额（60 次/小时）。
    let mut child = Command::new("git")
        .args(["credential", "fill"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    if let Some(mut stdin) = child.stdin.take() {
        use std::io::Write;
        let _ = stdin.write_all(b"protocol=https\nhost=github.com\n\n");
    }
    let out = child.wait_with_output().ok()?;
    if !out.status.success() {
        return None;
    }
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        if let Some(p) = line
            .strip_prefix("password=")
            .filter(|p| !p.trim().is_empty())
        {
            return Some(p.trim().to_string());
        }
    }
    None
}

pub fn check(root: &Path, args: &[String]) -> Result<(), String> {
    let o = parse_opts(args)?;
    let repo = resolve_repo(root, o.repo)?;
    let token = resolve_github_token();

    if let Some(path) = &o.from_json {
        let bytes = std::fs::read(path)
            .map_err(|e| format!("读取 --from-json {} 失败: {e}", path.display()))?;
        let bundle: GateBundle =
            serde_json::from_slice(&bytes).map_err(|e| format!("解析 --from-json 失败: {e}"))?;
        let sha = resolve_sha(root, &o.reference).unwrap_or_else(|_| o.reference.clone());
        return match evaluate(&bundle, &sha) {
            GateStatus::Green(msg) => {
                println!("release-gate: {msg}");
                Ok(())
            }
            GateStatus::Pending(msg) => Err(format!("release-gate 未通过（CI 未完成）: {msg}")),
            GateStatus::Blocked(msg) => Err(format!("release-gate 拒绝发布: {msg}")),
        };
    }

    let sha = resolve_sha(root, &o.reference)?;
    println!(
        "release-gate: 检查 {repo} 提交 {sha} 的 `{}` workflow（必需 jobs: {}）",
        o.workflow,
        REQUIRED_JOBS.join(", ")
    );
    let deadline = Instant::now() + Duration::from_secs(o.timeout_secs);
    loop {
        let status = match fetch_bundle(&repo, &o.workflow, &sha, token.as_deref()) {
            Ok(bundle) => evaluate(&bundle, &sha),
            Err(e) => {
                if !o.wait {
                    return Err(e);
                }
                GateStatus::Pending(format!("查询 GitHub API 暂时失败（稍后重试）: {e}"))
            }
        };
        match status {
            GateStatus::Green(msg) => {
                println!("release-gate: OK — {msg}");
                return Ok(());
            }
            GateStatus::Blocked(msg) => {
                return Err(format!("release-gate 拒绝发布: {msg}"));
            }
            GateStatus::Pending(msg) => {
                if !o.wait {
                    return Err(format!(
                        "release-gate 拒绝发布（可加 --wait 等待 CI 完成）: {msg}"
                    ));
                }
                if Instant::now() >= deadline {
                    return Err(format!(
                        "release-gate 等待超时（{} 秒）：{msg}",
                        o.timeout_secs
                    ));
                }
                println!("release-gate: 等待中 — {msg}");
                let remain = deadline.saturating_duration_since(Instant::now()).as_secs();
                std::thread::sleep(Duration::from_secs(o.interval_secs.min(remain).max(1)));
            }
        }
    }
}

pub fn run(root: &Path, args: &[String]) -> Result<(), String> {
    check(root, args)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bundle_with(
        jobs: Vec<(&str, &str, Option<&str>)>,
        run_status: &str,
        conclusion: Option<&str>,
    ) -> GateBundle {
        GateBundle {
            runs: vec![WorkflowRun {
                id: 100,
                head_sha: "abc123".into(),
                status: run_status.into(),
                conclusion: conclusion.map(str::to_string),
                event: Some("push".into()),
            }],
            jobs: BTreeMap::from([(
                "100".to_string(),
                jobs.into_iter()
                    .map(|(name, status, c)| JobInfo {
                        name: name.into(),
                        status: status.into(),
                        conclusion: c.map(str::to_string),
                    })
                    .collect(),
            )]),
        }
    }

    fn green_jobs() -> Vec<(&'static str, &'static str, Option<&'static str>)> {
        vec![
            ("ubuntu-latest", "completed", Some("success")),
            ("macos-latest", "completed", Some("success")),
            ("windows-latest", "completed", Some("success")),
            ("security-audit", "completed", Some("success")),
            ("nightly-fuzz", "completed", Some("skipped")),
        ]
    }

    #[test]
    fn all_required_green_passes() {
        let b = bundle_with(green_jobs(), "completed", Some("success"));
        assert!(matches!(evaluate(&b, "abc123"), GateStatus::Green(_)));
    }

    #[test]
    fn failure_or_cancelled_job_blocks_even_when_others_green() {
        let mut jobs = green_jobs();
        jobs[2] = ("windows-latest", "completed", Some("failure"));
        let b = bundle_with(jobs, "completed", Some("failure"));
        assert!(matches!(evaluate(&b, "abc123"), GateStatus::Blocked(_)));

        let mut jobs2 = green_jobs();
        jobs2[0] = ("ubuntu-latest", "completed", Some("cancelled"));
        let b2 = bundle_with(jobs2, "completed", Some("success"));
        assert!(matches!(evaluate(&b2, "abc123"), GateStatus::Blocked(_)));
    }

    #[test]
    fn missing_security_audit_blocks() {
        let jobs: Vec<_> = green_jobs()
            .into_iter()
            .filter(|(n, _, _)| *n != "security-audit")
            .collect();
        let b = bundle_with(jobs, "completed", Some("success"));
        assert!(matches!(evaluate(&b, "abc123"), GateStatus::Pending(_)));
    }

    #[test]
    fn in_progress_is_pending_not_green() {
        let b = bundle_with(green_jobs(), "in_progress", None);
        assert!(matches!(evaluate(&b, "abc123"), GateStatus::Pending(_)));
        assert!(matches!(evaluate(&b, "deadbeef"), GateStatus::Pending(_)));
    }

    #[test]
    fn cancelled_latest_run_does_not_mask_earlier_success() {
        let mut b = bundle_with(green_jobs(), "completed", Some("success"));
        b.runs.push(WorkflowRun {
            id: 101,
            head_sha: "abc123".into(),
            status: "completed".into(),
            conclusion: Some("cancelled".into()),
            event: Some("push".into()),
        });
        assert!(matches!(evaluate(&b, "abc123"), GateStatus::Green(_)));
    }

    #[test]
    fn schedule_run_ignored_and_remote_parsing() {
        let mut b = bundle_with(green_jobs(), "completed", Some("success"));
        b.runs[0].event = Some("schedule".into());
        assert!(matches!(evaluate(&b, "abc123"), GateStatus::Pending(_)));
        assert_eq!(
            parse_repo_from_remote("https://github.com/chydroid/openM2.git"),
            Some("chydroid/openM2".into())
        );
        assert_eq!(
            parse_repo_from_remote("git@github.com:chydroid/openM2.git"),
            Some("chydroid/openM2".into())
        );
    }
}
