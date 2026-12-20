use std::process::{Command, ExitCode};

use crate::common::{self, Parsed};

fn load(local: bool) -> Result<(String, Vec<Parsed>), String> {
    let result = if local { common::parse::parse_gitwire_local() } else { common::parse::parse_gitwire() };
    result.map_err(|e| e.to_string())
}

pub fn list(local: bool, json: bool) -> ExitCode {
    match load(local) {
        Ok((_, items)) => {
            if json {
                println!("{}", serde_json::to_string_pretty(&items).unwrap());
            } else {
                for p in items {
                    println!("name={}\tdsc={}\trev={}\tsrc={}\tdst={}\tmtd={}",
                        p.name.as_deref().unwrap_or(""), p.dsc.as_deref().unwrap_or(""), p.rev, p.src, p.dst,
                        p.mtd.as_ref().map(|m| match m {
                            common::Method::Shallow => "shallow",
                            common::Method::ShallowNoSparse => "shallow_no_sparse",
                            common::Method::Partial => "partial",
                        }).unwrap_or(""));
                }
            }
            ExitCode::SUCCESS
        }
        Err(e) => fail(e, json),
    }
}

pub fn validate(local: bool, json: bool) -> ExitCode {
    match load(local) {
        Ok((_, items)) => {
            if json { println!("{}", serde_json::json!({"status":"valid", "items":items.len()})); }
            else { println!("Valid configuration ({} entries)", items.len()); }
            ExitCode::SUCCESS
        }
        Err(e) => fail(e, json),
    }
}

pub fn revise(local: bool, update: bool, json: bool) -> ExitCode {
    let (root, mut items) = match load(local) { Ok(v) => v, Err(e) => return fail(e, json) };
    let mut changed = 0;
    for item in &mut items {
        if update && item.track.is_none() && is_hash(&item.rev) { continue; }
        if !update && item.track.is_some() { continue; }
        let ref_name = item.track.as_deref().unwrap_or(&item.rev).to_owned();
        match remote_hash(&item.url, &ref_name) {
            Ok(Some(hash)) if hash != item.rev => {
                if !update { item.track = Some(ref_name); }
                item.rev = hash;
                changed += 1;
            }
            Ok(Some(_)) => { if !update { item.track = Some(ref_name); } },
            Ok(None) => return fail(format!("No exact branch or tag named '{}' found for {}", ref_name, item.url), json),
            Err(e) => return fail(e, json),
        }
    }
    let file = if local { format!("{root}/.gitwire_local") } else { format!("{root}/.gitwire") };
    if let Err(e) = std::fs::write(&file, serde_json::to_string_pretty(&items).unwrap() + "\n") {
        return fail(format!("Could not write {file}: {e}"), json);
    }
    if json { println!("{}", serde_json::json!({"status":"updated", "changed":changed})); }
    else { println!("Pinned {changed} revision(s) in {file}"); }
    ExitCode::SUCCESS
}

fn remote_hash(url: &str, rev: &str) -> Result<Option<String>, String> {
    let out = Command::new("git").args(["ls-remote", "--heads", "--tags", url])
        .output().map_err(|e| format!("git ls-remote failed for {url}: {e}"))?;
    if !out.status.success() { return Err(format!("git ls-remote failed for {url}: {}", String::from_utf8_lossy(&out.stderr).trim())); }
    let refs = String::from_utf8_lossy(&out.stdout);
    let branch = format!("refs/heads/{rev}");
    let tag = format!("refs/tags/{rev}");
    let peeled_tag = format!("{tag}^{{}}");
    for wanted in [&branch, &peeled_tag, &tag] {
        if let Some((hash, _)) = refs.lines().filter_map(|line| line.split_once('\t')).find(|(_, name)| *name == *wanted) {
            return Ok(Some(hash.to_owned()));
        }
    }
    if is_hash(rev) { Ok(Some(rev.to_owned())) } else { Ok(None) }
}

fn is_hash(s: &str) -> bool { s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()) }

fn fail(message: String, json: bool) -> ExitCode {
    if json { println!("{}", serde_json::json!({"status":"error", "message":message})); }
    else { eprintln!("{message}"); }
    ExitCode::from(2)
}
