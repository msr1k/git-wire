use std::process::Command;
use std::path::Path;

use cause::Cause;
use cause::cause;

use super::ErrorType::{self, *};
use super::{ConfigSelection, ConfigSource, Parsed};

const DOT_GIT_WIRE: &str = ".gitwire";
const DOT_GIT_WIRE_LOCAL: &str = ".gitwire_local";

pub struct Configuration {
    pub root: String,
    pub file: String,
    pub original: Vec<u8>,
    pub items: Vec<Parsed>,
    pub selected: Vec<usize>,
}

pub fn load(selection: &ConfigSelection) -> Result<Configuration, Cause<ErrorType>> {
    let (root, file) = config_path(&selection.source)?;
    let original = std::fs::read(&file)
        .map_err(|e| cause!(DotGitWireFileOpenError, format!("Could not read {file}")).src(e))?;
    let items: Vec<Parsed> = serde_json::from_slice(&original)
        .map_err(|e| cause!(DotGitWireFileParseError, format!("Could not parse {file}")).src(e))?;
    validate_entries(&items)?;
    for name in &selection.names {
        if !items.iter().any(|item| item.name.as_ref() == Some(name)) {
            return Err(cause!(NoItemToOperateError, format!("No entry named '{name}'")));
        }
    }
    let selected = items.iter().enumerate()
        .filter(|(_, item)| selection.names.is_empty()
            || item.name.as_ref().is_some_and(|name| selection.names.contains(name)))
        .map(|(index, _)| index).collect();
    Ok(Configuration { root, file, original, items, selected })
}

fn config_path(source: &ConfigSource) -> Result<(String, String), Cause<ErrorType>> {
    match source {
        ConfigSource::Repository => get_dotgitwire_file_path(),
        ConfigSource::Local => local_file_path(),
        ConfigSource::File(path) => {
            let file = if path.is_absolute() { path.clone() } else {
                std::env::current_dir().map_err(|_| cause!(CurrentDirRetrieveError))?.join(path)
            };
            let root = file.parent().unwrap_or(Path::new("/"));
            let root = root.to_str().ok_or_else(|| cause!(CurrentDirConvertError))?.to_owned();
            let file = file.into_os_string().into_string().map_err(|_| cause!(CurrentDirConvertError))?;
            Ok((root, file))
        }
    }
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
