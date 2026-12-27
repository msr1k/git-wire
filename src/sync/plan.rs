use std::fs;
use std::path::{Path, PathBuf};

use cause::{cause, Cause};

use crate::common::{exclude::Exclusions, preview, tree::Tree, ErrorType};

pub struct SyncPlan(Vec<SyncAction>);

enum SyncAction {
    Remove(PathBuf),
    CreateDirectory(PathBuf),
    CopyFile {
        source: PathBuf,
        destination: PathBuf,
        overwrite: bool,
    },
}

impl SyncPlan {
    pub fn build(
        source: &Path,
        destination: &Path,
        exclusions: &Exclusions,
    ) -> Result<Self, Cause<ErrorType>> {
        let relative = if source.is_dir() {
            Path::new("")
        } else {
            Path::new(source.file_name().unwrap())
        };
        let Some(tree) = Tree::read(source, relative, exclusions)? else {
            return Ok(Self(Vec::new()));
        };
        if matches!(tree, Tree::File(_)) && destination.is_dir() {
            return Err(cause!(ErrorType::MoveFromTempToDestError)
                .msg(format!("Destination is a directory: {:?}", destination)));
        }
        let mut plan = Self(Vec::new());
        plan.0.extend(
            super::missing_parent_directories(destination)?
                .into_iter()
                .map(SyncAction::CreateDirectory),
        );
        match &tree {
            Tree::BrokenLink { source, .. } => return Err(broken_source_link(source)),
            Tree::File(source) => {
                let dst = preview::metadata(destination)?;
                if dst
                    .as_ref()
                    .is_some_and(|meta| meta.file_type().is_symlink())
                {
                    plan.0.push(SyncAction::Remove(destination.into()));
                }
                plan.0.push(SyncAction::CopyFile {
                    source: source.clone(),
                    destination: destination.into(),
                    overwrite: dst.is_some(),
                });
            }
            Tree::Directory(_) if exclusions.is_empty() => {
                plan.remove(destination, relative, exclusions)?;
                plan.merge(&tree, destination, relative, false, exclusions)?;
            }
            Tree::Directory(_) => plan.merge(&tree, destination, relative, true, exclusions)?,
        }
        Ok(plan)
    }

    fn remove(
        &mut self,
        path: &Path,
        relative: &Path,
        exclusions: &Exclusions,
    ) -> Result<bool, Cause<ErrorType>> {
        if exclusions.matches(relative) {
            return Ok(false);
        }
        let Some(meta) = preview::metadata(path)? else {
            return Ok(true);
        };
        let mut removable = true;
        if meta.is_dir() {
            for child in preview::children(path)? {
                removable &= self.remove(
                    &child,
                    &relative.join(child.file_name().unwrap()),
                    exclusions,
                )?;
            }
        }
        if removable {
            self.0.push(SyncAction::Remove(path.into()));
        }
        Ok(removable)
    }

    fn merge(
        &mut self,
        source: &Tree,
        destination: &Path,
        relative: &Path,
        inspect_destination: bool,
        exclusions: &Exclusions,
    ) -> Result<(), Cause<ErrorType>> {
        let dst = if inspect_destination {
            preview::metadata(destination)?
        } else {
            None
        };
        match source {
            Tree::BrokenLink { source, .. } => return Err(broken_source_link(source)),
            Tree::Directory(entries) => {
                let existing_directory = dst.as_ref().is_some_and(|m| m.is_dir());
                if existing_directory {
                    for child in preview::children(destination)? {
                        let name = child.file_name().unwrap();
                        if !entries.contains_key(name) {
                            self.remove(&child, &relative.join(name), exclusions)?;
                        }
                    }
                } else {
                    if dst.is_some() {
                        self.remove(destination, relative, exclusions)?;
                    }
                    self.0.push(SyncAction::CreateDirectory(destination.into()));
                }
                for (name, entry) in entries {
                    self.merge(
                        entry,
                        &destination.join(name),
                        &relative.join(name),
                        existing_directory,
                        exclusions,
                    )?;
                }
            }
            Tree::File(source) => {
                if dst.is_some() && !self.remove(destination, relative, exclusions)? {
                    return Err(cause!(ErrorType::MoveFromTempToDestError).msg(format!(
                        "Cannot replace directory containing excluded paths: {}",
                        destination.display()
                    )));
                }
                self.0.push(SyncAction::CopyFile {
                    source: source.clone(),
                    destination: destination.into(),
                    overwrite: false,
                });
            }
        }
        Ok(())
    }

    pub fn preview(&self) -> Vec<preview::Action> {
        self.0
            .iter()
            .map(|action| {
                let (action, path) = match action {
                    SyncAction::Remove(path) => ("remove", path),
                    SyncAction::CreateDirectory(path) => ("create_directory", path),
                    SyncAction::CopyFile {
                        destination,
                        overwrite,
                        ..
                    } => (
                        if *overwrite {
                            "overwrite"
                        } else {
                            "create_file"
                        },
                        destination,
                    ),
                };
                preview::Action {
                    action,
                    path: path.clone(),
                }
            })
            .collect()
    }

    pub fn execute(self) -> Result<(), Cause<ErrorType>> {
        for action in self.0 {
            match action {
                SyncAction::Remove(path) => {
                    let meta = fs::symlink_metadata(&path).map_err(preview::io_error)?;
                    if meta.is_dir() {
                        fs::remove_dir(path)
                    } else {
                        fs::remove_file(path)
                    }
                    .map_err(preview::io_error)?;
                }
                SyncAction::CreateDirectory(path) => {
                    fs::create_dir_all(path).map_err(preview::io_error)?
                }
                SyncAction::CopyFile {
                    source,
                    destination,
                    ..
                } => {
                    fs::copy(source, destination).map_err(preview::io_error)?;
                }
            }
        }
        Ok(())
    }
}

fn broken_source_link(source: &Path) -> Cause<ErrorType> {
    cause!(ErrorType::MoveFromTempToDestError).msg(format!(
        "Source link target does not exist: {}",
        source.display()
    ))
}
