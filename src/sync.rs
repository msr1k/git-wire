use std::path::Path;
use std::sync::Arc;

use crate::common;
use cause::Cause;
use cause::cause;
use fs_extra;
use temp_dir::TempDir;

use crate::common::Target;
use crate::common::Parsed;
use crate::common::ErrorType;
use crate::common::ErrorType::*;
use crate::common::sequence::Operation;


struct SyncOperation {
    dry_run: bool,
    reports: common::preview::Reports,
}

impl Operation for SyncOperation {
    fn kind(&self) -> &'static str {
        if self.dry_run { "sync dry-run" } else { "sync" }
    }

    fn validate_targets(&self, targets: &[Parsed]) -> Result<(), Cause<ErrorType>> {
        if self.dry_run {
            let mut destinations = std::collections::BTreeSet::new();
            for target in targets {
                let path = common::join_repo_relative(Path::new(""), &target.dst);
                if !destinations.insert(path.clone()) {
                    return Err(cause!(PreviewError).msg(format!("Duplicate destination: {:?}", path)));
                }
            }
            for path in &destinations {
                for ancestor in path.ancestors().skip(1) {
                    if destinations.contains(ancestor) {
                        return Err(cause!(PreviewError).msg(format!(
                            "Overlapping destinations: {:?} and {:?}", ancestor, path
                        )));
                    }
                }
            }
        }
        Ok(())
    }

    fn operate(
        &self,
        prefix: &str,
        parsed: &Parsed,
        rootdir: &String,
        tempdir: &TempDir,
    ) -> Result<bool, Cause<ErrorType>> {
        if self.dry_run {
            let actions = preview_sync(parsed, rootdir, tempdir.path())?;
            let mut report = common::preview::Preview::new(parsed);
            report.actions = Some(actions);
            self.reports.lock().unwrap().push(report);
            return Ok(true);
        }
        move_from_temp(
            prefix,
            parsed,
            rootdir,
            tempdir.path(),
        ).map(|_| true)
    }
}


pub fn sync(target: Target, mode: common::sequence::Mode, dry_run: bool, reports: common::preview::Reports) -> Result<bool, Cause<ErrorType>> {
    common::output::text(format_args!("git-wire sync{} started\n", if dry_run { " dry-run" } else { "" }));
    let operation = Arc::new(SyncOperation { dry_run, reports });
    common::sequence::sequence(
        target,
        operation,
        mode,
    )?;
    Ok(true)
}

fn move_from_temp(
    prefix: &str,
    parsed: &Parsed,
    root: &str,
    temp: &Path,
) -> Result<(), Cause<ErrorType>> {
    common::output::text(format_args!("  - {prefix}copy from `src` to `dst`"));

    let from = common::join_repo_relative(temp, parsed.src.as_str());
    let to = common::join_repo_relative(Path::new(root), parsed.dst.as_str());

    if !parsed.exclude.is_empty() {
        let actions = preview_sync(parsed, root, temp)?;
        let empty = common::exclude::Exclusions::new(&[])?;
        for action in actions {
            match action.action {
                "remove" => {
                    let meta = std::fs::symlink_metadata(&action.path)
                        .map_err(common::preview::io_error)?;
                    if meta.is_dir() { std::fs::remove_dir(&action.path) }
                    else { std::fs::remove_file(&action.path) }.map_err(common::preview::io_error)?;
                }
                "create_directory" => std::fs::create_dir_all(&action.path).map_err(common::preview::io_error)?,
                "create_file" => {
                    let relative = action.path.strip_prefix(&to).unwrap();
                    let source = if relative.as_os_str().is_empty() { from.clone() } else { from.join(relative) };
                    common::preview::snapshot(&source, &action.path, &empty, Path::new(""))?;
                }
                _ => unreachable!(),
            }
        }
        return Ok(());
    }

    if from.is_file() {
        if to.is_dir() {
            return Err(cause!(MoveFromTempToDestError).msg(format!("Destination is a directory: {:?}", to)));
        }
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| cause!(MoveFromTempToDestError).src(e))?;
        }
        std::fs::copy(&from, &to)
            .map_err(|e| cause!(MoveFromTempToDestError).src(e))?;
        return Ok(());
    }

    if !from.is_dir() {
        return Err(cause!(MoveFromTempToDestError).msg(format!("Source is not a file or directory: {:?}", from)));
    }

    let mut opt = fs_extra::dir::CopyOptions::new();
    opt.overwrite = true;
    opt.copy_inside = true;

    fs_extra::remove_items(&[&to])
        .or_else(|e| {
            let cause = cause!(MoveFromTempToDestError).src(e)
                .msg(format!("Could not remove {:?}", to));
            Err(cause)
        })?;

    fs_extra::move_items(&[&from], &to, &opt)
        .or_else(|e| {
            let cause = cause!(MoveFromTempToDestError).src(e)
                .msg(format!("Could not copy from {:?} to {:?}", from, to));
            Err(cause)
        })?;
    Ok(())
}

