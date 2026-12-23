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


struct SyncOperation {}

impl Operation for SyncOperation {
    fn kind(&self) -> &'static str {
        "sync"
    }

    fn operate(
        &self,
        prefix: &str,
        parsed: &Parsed,
        rootdir: &String,
        tempdir: &TempDir,
    ) -> Result<bool, Cause<ErrorType>> {
        move_from_temp(
            prefix,
            parsed,
            rootdir,
            tempdir.path(),
        ).map(|_| true)
    }
}


pub fn sync(target: Target, mode: common::sequence::Mode) -> Result<bool, Cause<ErrorType>> {
    common::output::text(format_args!("git-wire sync started\n"));
    let operation = Arc::new(SyncOperation {});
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
        };

        let root_str = root.path().to_str().unwrap();
        move_from_temp("", &parsed, root_str, temp.path()).unwrap();

        let copied = fs::read_to_string(root.path().join("dst/hello.txt")).unwrap();
        assert_eq!(copied, "hello");
    }
}
