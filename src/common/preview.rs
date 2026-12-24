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

/// Copy comparison inputs into a temporary tree, keeping symlinks as links.
pub(crate) fn snapshot(from: &Path, to: &Path, exclusions: &super::exclude::Exclusions, relative: &Path) -> Result<(), Cause<ErrorType>> {
    if exclusions.matches(relative) { return Ok(()); }
    let Some(meta) = metadata(from)? else {
        return Ok(());
    };
    if meta.is_dir() {
        std::fs::create_dir_all(to).map_err(io_error)?;
        for child in children(from)? {
            snapshot(&child, &to.join(child.file_name().unwrap()), exclusions, &relative.join(child.file_name().unwrap()))?;
        }
    } else if meta.file_type().is_symlink() {
        let target = std::fs::read_link(from).map_err(io_error)?;
        #[cfg(unix)]
        std::os::unix::fs::symlink(target, to).map_err(io_error)?;
        #[cfg(windows)]
        if from.is_dir() {
            std::os::windows::fs::symlink_dir(target, to).map_err(io_error)?;
        } else {
            std::os::windows::fs::symlink_file(target, to).map_err(io_error)?;
        }
    } else if meta.is_file() {
        std::fs::copy(from, to).map_err(io_error)?;
    } else {
        return Err(cause!(ErrorType::PreviewError)
            .msg(format!("Unsupported file type: {}", from.display())));
    }
    Ok(())
}

/// Git supplies unified text diffs and binary-file notices without new dependencies.
/// Temporary before/after trees give stable labels and handle missing paths/types.
pub fn unified_diff_excluding(source: &Path, destination: &Path, patterns: &[String]) -> Result<String, Cause<ErrorType>> {
    let exclusions = super::exclude::Exclusions::new(patterns)?;
    let relative = if source.is_file() { Path::new(source.file_name().unwrap()) } else { Path::new("") };
    if exclusions.matches(relative) { return Ok(String::new()); }
    let temp = temp_dir::TempDir::new().map_err(io_error)?;
    let before = temp.path().join("before");
    let after = temp.path().join("after");
    std::fs::create_dir(&before).map_err(io_error)?;
    std::fs::create_dir(&after).map_err(io_error)?;
    // The single-file check compares bytes through symlinks.
    let single_file = source.is_file();
    for (input, output) in [(source, after), (destination, before)] {
        let target = output.join("target");
        if single_file && input.is_file() {
            std::fs::copy(input, target).map_err(io_error)?;
        } else {
            snapshot(input, &target, &exclusions, relative)?;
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