fn preview_sync(parsed: &Parsed, root: &str, temp: &Path)
    -> Result<Vec<common::preview::Action>, Cause<ErrorType>>
{
    use common::preview::{Action, children, metadata};
    let from = common::join_repo_relative(temp, &parsed.src);
    let to = common::join_repo_relative(Path::new(root), &parsed.dst);
    let mut actions = Vec::new();
    if !parsed.exclude.is_empty() {
        let exclusions = common::exclude::Exclusions::new(&parsed.exclude)?;
        let plan = exclusions.sync_plan(&from, &to)?;
        if !plan.is_empty() { preview_parent_directories(&to, &mut actions)?; }
        actions.extend(plan);
        return Ok(actions);
    }

    if from.is_file() {
        if to.is_dir() {
            return Err(cause!(MoveFromTempToDestError).msg(format!("Destination is a directory: {:?}", to)));
        }
        preview_parent_directories(&to, &mut actions)?;
        actions.push(Action { action: if metadata(&to)?.is_some() { "overwrite" } else { "create_file" }, path: to });
        return Ok(actions);
    }
    if !from.is_dir() {
        return Err(cause!(MoveFromTempToDestError).msg(format!("Source is not a file or directory: {:?}", from)));
    }
    fn removals(path: &Path, actions: &mut Vec<Action>) -> Result<(), Cause<ErrorType>> {
        if let Some(meta) = metadata(path)? {
            if meta.is_dir() {
                for child in children(path)? { removals(&child, actions)?; }
            }
            actions.push(Action { action: "remove", path: path.into() });
        }
        Ok(())
    }
    preview_parent_directories(&to, &mut actions)?;
    removals(&to, &mut actions)?;
    // Use the same source traversal as move_items, including symlink handling.
    let mut content = fs_extra::dir::get_dir_content(&from)
        .map_err(|e| cause!(MoveFromTempToDestError).src(e))?;
    content.directories.sort();
    content.files.sort();
    for (action, paths) in [("create_directory", content.directories), ("create_file", content.files)] {
        for path in paths {
            let relative = Path::new(&path).strip_prefix(&from)
                .map_err(|e| cause!(MoveFromTempToDestError).src(e))?;
            let path = if relative.as_os_str().is_empty() { to.clone() } else { to.join(relative) };
            actions.push(Action { action, path });
        }
    }
    Ok(actions)
}

fn preview_parent_directories(to: &Path, actions: &mut Vec<common::preview::Action>)
    -> Result<(), Cause<ErrorType>>
{
    let mut missing = Vec::new();
    let mut parent = to.parent();
    while let Some(path) = parent {
        match std::fs::metadata(path) {
            Ok(meta) if meta.is_dir() => break,
            Ok(_) => return Err(cause!(MoveFromTempToDestError)
                .msg(format!("Parent is not a directory: {:?}", path))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => missing.push(path.to_path_buf()),
            Err(e) => return Err(common::preview::io_error(e)),
        }
        parent = path.parent();
    }
    for path in missing.into_iter().rev() {
        actions.push(common::preview::Action { action: "create_directory", path });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn move_from_temp_treats_leading_slash_as_repo_relative() {
        let temp = TempDir::with_prefix("git-wire-sync-temp-").unwrap();
        let root = TempDir::with_prefix("git-wire-sync-root-").unwrap();

        let src_dir = temp.path().join("src");
        fs::create_dir_all(&src_dir).unwrap();
        fs::write(src_dir.join("hello.txt"), "hello").unwrap();

        let parsed = Parsed {
            name: None,
            dsc: None,
            url: "https://example.com/repo".to_string(),
            rev: "main".to_string(),
            src: "/src".to_string(),
            dst: "/dst".to_string(),
            mtd: None,
            track: None,
            exclude: Vec::new(),
        };

        let root_str = root.path().to_str().unwrap();
        move_from_temp("", &parsed, root_str, temp.path()).unwrap();

        let copied = fs::read_to_string(root.path().join("dst/hello.txt")).unwrap();
        assert_eq!(copied, "hello");
    }
}
