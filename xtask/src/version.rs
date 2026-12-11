//! Single-source versioning.
//!
//! The workspace version (`[workspace.package] version` in the root
//! `Cargo.toml`) is the one source of truth. Every other place that has to
//! repeat it is listed in [`mirrors`] and kept in step by `version set`;
//! `version check` (run in CI) fails when any of them drifts.

use anyhow::{Context, Result, bail};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::common::run_checked;

const CHANGELOG: &str = "CHANGELOG.md";

pub fn print_help() {
    println!(
        "version commands:\n  cargo xtask version check [--tag vX.Y.Z]   verify every version mirror (and the tag)\n  cargo xtask version set X.Y.Z             bump everything and roll CHANGELOG [Unreleased]\n  cargo xtask version notes [X.Y.Z]         print the CHANGELOG section (release notes)\n  cargo xtask version show                  print the workspace version\n"
    );
}

pub fn run(root: &Path, task: &str, args: Vec<String>) -> Result<()> {
    match task {
        "show" => {
            println!("{}", workspace_version(root)?);
            Ok(())
        }
        "check" => {
            let tag = match args.as_slice() {
                [] => None,
                [flag, tag] if flag == "--tag" => Some(tag.as_str()),
                _ => bail!("usage: cargo xtask version check [--tag vX.Y.Z]"),
            };
            check(root, tag)
        }
        "set" => {
            let [new] = args.as_slice() else {
                bail!("usage: cargo xtask version set X.Y.Z");
            };
            set(root, new)
        }
        "notes" => {
            let version = match args.as_slice() {
                [] => workspace_version(root)?,
                [v] => v.trim_start_matches('v').to_string(),
                _ => bail!("usage: cargo xtask version notes [X.Y.Z]"),
            };
            let changelog = read(&root.join(CHANGELOG))?;
            let notes = changelog_section(&changelog, &version)
                .with_context(|| format!("{CHANGELOG} has no `## [{version}]` section"))?;
            println!("{notes}");
            Ok(())
        }
        _ => {
            print_help();
            bail!("unknown version command: {task}")
        }
    }
}

/// A file that repeats the workspace version.
struct Mirror {
    path: &'static str,
    /// Text before the version on the line that carries it.
    prefix: &'static str,
    /// Text right after the version.
    suffix: &'static str,
    /// Only lines containing this marker are considered.
    marker: &'static str,
    /// Browser manifests only accept `1.2.3` (no pre-release part).
    numeric_only: bool,
    /// Only the first matching line carries the version (package header).
    first_only: bool,
}

fn mirrors() -> Vec<Mirror> {
    vec![
        Mirror {
            path: "crates/python/Cargo.toml",
            prefix: "version = \"",
            suffix: "\"",
            marker: "version = \"",
            numeric_only: false,
            first_only: true,
        },
        Mirror {
            path: "extensions/browser/manifest.json",
            prefix: "\"version\": \"",
            suffix: "\"",
            marker: "\"version\": \"",
            numeric_only: true,
            first_only: true,
        },
        // Internal dependency pins in [workspace.dependencies]; crates.io
        // needs a version next to every `path`.
        Mirror {
            path: "Cargo.toml",
            prefix: "version = \"",
            suffix: "\", path = \"crates/",
            marker: "path = \"crates/",
            numeric_only: false,
            first_only: false,
        },
    ]
}

fn read(path: &Path) -> Result<String> {
    fs::read_to_string(path).with_context(|| format!("failed to read {}", path.display()))
}

fn workspace_version(root: &Path) -> Result<String> {
    let text = read(&root.join("Cargo.toml"))?;
    let mut in_section = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_section = t == "[workspace.package]";
            continue;
        }
        if in_section && let Some(rest) = t.strip_prefix("version = \"") {
            return Ok(rest.trim_end_matches('"').to_string());
        }
    }
    bail!("no `version` in [workspace.package] of Cargo.toml")
}

/// `MAJOR.MINOR.PATCH` with an optional `-pre.release` part (no build metadata).
fn validate_semver(v: &str) -> Result<()> {
    let (core, pre) = match v.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (v, None),
    };
    let parts: Vec<&str> = core.split('.').collect();
    let numeric = |s: &str| {
        !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) && (s == "0" || !s.starts_with('0'))
    };
    if parts.len() != 3 || !parts.iter().all(|p| numeric(p)) {
        bail!("`{v}` is not a SemVer version (expected MAJOR.MINOR.PATCH[-pre])");
    }
    if let Some(pre) = pre
        && (pre.is_empty()
            || !pre
                .split('.')
                .all(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric())))
    {
        bail!("`{v}` has an invalid pre-release part");
    }
    Ok(())
}

