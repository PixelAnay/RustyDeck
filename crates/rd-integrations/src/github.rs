//! GitHub (M10.4) through the `gh` CLI: review requests, own pull requests and CI runs.
//!
//! No token is handled here: `gh` keeps its own login. Every call is a fixed argument list started
//! without a shell, with a timeout and an output cap. Repository names come from the config and are
//! validated before they reach an argument list. The integration is read-only.

use std::future::Future;
use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::IntegrationError;

pub const TOPIC_STATE: &str = "github.state";
/// `gh` talks to the GitHub API: do not poll faster than this.
pub const MIN_INTERVAL: Duration = Duration::from_secs(60);

const GH_TIMEOUT: Duration = Duration::from_secs(20);
const GH_OUTPUT_CAP: usize = 512 * 1024;
const MAX_REPOS: usize = 10;
const PR_FIELDS: &str = "number,title,url,repository,author,updatedAt,isDraft";
const RUN_FIELDS: &str = "status,conclusion,name,headBranch,url,event,createdAt,workflowName";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GithubConfig {
    pub enabled: bool,
    /// Path to `gh`. Empty means `gh` from `PATH`.
    pub gh_path: String,
    /// `owner/name` repositories whose latest CI run is shown.
    pub repos: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PrItem {
    pub repo: String,
    pub number: u64,
    pub title: String,
    pub author: String,
    pub url: String,
    pub draft: bool,
    pub updated: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CiState {
    Running,
    Passing,
    Failing,
    Cancelled,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CiItem {
    pub repo: String,
    pub workflow: String,
    pub branch: String,
    pub state: CiState,
    pub url: String,
    pub created: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct GithubTopic {
    pub ok: bool,
    pub error: Option<String>,
    pub review_requests: Vec<PrItem>,
    pub my_prs: Vec<PrItem>,
    pub ci: Vec<CiItem>,
}

/// Output of one `gh` run.
#[derive(Debug, Clone)]
pub struct GhOutput {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

/// Starts `gh`. The default implementation uses the shared subprocess runner; tests use a fake.
pub trait GhRunner: Send + Sync {
    fn run(
        &self,
        args: &[String],
    ) -> impl Future<Output = Result<GhOutput, IntegrationError>> + Send;
}

/// `gh` through `rd_adb::run_adb_exe` (timeout, output cap, no shell, UTF-8).
#[derive(Debug, Clone)]
pub struct SystemGh {
    program: PathBuf,
}

impl SystemGh {
    #[must_use]
    pub fn new(cfg: &GithubConfig) -> Self {
        let program = if cfg.gh_path.trim().is_empty() {
            PathBuf::from("gh")
        } else {
            PathBuf::from(cfg.gh_path.trim())
        };
        Self { program }
    }
}

impl GhRunner for SystemGh {
    async fn run(&self, args: &[String]) -> Result<GhOutput, IntegrationError> {
        let out = rd_adb::run_adb_exe(&self.program, args, GH_TIMEOUT, GH_OUTPUT_CAP)
            .await
            .map_err(|e| match e {
                rd_adb::AdbError::Timeout(_) => IntegrationError::Timeout("gh"),
                rd_adb::AdbError::Spawn(_) => {
                    IntegrationError::NotConfigured("gh CLI (install it and run `gh auth login`)")
                }
                other => IntegrationError::Failed(other.to_string()),
            })?;
        if out.truncated {
            return Err(IntegrationError::TooLarge(GH_OUTPUT_CAP));
        }
        Ok(GhOutput {
            code: out.code,
            stdout: out.stdout,
            stderr: out.stderr,
        })
    }
}

/// `owner/name` with the characters GitHub allows, never starting with `-`.
#[must_use]
pub fn valid_repo(r: &str) -> bool {
    let Some((owner, name)) = r.split_once('/') else {
        return false;
    };
    let ok = |s: &str| {
        !s.is_empty()
            && s.len() <= 100
            && !s.starts_with(['-', '.'])
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    };
    ok(owner) && ok(name)
}

impl GithubConfig {
    pub fn validate(&self) -> Result<(), IntegrationError> {
        if self.repos.len() > MAX_REPOS {
            return Err(IntegrationError::Config(format!(
                "at most {MAX_REPOS} repositories"
            )));
        }
        match self.repos.iter().find(|r| !valid_repo(r)) {
            Some(bad) => Err(IntegrationError::Config(format!(
                "bad repository name: {bad}"
            ))),
            None => Ok(()),
        }
    }
}

fn str_of<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// Parse `gh search prs --json ...` output.
pub fn parse_prs(json: &str) -> Result<Vec<PrItem>, IntegrationError> {
    let v: Value =
        serde_json::from_str(json).map_err(|e| IntegrationError::Parse(format!("gh prs: {e}")))?;
    let arr = v
        .as_array()
        .ok_or_else(|| IntegrationError::Parse("gh prs: not a list".into()))?;
    Ok(arr
        .iter()
        .map(|p| PrItem {
            repo: str_of(&p["repository"], "nameWithOwner").to_owned(),
            number: p["number"].as_u64().unwrap_or(0),
            title: str_of(p, "title").to_owned(),
            author: str_of(&p["author"], "login").to_owned(),
            url: str_of(p, "url").to_owned(),
            draft: p["isDraft"].as_bool().unwrap_or(false),
            updated: str_of(p, "updatedAt").to_owned(),
        })
        .collect())
}

fn ci_state(status: &str, conclusion: &str) -> CiState {
    match (status, conclusion) {
        ("completed", "success") => CiState::Passing,
        ("completed", "failure" | "timed_out" | "startup_failure" | "action_required") => {
            CiState::Failing
        }
        ("completed", "cancelled" | "skipped") => CiState::Cancelled,
        ("queued" | "in_progress" | "waiting" | "requested" | "pending", _) => CiState::Running,
        _ => CiState::Unknown,
    }
}

/// Parse `gh run list --json ...` output for `repo`. Returns the newest run of each workflow.
pub fn parse_runs(repo: &str, json: &str) -> Result<Vec<CiItem>, IntegrationError> {
    let v: Value =
        serde_json::from_str(json).map_err(|e| IntegrationError::Parse(format!("gh runs: {e}")))?;
    let arr = v
        .as_array()
        .ok_or_else(|| IntegrationError::Parse("gh runs: not a list".into()))?;
    let mut out: Vec<CiItem> = Vec::new();
    for r in arr {
        let workflow = if str_of(r, "workflowName").is_empty() {
            str_of(r, "name")
        } else {
            str_of(r, "workflowName")
        };
        // `gh run list` is newest first: the first run seen per workflow and branch is the latest.
        if out
            .iter()
            .any(|c| c.workflow == workflow && c.branch == str_of(r, "headBranch"))
        {
            continue;
        }
        out.push(CiItem {
            repo: repo.to_owned(),
            workflow: workflow.to_owned(),
            branch: str_of(r, "headBranch").to_owned(),
            state: ci_state(str_of(r, "status"), str_of(r, "conclusion")),
            url: str_of(r, "url").to_owned(),
            created: str_of(r, "createdAt").to_owned(),
        });
    }
    Ok(out)
}

pub struct GithubClient<R: GhRunner> {
    cfg: GithubConfig,
    runner: R,
}

impl GithubClient<SystemGh> {
    pub fn system(cfg: GithubConfig) -> Result<Self, IntegrationError> {
        let runner = SystemGh::new(&cfg);
        Self::new(cfg, runner)
    }
}

impl<R: GhRunner> GithubClient<R> {
    pub fn new(cfg: GithubConfig, runner: R) -> Result<Self, IntegrationError> {
        cfg.validate()?;
        Ok(Self { cfg, runner })
    }

    async fn gh(&self, args: &[&str]) -> Result<String, IntegrationError> {
        let args: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
        let out = self.runner.run(&args).await?;
        match out.code {
            Some(0) => Ok(out.stdout),
            _ if out.stderr.contains("gh auth login") || out.stderr.contains("authentication") => {
                Err(IntegrationError::Auth(
                    "gh is not logged in: run `gh auth login`".into(),
                ))
            }
            code => {
                let first = out.stderr.lines().next().unwrap_or("gh failed");
                Err(IntegrationError::Failed(format!(
                    "gh exited with {code:?}: {first}"
                )))
            }
        }
    }

    /// One poll. A failure of one part keeps the others (a bad repo name should not hide your reviews).
    pub async fn poll(&self) -> GithubTopic {
        let mut topic = GithubTopic {
            ok: true,
            ..GithubTopic::default()
        };
        let mut errors: Vec<String> = Vec::new();

        let reviews = self
            .gh(&[
                "search",
                "prs",
                "--review-requested=@me",
                "--state=open",
                "--limit=20",
                "--json",
                PR_FIELDS,
            ])
            .await
            .and_then(|s| parse_prs(&s));
        match reviews {
            Ok(v) => topic.review_requests = v,
            Err(e) => errors.push(e.to_string()),
        }
        let mine = self
            .gh(&[
                "search",
                "prs",
                "--author=@me",
                "--state=open",
                "--limit=20",
                "--json",
                PR_FIELDS,
            ])
            .await
            .and_then(|s| parse_prs(&s));
        match mine {
            Ok(v) => topic.my_prs = v,
            Err(e) => errors.push(e.to_string()),
        }
        for repo in &self.cfg.repos {
            let runs = self
                .gh(&[
                    "run",
                    "list",
                    "-R",
                    repo,
                    "--limit=15",
                    "--json",
                    RUN_FIELDS,
                ])
                .await
                .and_then(|s| parse_runs(repo, &s));
            match runs {
                Ok(v) => topic.ci.extend(v),
                Err(e) => errors.push(format!("{repo}: {e}")),
            }
        }
        if !errors.is_empty() {
            // `ok` means at least one part succeeded; `error` lists what failed.
            topic.ok = errors.len() < 2 + self.cfg.repos.len();
            topic.error = Some(errors.join("; "));
        }
        topic
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    const PRS: &str = r#"[{"number":42,"title":"Fix the thing","url":"https://github.com/o/r/pull/42",
        "repository":{"name":"r","nameWithOwner":"o/r"},"author":{"login":"ann"},
        "updatedAt":"2026-01-02T03:04:05Z","isDraft":true}]"#;
    const RUNS: &str = r#"[
        {"status":"in_progress","conclusion":"","name":"CI","workflowName":"CI","headBranch":"main","url":"u1","createdAt":"t3"},
        {"status":"completed","conclusion":"failure","name":"CI","workflowName":"CI","headBranch":"main","url":"u2","createdAt":"t2"},
        {"status":"completed","conclusion":"success","name":"Docs","workflowName":"Docs","headBranch":"main","url":"u3","createdAt":"t1"},
        {"status":"completed","conclusion":"success","name":"CI","workflowName":"CI","headBranch":"dev","url":"u4","createdAt":"t0"}]"#;

    struct Fake {
        calls: Mutex<Vec<Vec<String>>>,
        fail_runs: bool,
    }

    #[allow(clippy::unused_async_trait_impl)]
    impl GhRunner for Fake {
        async fn run(&self, args: &[String]) -> Result<GhOutput, IntegrationError> {
            self.calls.lock().unwrap().push(args.to_vec());
            let (code, stdout, stderr) = match (args[0].as_str(), self.fail_runs) {
                ("search", _) => (0, PRS, ""),
                ("run", false) => (0, RUNS, ""),
                _ => (1, "", "HTTP 404: Not Found"),
            };
            Ok(GhOutput {
                code: Some(code),
                stdout: stdout.into(),
                stderr: stderr.into(),
            })
        }
    }

    #[test]
    fn parses_prs() {
        let p = parse_prs(PRS).unwrap();
        assert_eq!(p[0].repo, "o/r");
        assert_eq!(p[0].number, 42);
        assert_eq!(p[0].author, "ann");
        assert!(p[0].draft);
        assert!(parse_prs("{}").is_err());
        assert!(parse_prs("nope").is_err());
    }

    #[test]
    fn keeps_latest_run_per_workflow_and_branch() {
        let r = parse_runs("o/r", RUNS).unwrap();
        assert_eq!(r.len(), 3);
        assert_eq!(
            (r[0].workflow.as_str(), r[0].state),
            ("CI", CiState::Running)
        );
        assert_eq!(
            (r[1].workflow.as_str(), r[1].state),
            ("Docs", CiState::Passing)
        );
        assert_eq!(
            (r[2].branch.as_str(), r[2].state),
            ("dev", CiState::Passing)
        );
    }

    #[test]
    fn ci_state_table() {
        assert_eq!(ci_state("completed", "timed_out"), CiState::Failing);
        assert_eq!(ci_state("completed", "cancelled"), CiState::Cancelled);
        assert_eq!(ci_state("queued", ""), CiState::Running);
        assert_eq!(ci_state("weird", ""), CiState::Unknown);
    }

    #[test]
    fn repo_validation() {
        assert!(valid_repo("PixelAnay/RustyDeck"));
        assert!(valid_repo("a/b.c-d_e"));
        for bad in [
            "", "a", "a/", "/b", "-x/y", "a/--flag", "a/b/c", "a/b c", "a/b;rm", ".a/b", "a/b\n",
        ] {
            assert!(!valid_repo(bad), "{bad:?}");
        }
        let cfg = GithubConfig {
            repos: vec!["--help/x".into()],
            ..GithubConfig::default()
        };
        assert!(GithubClient::new(
            cfg,
            Fake {
                calls: Mutex::default(),
                fail_runs: false
            }
        )
        .is_err());
    }

    #[tokio::test]
    async fn poll_builds_the_topic_with_fixed_arguments() {
        let cfg = GithubConfig {
            enabled: true,
            repos: vec!["o/r".into()],
            ..GithubConfig::default()
        };
        let c = GithubClient::new(
            cfg,
            Fake {
                calls: Mutex::default(),
                fail_runs: false,
            },
        )
        .unwrap();
        let t = c.poll().await;
        assert!(t.ok);
        assert_eq!(t.error, None);
        assert_eq!(t.review_requests.len(), 1);
        assert_eq!(t.my_prs.len(), 1);
        assert_eq!(t.ci.len(), 3);
        let calls = c.runner.calls.lock().unwrap();
        assert_eq!(calls.len(), 3);
        assert!(calls[0].contains(&"--review-requested=@me".to_owned()));
        assert_eq!(&calls[2][..4], ["run", "list", "-R", "o/r"]);
    }

    #[tokio::test]
    async fn one_failing_repo_keeps_the_rest() {
        let cfg = GithubConfig {
            repos: vec!["o/r".into()],
            ..GithubConfig::default()
        };
        let c = GithubClient::new(
            cfg,
            Fake {
                calls: Mutex::default(),
                fail_runs: true,
            },
        )
        .unwrap();
        let t = c.poll().await;
        assert!(t.ok);
        assert_eq!(t.my_prs.len(), 1);
        assert_eq!(t.ci, Vec::new());
        assert!(t.error.unwrap().contains("o/r"));
    }
}
