use super::{Result, repository};
use serde_json::Value;
use std::{collections::BTreeMap, env, fs::OpenOptions, io::Write, process::Command};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Product {
    Desktop,
    Plugin,
    Extension,
}

impl std::str::FromStr for Product {
    type Err = &'static str;

    fn from_str(value: &str) -> std::result::Result<Self, Self::Err> {
        match value {
            "desktop" => Ok(Self::Desktop),
            "plugin" => Ok(Self::Plugin),
            "extension" => Ok(Self::Extension),
            _ => Err("Expected desktop, plugin or extension"),
        }
    }
}

// The Actions jobs API prefixes each reusable job with the caller's display name.
impl Product {
    pub(super) const ALL: [Self; 3] = [Self::Desktop, Self::Plugin, Self::Extension];

    pub(super) fn jobs(self) -> &'static [&'static str] {
        match self {
            Self::Desktop => &[
                "Desktop / Desktop checks",
                "Desktop / Headless checks (x64)",
                "Desktop / Headless checks (arm64)",
                "Desktop / Windows E2E (x64)",
                "Desktop / Windows E2E (arm64)",
            ],
            Self::Plugin => &["Plugin / Plugin checks", "Plugin / Plugin API"],
            Self::Extension => &[
                "Extension / Web Sync checks",
                "Extension packages / Packages (ubuntu-latest)",
                "Extension packages / Packages (windows-latest)",
                "Extension packages / Compare packages",
            ],
        }
    }
}

// Only the trusted candidate job can declare a shared interface unchanged.
// A missing step, a partial rerun or an unknown outcome cannot grant an exemption.
fn linked(candidate: &Value, name: &str) -> Result<bool> {
    let mut steps = candidate["steps"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|s| s["name"] == name);
    let step = steps
        .next()
        .ok_or_else(|| format!("Missing Verify step {name}"))?;
    if steps.next().is_some() || step["status"] != "completed" {
        return Err(format!("Ambiguous or incomplete Verify step {name}").into());
    }
    match step["conclusion"].as_str() {
        Some("success") => Ok(true),
        Some("skipped") => Ok(false),
        _ => Err(format!("Invalid Verify step result for {name}").into()),
    }
}

fn check_jobs(jobs: &[Value], product: Product, conclusion: &str) -> Result<()> {
    let mut results = BTreeMap::new();
    for job in jobs {
        let name = job["name"].as_str().ok_or("Missing Verify job name")?;
        if results.insert(name, job).is_some() {
            return Err(format!("Duplicate Verify job {name}").into());
        }
    }

    let require = |name: &str| -> Result<&Value> {
        let job = results
            .get(name)
            .copied()
            .ok_or_else(|| format!("Missing Verify job {name}"))?;
        if job["conclusion"] != "success" {
            return Err(format!("Required Verify job did not pass: {name}").into());
        }
        Ok(job)
    };
    require("Repo checks")?;
    let candidate = require("Verify commit")?;
    let plugin = linked(candidate, "Require desktop and plugin compatibility")?;
    let extension = linked(candidate, "Require desktop and extension compatibility")?;
    let required = |other: Product| {
        (plugin && extension)
            || product == other
            || match (product, other) {
                (Product::Desktop, Product::Plugin) | (Product::Plugin, Product::Desktop) => plugin,
                (Product::Desktop, Product::Extension) | (Product::Extension, Product::Desktop) => {
                    extension
                }
                _ => false,
            }
    };
    for scope in Product::ALL.into_iter().filter(|&p| required(p)) {
        for name in scope.jobs() {
            require(name)?;
        }
    }

    // A mixed push can fail in a different product. Require a concrete explanation
    // for a red run and never ignore failures from unknown or common jobs.
    let mut unrelated_failure = false;
    for (name, job) in results {
        match job["conclusion"].as_str() {
            Some("success" | "skipped") => {}
            Some("failure" | "timed_out")
                if Product::ALL
                    .into_iter()
                    .any(|p| !required(p) && p.jobs().contains(&name)) =>
            {
                unrelated_failure = true
            }
            _ => return Err(format!("Unexpected Verify result for {name}").into()),
        }
    }
    if (conclusion == "failure") != unrelated_failure {
        return Err("Verify conclusion differs from its jobs".into());
    }
    Ok(())
}

fn query(path: &str) -> Result<Value> {
    let out = Command::new("gh").args(["api", path]).output()?;
    if !out.status.success() {
        return Err(format!("GitHub API failed for {path}: {}", out.status).into());
    }
    Ok(serde_json::from_slice(&out.stdout)?)
}

pub(super) fn verified(
    repo: &str,
    commit: &str,
    product: Product,
    mut api: impl FnMut(&str) -> Result<Value>,
) -> Result<String> {
    repository(repo)?;
    if commit.len() != 40
        || !commit
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err("A full release commit SHA is required".into());
    }
    let base = format!("repos/{repo}/actions");
    let runs = api(&format!(
        "{base}/workflows/verify.yml/runs?branch=main&event=push&head_sha={commit}&per_page=1"
    ))?;
    let run = runs["workflow_runs"]
        .as_array()
        .and_then(|r| r.first())
        .ok_or("Missing main push Verify run")?;
    let conclusion = run["conclusion"]
        .as_str()
        .ok_or("Missing Verify conclusion")?;
    if run["path"] != ".github/workflows/verify.yml"
        || run["event"] != "push"
        || run["head_branch"] != "main"
        || run["repository"]["full_name"] != repo
        || run["head_repository"]["full_name"] != repo
        || run["head_sha"] != commit
        || run["status"] != "completed"
        || !matches!(conclusion, "success" | "failure")
    {
        return Err(
            "Expected a completed main push Verify run for the exact commit and repository".into(),
        );
    }
    let id = run["id"]
        .as_u64()
        .filter(|n| *n > 0)
        .ok_or("Invalid Verify run ID")?;
    let attempt = run["run_attempt"]
        .as_u64()
        .filter(|n| *n > 0)
        .ok_or("Invalid Verify run attempt")?;
    let response = api(&format!(
        "{base}/runs/{id}/attempts/{attempt}/jobs?per_page=100"
    ))?;
    let jobs = response["jobs"].as_array().ok_or("Missing Verify jobs")?;
    if response["total_count"].as_u64() != Some(jobs.len() as u64)
        || jobs
            .iter()
            .any(|j| j["run_id"] != id || j["head_sha"] != commit || j["status"] != "completed")
    {
        return Err("Incomplete or mismatched Verify jobs".into());
    }
    check_jobs(jobs, product, conclusion)?;
    Ok(format!(
        "https://github.com/{repo}/actions/runs/{id}/attempts/{attempt}"
    ))
}

pub(super) fn verify(repo: &str, commit: &str, product: Product) -> Result<()> {
    let link = verified(repo, commit, product, query)?;
    let summary = format!("Verified {product:?} release commit {commit} on main: {link}\n");
    print!("{summary}");
    if let Some(path) = env::var_os("GITHUB_STEP_SUMMARY") {
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?
            .write_all(summary.as_bytes())?;
    }
    Ok(())
}
