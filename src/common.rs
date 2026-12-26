use std::path::{Component, Path, PathBuf};

use serde::{Serialize, Deserialize};

#[derive(Debug)]
pub enum ErrorType {
    RepositoryRootPathCommandError,
    RepositoryRootPathParseError,
    CurrentDirRetrieveError,
    CurrentDirConvertError,
    DotGitWireFileOpenError,
    DotGitWireFileParseError,
    DotGitWireFileSoundnessError,
    DotGitWireFileNameNotUniqueError,
    TempDirCreationError,
    GitCloneCommandError,
    GitCloneCommandExitStatusError,
    GitCheckoutCommandError,
    GitCheckoutCommandExitStatusError,
    GitFetchCommandError,
    GitFetchCommandExitStatusError,
    MoveFromTempToDestError,
    NoItemToOperateError,
    PreviewError,
    GitLsRemoteCommandError,
    GitLsRemoteCommandExitStatusError,
    GitLsRemoteCommandStdoutDecodeError,
    GitLsRemoteCommandStdoutRegexError,
}

#[derive(Serialize, Deserialize, Debug, Clone, clap::ValueEnum)]
#[value(rename_all = "snake_case")]
pub enum Method {
    #[serde(rename = "shallow")]
    Shallow,

    #[serde(rename = "shallow_no_sparse")]
    ShallowNoSparse,

    #[serde(rename = "partial")]
    Partial,
}


#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Parsed {
    pub name: Option<String>,
    pub dsc: Option<String>,
    pub url: String,
    pub rev: String,
    pub src: String,
    pub dst: String,
    pub mtd: Option<Method>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exclude: Vec<String>,
}

#[derive(Clone)]
pub enum ConfigSource {
    Repository,
    Local,
    File(PathBuf),
}

#[derive(Clone)]
pub struct ConfigSelection {
    pub source: ConfigSource,
    pub names: Vec<String>,
}

pub enum Target {
    Configured(ConfigSelection),
    Direct(Parsed),
}

/// Joins `path` onto `base`, treating leading root slashes (e.g. `/src/common`)
/// as relative to `base` rather than replacing `base`.
pub fn join_repo_relative(base: &Path, path: &str) -> PathBuf {
    let mut result = base.to_path_buf();
    for component in Path::new(path).components() {
        if !matches!(component, Component::RootDir) {
            result.push(component);
        }
    }
    result
}

pub mod parse;
pub mod fetch;
pub mod sequence;
pub mod output;
pub mod preview;
pub mod exclude;
pub mod tree;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn join_repo_relative_treats_leading_slashes_as_base_relative() {
        let base = Path::new("/tmp/repo");
        assert_eq!(join_repo_relative(base, "src/common"), PathBuf::from("/tmp/repo/src/common"));
        assert_eq!(join_repo_relative(base, "/src/common"), PathBuf::from("/tmp/repo/src/common"));
        assert_eq!(join_repo_relative(base, "///src/common"), PathBuf::from("/tmp/repo/src/common"));
    }
}
