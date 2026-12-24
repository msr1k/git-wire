use std::sync::Arc;

use cause::Cause;
use cause::cause;
use temp_dir::TempDir;

use crate::common;
use crate::common::Target;
use crate::common::Parsed;
use crate::common::ErrorType;
use crate::common::ErrorType::*;

pub enum Mode {
    Single,
    Parallel,
}

pub trait Operation {
    fn kind(&self) -> &'static str {
        "task"
    }

    fn validate_targets(&self, _targets: &[Parsed]) -> Result<(), Cause<ErrorType>> {
        Ok(())
    }

    fn operate(
        &self,
        prefix: &str,
        parsed: &Parsed,
        rootdir: &String,
        tempdir: &TempDir,
    ) -> Result<bool, Cause<ErrorType>>;
}

fn filter_by_name(parsed: Vec<Parsed>, name: &str) -> Vec<Parsed> {
    parsed.into_iter()
        .filter(|p| matches!(&p.name, Some(n) if n == name))
        .collect()
}

pub fn sequence(
    target: Target,
    operation: Arc<dyn Operation + Send + Sync>,
    mode: Mode, 
) -> Result<bool, Cause<ErrorType>> {

    let (rootdir, parsed): (String, Vec<_>) = match target {
        Target::Declared(Some(ref name)) => {
            let (rootdir, parsed) = common::parse::parse_gitwire()?;
            (rootdir, filter_by_name(parsed, name))
        },
        Target::Declared(None) => {
            common::parse::parse_gitwire()?
        },
        Target::Local(Some(ref name)) => {
            let (rootdir, parsed) = common::parse::parse_gitwire_local()?;
            (rootdir, filter_by_name(parsed, name))
        },
        Target::Local(None) => {
            common::parse::parse_gitwire_local()?
        },
        Target::Direct(parsed) => {
            (
                std::env::current_dir()
                    .or(Err(cause!(ErrorType::CurrentDirRetrieveError)))?
                    .into_os_string()
                    .into_string()
                    .or(Err(cause!(ErrorType::CurrentDirConvertError)))?,
                vec![parsed],
            )
        },
    };

    let len = parsed.len();
    if len == 0 {
        Err(cause!(NoItemToOperateError, "There are no items to operate."))?
    }

    operation.validate_targets(&parsed)?;

    match mode {
        Mode::Single => single(parsed, rootdir, operation),
        Mode::Parallel => parallel(parsed, rootdir, operation),
    }
}

fn single(
    parsed: Vec<Parsed>,
    rootdir: String,
    operation: Arc<dyn Operation>,
) -> Result<bool, Cause<ErrorType>> {
    let len = parsed.len();

    let mut result = true;
    for (i, parsed) in parsed.iter().enumerate() {
        super::output::text(format_args!(">> {}/{} started{}", i + 1, len, additional_message(&parsed)));
        let tempdir = common::fetch::fetch_target_to_tempdir("", parsed)?;
        let success = operation.operate("", &parsed, &rootdir, &tempdir)?;
        if !success {
            result = false;
        }
        super::output::text(format_args!(""));
    }
    super::output::text(format_args!(">> All {} tasks have done!\n", operation.kind()));
    Ok(result)
}

fn parallel(
    parsed: Vec<Parsed>,
    rootdir: String,
    operation: Arc<dyn Operation + Send + Sync>,
) -> Result<bool, Cause<ErrorType>> {
    use colored::*;

    let len = parsed.len();
    let operation = operation.clone();

    let results: Vec<_> = std::thread::scope(|s| {
        let results: Vec<_> = parsed.into_iter().enumerate().map(|(i, parsed)| {
            s.spawn({
                let rootdir = rootdir.clone();
                let operation = operation.clone();
                move || -> Result<bool, Cause<ErrorType>> {
                    let prefix = format!("No.{} ", i + 1);
                    super::output::text(format_args!("{}", format!(">> {}({}/{}) started{}", prefix, i + 1, len, additional_message(&parsed)).blue()));
                    let tempdir = common::fetch::fetch_target_to_tempdir(&prefix, &parsed)?;
                    let success = operation.operate(&prefix, &parsed, &rootdir, &tempdir)?;
                    if success {
                        super::output::text(format_args!("{}", format!(">> {}({}/{}) succeeded{}", prefix, i + 1, len, additional_message(&parsed)).blue()));
                        Ok(true)
                    } else {
                        super::output::text(format_args!("{}", format!(">> {}({}/{}) failed{}", prefix, i + 1, len, additional_message(&parsed)).magenta()));
                        Ok(false)
                    }
                }
            })
        }).collect();
        results.into_iter().map(|h| h.join().unwrap()).collect()
    });
    super::output::text(format_args!("{}", format!(">> All {} tasks have done!\n", operation.kind()).blue()));

    let result = if let Some(_) = results.iter().find(|r| matches!(r, Ok(false))) {
        Ok(false)
    } else {
        Ok(true)
    };
    if let Some(err) = results.into_iter().find(|r| matches!(r, Err(..))) {
        return err;
    }
    result
}

fn additional_message(parsed: &Parsed) -> String {
    match (&parsed.name, &parsed.dsc) {
        (Some(name), Some(dsc))     => format!(" ({}: {})", name, dsc),
        (Some(name), None)          => format!(" ({})",     name),
        (None,       Some(ref dsc)) => format!(" ({})",     dsc),
        (None,       None)          => "".to_owned(),
    }
}

#[cfg(test)]
mod sequence_test;
