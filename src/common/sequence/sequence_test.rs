use std::sync::Arc;

use cause::Cause;
use temp_dir::TempDir;

use crate::common::{ErrorType, Parsed, Target};
use crate::common::ErrorType::*;
use super::{sequence, Mode, Operation};

struct NeverCalledOperation;

impl Operation for NeverCalledOperation {
    fn operate(
        &self,
        _prefix: &str,
        _parsed: &Parsed,
        _rootdir: &String,
        _tempdir: &TempDir,
    ) -> Result<bool, Cause<ErrorType>> {
        panic!("Operation.operate must not be called in this test");
    }
}

#[test]
fn sequence_target_direct_bypasses_file_parsing_and_always_has_one_item() {
    // Given: a Parsed value supplied directly; no .gitwire / .gitwire_local is required,
    // and Direct always wraps exactly one item so NoItemToOperateError cannot occur.
    let saved_cwd = std::env::current_dir().unwrap();

    let parsed = Parsed {
        name: None,
        dsc: None,
        mtd: None,
        track: None,
        exclude: Vec::new(),
        url: "not-a-url".to_string(),
        rev: "main".to_string(),
        src: "src".to_string(),
        dst: "dst".to_string(),
    };
    let op = Arc::new(NeverCalledOperation);

    // When: sequence is called with Target::Direct (neither .gitwire file is read)
    let result = sequence(Target::Direct(parsed), op, Mode::Single);

    // Then: process cwd is unchanged and error originates from git, not file parsing
    // or an empty item list.
    assert_eq!(std::env::current_dir().unwrap(), saved_cwd);
    let err = result.unwrap_err();
    assert!(
        !matches!(*err, DotGitWireFileOpenError),
        "Target::Direct must not trigger DotGitWireFileOpenError"
    );
    assert!(
        !matches!(*err, NoItemToOperateError),
        "Target::Direct must never produce NoItemToOperateError"
    );
}
