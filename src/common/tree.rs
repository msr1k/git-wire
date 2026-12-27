use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use cause::{cause, Cause};

use super::{exclude::Exclusions, preview, ErrorType};

/// Included source paths. Links are resolved as content, not copied as links.
/// Directory ancestry is tracked separately from logical paths used by globs.
pub enum Tree {
    File(PathBuf),
    BrokenLink { source: PathBuf, target: PathBuf },
    Directory(BTreeMap<OsString, Tree>),
}

impl Tree {
    pub fn read(
        source: &Path,
        relative: &Path,
        exclusions: &Exclusions,
    ) -> Result<Option<Self>, Cause<ErrorType>> {
        Self::read_inner(source, relative, exclusions, &mut BTreeSet::new())
    }

    fn read_inner(
        source: &Path,
        relative: &Path,
        exclusions: &Exclusions,
        ancestors: &mut BTreeSet<PathBuf>,
    ) -> Result<Option<Self>, Cause<ErrorType>> {
        if exclusions.matches(relative) {
            return Ok(None);
        }
        let meta = match fs::metadata(source) {
            Ok(meta) => meta,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound && source.is_symlink() => {
                return Ok(Some(Self::BrokenLink {
                    source: source.into(),
                    target: fs::read_link(source).map_err(preview::io_error)?,
                }));
            }
            Err(error) => return Err(preview::io_error(error)),
        };
        if meta.is_file() {
            return Ok(Some(Self::File(source.into())));
        }
        if !meta.is_dir() {
            return Err(cause!(ErrorType::PreviewError)
                .msg(format!("Unsupported source type: {}", source.display())));
        }
        let canonical = fs::canonicalize(source).map_err(preview::io_error)?;
        if !ancestors.insert(canonical.clone()) {
            return Err(cause!(ErrorType::PreviewError)
                .msg(format!("Directory link cycle: {}", source.display())));
        }
        let mut entries = BTreeMap::new();
        for child in preview::children(source)? {
            let name = child.file_name().unwrap();
            if let Some(tree) =
                Self::read_inner(&child, &relative.join(name), exclusions, ancestors)?
            {
                entries.insert(name.to_os_string(), tree);
            }
        }
        ancestors.remove(&canonical);
        Ok(Some(Self::Directory(entries)))
    }

    pub fn files(&self) -> BTreeMap<PathBuf, &Path> {
        let mut files = BTreeMap::new();
        self.collect_files(Path::new(""), &mut files);
        files
    }

    fn collect_files<'a>(&'a self, relative: &Path, files: &mut BTreeMap<PathBuf, &'a Path>) {
        match self {
            Self::File(source) | Self::BrokenLink { source, .. } => {
                files.insert(relative.into(), source);
            }
            Self::Directory(entries) => {
                for (name, entry) in entries {
                    entry.collect_files(&relative.join(name), files);
                }
            }
        }
    }

    pub fn same_file_contents(left: &Path, right: &Path) -> Result<bool, Cause<ErrorType>> {
        #[derive(PartialEq)]
        enum Content {
            Bytes(Vec<u8>),
            BrokenLink(PathBuf),
        }
        fn read(path: &Path) -> Result<Content, Cause<ErrorType>> {
            match fs::read(path) {
                Ok(bytes) => Ok(Content::Bytes(bytes)),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound && path.is_symlink() => {
                    Ok(Content::BrokenLink(
                        fs::read_link(path).map_err(preview::io_error)?,
                    ))
                }
                Err(error) => Err(preview::io_error(error)),
            }
        }
        Ok(read(left)? == read(right)?)
    }

    /// Comparison snapshots contain bytes only; permissions do not affect check.
    pub fn snapshot(&self, destination: &Path) -> Result<(), Cause<ErrorType>> {
        match self {
            Self::BrokenLink { target, .. } => {
                #[cfg(unix)]
                std::os::unix::fs::symlink(target, destination).map_err(preview::io_error)?;
                #[cfg(windows)]
                std::os::windows::fs::symlink_file(target, destination)
                    .map_err(preview::io_error)?;
            }
            Self::File(source) => {
                let mut input = fs::File::open(source).map_err(preview::io_error)?;
                let mut output = fs::File::create(destination).map_err(preview::io_error)?;
                std::io::copy(&mut input, &mut output).map_err(preview::io_error)?;
            }
            Self::Directory(entries) => {
                fs::create_dir_all(destination).map_err(preview::io_error)?;
                for (name, entry) in entries {
                    entry.snapshot(&destination.join(name))?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    use temp_dir::TempDir;

    #[test]
    fn filters_logical_link_paths_and_allows_multiple_links_to_one_directory() {
        let source = TempDir::new().unwrap();
        fs::create_dir(source.path().join("real")).unwrap();
        fs::write(source.path().join("real/file"), "content").unwrap();
        symlink("real", source.path().join("alias")).unwrap();
        let exclusions = Exclusions::new(&["alias/file".into()]).unwrap();
        let tree = Tree::read(source.path(), Path::new(""), &exclusions)
            .unwrap()
            .unwrap();
        assert!(tree.files().contains_key(Path::new("real/file")));
        assert!(!tree.files().contains_key(Path::new("alias/file")));
        let tree = Tree::read(source.path(), Path::new(""), &Exclusions::new(&[]).unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(tree.files().len(), 2);
    }

    #[test]
    fn excludes_broken_links_before_reading_their_targets() {
        let source = TempDir::new().unwrap();
        symlink("missing", source.path().join("broken")).unwrap();
        let exclusions = Exclusions::new(&["broken".into()]).unwrap();
        assert!(Tree::read(source.path(), Path::new(""), &exclusions)
            .unwrap()
            .unwrap()
            .files()
            .is_empty());
    }

    #[test]
    fn rejects_link_cycles_but_does_not_visit_excluded_cycles() {
        let source = TempDir::new().unwrap();
        symlink(".", source.path().join("cycle")).unwrap();
        let exclusions = Exclusions::new(&[]).unwrap();
        assert!(Tree::read(source.path(), Path::new(""), &exclusions).is_err());
        let exclusions = Exclusions::new(&["cycle".into()]).unwrap();
        assert!(Tree::read(source.path(), Path::new(""), &exclusions).is_ok());
    }
}