fn numeric_core(v: &str) -> &str {
    v.split_once('-').map_or(v, |(core, _)| core)
}

/// Every version a mirror currently holds: (line number, version).
fn mirror_versions(text: &str, m: &Mirror) -> Vec<(usize, String)> {
    text.lines()
        .enumerate()
        .filter(|(_, l)| l.contains(m.marker))
        .filter_map(|(i, l)| {
            let start = l.find(m.prefix)? + m.prefix.len();
            let len = l[start..].find(m.suffix)?;
            Some((i + 1, l[start..start + len].to_string()))
        })
        .take(if m.first_only { 1 } else { usize::MAX })
        .collect()
}

fn check(root: &Path, tag: Option<&str>) -> Result<()> {
    let version = workspace_version(root)?;
    validate_semver(&version)?;
    let mut errors = Vec::new();

    for m in mirrors() {
        let text = read(&root.join(m.path))?;
        let expected = if m.numeric_only {
            numeric_core(&version)
        } else {
            &version
        };
        let found = mirror_versions(&text, &m);
        if found.is_empty() {
            errors.push(format!("{}: no version found", m.path));
        }
        for (line, v) in found {
            if v != expected {
                errors.push(format!("{}:{line}: {v} (expected {expected})", m.path));
            }
        }
    }

    // Lock files must already carry the new version of every local package
    // (CI builds with --locked).
    for lock in ["Cargo.lock", "crates/python/Cargo.lock", "fuzz/Cargo.lock"] {
        let text = read(&root.join(lock))?;
        for (name, v) in local_lock_packages(&text) {
            if v != version {
                errors.push(format!("{lock}: {name} {v} (expected {version}); run `cargo xtask version set {version}`"));
            }
        }
    }

    let changelog = read(&root.join(CHANGELOG))?;
    if !changelog.contains("## [Unreleased]") {
        errors.push(format!("{CHANGELOG}: missing `## [Unreleased]` section"));
    }

    if let Some(tag) = tag {
        if tag != format!("v{version}") {
            errors.push(format!(
                "tag {tag} does not match workspace version v{version}"
            ));
        }
        if changelog_section(&changelog, &version).is_none() {
            errors.push(format!(
                "{CHANGELOG}: no `## [{version}]` section for the release"
            ));
        }
    }

    if errors.is_empty() {
        println!("version {version}: all mirrors in sync");
        Ok(())
    } else {
        for e in &errors {
            eprintln!("error: {e}");
        }
        bail!("{} version mismatch(es)", errors.len())
    }
}

/// `tefas*` packages without a `source` (= local path packages) in a lock file.
fn local_lock_packages(lock: &str) -> Vec<(String, String)> {
    lock.split("[[package]]")
        .skip(1)
        .filter(|block| !block.contains("\nsource = "))
        .filter_map(|block| {
            let field = |key: &str| {
                block
                    .lines()
                    .find_map(|l| l.strip_prefix(key))
                    .map(|v| v.trim_matches('"').to_string())
            };
            let name = field("name = ")?;
            let version = field("version = ")?;
            (name.starts_with("tefas")).then_some((name, version))
        })
        // fuzz crate has its own 0.0.0 version and is never published.
        .filter(|(name, _)| name != "tefas-fuzz")
        .collect()
}

fn set(root: &Path, new: &str) -> Result<()> {
    let new = new.trim_start_matches('v');
    validate_semver(new)?;
    let old = workspace_version(root)?;

    replace_workspace_version(root, &old, new)?;
    for m in mirrors() {
        let path = root.join(m.path);
        let text = read(&path)?;
        let value = if m.numeric_only {
            numeric_core(new)
        } else {
            new
        };
        let mut done_first = false;
        let mut out = String::with_capacity(text.len());
        for line in text.split_inclusive('\n') {
            if line.contains(m.marker)
                && !(m.first_only && done_first)
                && let Some(start) = line.find(m.prefix).map(|i| i + m.prefix.len())
                && let Some(len) = line[start..].find(m.suffix)
            {
                out.push_str(&line[..start]);
                out.push_str(value);
                out.push_str(&line[start + len..]);
                done_first = true;
            } else {
                out.push_str(line);
            }
        }
        fs::write(&path, out).with_context(|| format!("failed to write {}", path.display()))?;
    }

    roll_changelog(root, new)?;

    // Refresh the lock files so `--locked` builds keep working.
    for manifest in ["Cargo.toml", "crates/python/Cargo.toml", "fuzz/Cargo.toml"] {
        let mut cmd = Command::new("cargo");
        cmd.current_dir(root)
            .args(["update", "--workspace", "--offline", "--manifest-path"])
            .arg(PathBuf::from(manifest));
        run_checked(&mut cmd, &format!("cargo update --workspace ({manifest})"))?;
    }

    check(root, None)?;
    println!(
        "version {old} -> {new}. Next: review CHANGELOG.md, commit, merge to main, then tag v{new}."
    );
    Ok(())
}

