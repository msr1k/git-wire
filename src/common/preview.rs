use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use cause::{cause, Cause};
use serde::Serialize;

use super::{ErrorType, Parsed};

#[derive(Serialize)]
pub struct Action {
    pub action: &'static str,
    pub path: PathBuf,
}

#[derive(Serialize)]
pub struct Preview {
    pub name: Option<String>,
    pub src: String,
    pub dst: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diff: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actions: Option<Vec<Action>>,
}

pub type Reports = Arc<Mutex<Vec<Preview>>>;

impl Preview {
    pub fn new(parsed: &Parsed) -> Self {
        Self {
            name: parsed.name.clone(),
            src: parsed.src.clone(),
            dst: parsed.dst.clone(),
            diff: None,
            actions: None,
        }
    }

    pub fn print(&self) {
        super::output::text(format_args!(
            "{} -> {}{}",
            self.src,
            self.dst,
            self.name
                .as_ref()
                .map(|n| format!(" ({n})"))
                .unwrap_or_default()
        ));
        if let Some(diff) = &self.diff {
            super::output::text(format_args!("{diff}"));
        }
        if let Some(actions) = &self.actions {
            for action in actions {
                super::output::text(format_args!(
                    "  {} {}",
                    action.action,
                    action.path.display()
                ));
            }
        }
    }
}

pub fn io_error(error: std::io::Error) -> Cause<ErrorType> {
    cause!(ErrorType::PreviewError).src(error)
}

/// A sorted traversal that does not follow symbolic links.
pub fn children(path: &Path) -> Result<Vec<PathBuf>, Cause<ErrorType>> {
    let mut paths = std::fs::read_dir(path)
        .map_err(io_error)?
        .map(|entry| entry.map(|e| e.path()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(io_error)?;
    paths.sort();
    Ok(paths)
}

pub fn metadata(path: &Path) -> Result<Option<std::fs::Metadata>, Cause<ErrorType>> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) => Ok(Some(meta)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(io_error(e)),
    }
}

/// Git supplies unified text diffs and binary-file notices without new dependencies.
/// Temporary before/after trees give stable labels and handle missing paths/types.
pub fn unified_diff_excluding(
    source: &Path,
    destination: &Path,
    patterns: &[String],
) -> Result<String, Cause<ErrorType>> {
    let exclusions = super::exclude::Exclusions::new(patterns)?;
    let relative = if source.is_file() {
        Path::new(source.file_name().unwrap())
    } else {
        Path::new("")
    };
    if exclusions.matches(relative) {
        return Ok(String::new());
    }
    let temp = temp_dir::TempDir::new().map_err(io_error)?;
    let before = temp.path().join("before");
    let after = temp.path().join("after");
    std::fs::create_dir(&before).map_err(io_error)?;
    std::fs::create_dir(&after).map_err(io_error)?;
    for (input, output) in [(source, after), (destination, before)] {
        if metadata(input)?.is_some() {
            if let Some(tree) = super::tree::Tree::read(input, relative, &exclusions)? {
                tree.snapshot(&output.join("target"))?;
            }
        }
    }
    let output = std::process::Command::new("git")
        .current_dir(temp.path())
        .args([
            "-c",
            "core.quotePath=true",
            "diff",
            "--no-index",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--no-prefix",
            "--no-renames",
            "--ignore-submodules=none",
            "--",
            "before",
            "after",
        ])
        .output()
        .map_err(io_error)?;
    match output.status.code() {
        Some(0 | 1) => Ok(String::from_utf8_lossy(&output.stdout).into_owned()),
        _ => Err(cause!(ErrorType::PreviewError).msg(format!(
            "git diff failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ))),
    }
}
