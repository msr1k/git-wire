use std::process::Command;
use std::fs::File;
use std::path::Path;
use std::io::BufReader;

use cause::Cause;
use cause::cause;

use super::ErrorType::{self, *};
use super::Parsed;

const DOT_GIT_WIRE: &str = ".gitwire";
const DOT_GIT_WIRE_LOCAL: &str = ".gitwire_local";

pub fn parse_gitwire() -> Result<(String, Vec<Parsed>), Cause<ErrorType>> {
    let (root, file) = get_dotgitwire_file_path()?;
    Ok((root, parse_dotgitwire_file(file)?))
}

pub fn parse_gitwire_local() -> Result<(String, Vec<Parsed>), Cause<ErrorType>> {
    let (root, file) = local_file_path()?;
    Ok((root, parse_dotgitwire_file(file)?))
}

pub fn config_path(local: bool) -> Result<(String, String), Cause<ErrorType>> {
    if local { local_file_path() } else { get_dotgitwire_file_path() }
}

fn local_file_path() -> Result<(String, String), Cause<ErrorType>> {
    let cwd = std::env::current_dir()
        .or_else(|_| Err(cause!(CurrentDirRetrieveError)))?;
    let root = cwd.into_os_string()
        .into_string()
        .or_else(|_| Err(cause!(CurrentDirConvertError)))?;
    let file = format!("{}/{}", root, DOT_GIT_WIRE_LOCAL);
    if !Path::new(&file).exists() {
        return Err(cause!(DotGitWireFileOpenError, "There is no .gitwire_local file in this directory"));
    }
    Ok((root, file))
}

fn get_dotgitwire_file_path() -> Result<(String, String), Cause<ErrorType>> {
    let out = Command::new("git")
        .args([ "rev-parse", "--show-toplevel" ])
        .output()
        .or_else(|e| Err(cause!(RepositoryRootPathCommandError).src(e)))?
        .stdout;

    let root = remove_line_ending(
        String::from_utf8(out)
        .or_else(|e| Err(cause!(RepositoryRootPathParseError).src(e)))?
    );
    let root = String::from(root);

    let file = format!("{}/{}", root, DOT_GIT_WIRE);
    if !Path::new(&file).exists() {
        return Err(cause!(DotGitWireFileOpenError, "There is no .gitwire file in this repository"));
    }
    Ok((root, file))
}

fn parse_dotgitwire_file(file: String) -> Result<Vec<Parsed>, Cause<ErrorType>> {
    let f = File::open(file)
        .or_else(|e| Err(cause!(DotGitWireFileOpenError, "no .gitwire file read permission").src(e)))?;
    let reader = BufReader::new(f);
    let parsed: Vec<Parsed> = serde_json::from_reader(reader)
        .or_else(|e| Err(cause!(DotGitWireFileParseError, ".gitwire file format is wrong").src(e)))?;

    validate_entries(&parsed)?;
    Ok(parsed)
}

pub fn validate_entries(parsed: &[Parsed]) -> Result<(), Cause<ErrorType>> {
    if parsed.iter().any(|item| !check_parsed_item_soundness(item)) {
        Err(cause!(DotGitWireFileSoundnessError, ".gitwire file's `src` and `dst` must be non-empty paths within the repository and must not include '.', '..', '.git', or path prefixes."))?
    }

    let deduplicated_count = parsed.iter()
        .filter_map(|p| p.name.as_ref().map(|name| name.as_str()))
        .collect::<std::collections::HashSet<&str>>().iter()
        .count();
    if parsed.iter().filter(|p| p.name.is_some()).count() != deduplicated_count {
        Err(cause!(DotGitWireFileNameNotUniqueError, ".gitwire file's `name`s must be differ each other."))?
    }

    for item in parsed {
        super::exclude::Exclusions::new(&item.exclude)?;
    }
    Ok(())
}

fn remove_line_ending(string: String) -> String {
    string
        .strip_suffix("\r\n")
        .or(string.strip_suffix("\n"))
        .unwrap_or(string.as_ref())
        .into()
}

use std::path::Component;
use std::ffi::OsStr;

fn check_parsed_item_soundness(parsed: &Parsed) -> bool {
    let is_ok = |e: &Component| -> bool {
        match e {
            Component::Prefix(_) => false,
            Component::RootDir => true,
            Component::Normal(name) => name.ne(&OsStr::new(".git")),
            Component::ParentDir => false,
            Component::CurDir => false
        }
    };
    let is_sound = |path_str: &str| -> bool {
        let mut has_normal = false;
        let all_ok = Path::new(path_str).components().all(|p| {
            if matches!(p, Component::Normal(_)) {
                has_normal = true;
            }
            is_ok(&p)
        });
        has_normal && all_ok
    };
    is_sound(&parsed.src) && is_sound(&parsed.dst)
}

#[cfg(test)]
pub(crate) mod parse_test;