fn replace_workspace_version(root: &Path, old: &str, new: &str) -> Result<()> {
    let path = root.join("Cargo.toml");
    let text = read(&path)?;
    let mut in_section = false;
    let mut replaced = false;
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let t = line.trim();
        if t.starts_with('[') {
            in_section = t == "[workspace.package]";
        }
        if in_section && !replaced && t == format!("version = \"{old}\"") {
            out.push_str(&line.replace(old, new));
            replaced = true;
        } else {
            out.push_str(line);
        }
    }
    if !replaced {
        bail!("could not find the workspace version line in Cargo.toml");
    }
    fs::write(&path, out).context("failed to write Cargo.toml")
}

/// Turn `## [Unreleased]` into a dated `## [new]` section and open a new,
/// empty `[Unreleased]` above it. A no-op if `[new]` already exists.
fn roll_changelog(root: &Path, new: &str) -> Result<()> {
    let path = root.join(CHANGELOG);
    let text = read(&path)?;
    if text.contains(&format!("## [{new}]")) {
        return Ok(());
    }
    let heading = "## [Unreleased]";
    if !text.contains(heading) {
        bail!("{CHANGELOG} has no `{heading}` section");
    }
    let rolled = text.replacen(
        heading,
        &format!("{heading}\n\n## [{new}] - {}", today()?),
        1,
    );
    fs::write(&path, rolled).context("failed to write CHANGELOG.md")
}

fn today() -> Result<String> {
    let secs = i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_secs(),
    )?;
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    Ok(format!("{year:04}-{month:02}-{day:02}"))
}

/// Body of `## [version]` up to the next `## ` heading.
fn changelog_section(changelog: &str, version: &str) -> Option<String> {
    let heading = format!("## [{version}]");
    let start = changelog.lines().position(|l| l.starts_with(&heading))?;
    let body: Vec<&str> = changelog
        .lines()
        .skip(start + 1)
        .take_while(|l| !l.starts_with("## "))
        .collect();
    let body = body.join("\n");
    let body = body.trim();
    (!body.is_empty()).then(|| body.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_validation() {
        for ok in ["0.2.0", "1.10.3", "0.3.0-rc.1", "2.0.0-alpha"] {
            validate_semver(ok).unwrap();
        }
        for bad in [
            "0.2",
            "v0.2.0",
            "01.2.3",
            "1.2.3-",
            "1.2.3+build",
            "1.2.3-rc..1",
        ] {
            assert!(validate_semver(bad).is_err(), "{bad} should be rejected");
        }
    }

    #[test]
    fn section_extraction() {
        let cl = "# C\n\n## [Unreleased]\n\n## [0.2.0] - 2026-12-06\n\n### Added\n\n- x\n\n## [0.1.0] - 2026-05-09\n\n- y\n";
        assert_eq!(changelog_section(cl, "0.2.0").unwrap(), "### Added\n\n- x");
        assert_eq!(changelog_section(cl, "0.1.0").unwrap(), "- y");
        assert!(changelog_section(cl, "Unreleased").is_none());
        assert!(changelog_section(cl, "9.9.9").is_none());
    }

    #[test]
    fn lock_local_packages() {
        let lock = "[[package]]\nname = \"tefas\"\nversion = \"0.2.0\"\n\n[[package]]\nname = \"tefas-x\"\nversion = \"1.0.0\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n\n[[package]]\nname = \"tefas-fuzz\"\nversion = \"0.0.0\"\n";
        assert_eq!(
            local_lock_packages(lock),
            vec![("tefas".to_string(), "0.2.0".to_string())]
        );
    }

    #[test]
    fn date_format() {
        let d = today().unwrap();
        assert_eq!(d.len(), 10);
        assert_eq!(&d[4..5], "-");
    }
}
