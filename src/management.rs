use std::process::{Command, ExitCode};

use crate::common::{self, ConfigSelection};

pub fn list(selection: &ConfigSelection, json: bool) -> ExitCode {
    match common::parse::load(selection) {
        Ok(config) => {
            let items: Vec<_> = config.selected.iter().map(|&index| &config.items[index]).collect();
            if json {
                println!("{}", serde_json::to_string_pretty(&items).unwrap());
            } else {
                for p in items {
                    println!(
                        "name={}\tdsc={}\trev={}\tsrc={}\tdst={}\tmtd={}",
                        p.name.as_deref().unwrap_or(""),
                        p.dsc.as_deref().unwrap_or(""),
                        p.rev,
                        p.src,
                        p.dst,
                        p.mtd
                            .as_ref()
                            .map(|m| match m {
                                common::Method::Shallow => "shallow",
                                common::Method::ShallowNoSparse => "shallow_no_sparse",
                                common::Method::Partial => "partial",
                            })
                            .unwrap_or("")
                    );
                }
            }
            ExitCode::SUCCESS
        }
        Err(e) => fail(e.to_string(), json),
    }
}

pub fn validate(selection: &ConfigSelection, json: bool) -> ExitCode {
    match common::parse::load(selection) {
        Ok(config) => {
            let count = config.selected.len();
            if json {
                println!(
                    "{}",
                    serde_json::json!({"status":"valid", "items":count})
                );
            } else {
                println!("Valid configuration ({} entries)", count);
            }
            ExitCode::SUCCESS
        }
        Err(e) => fail(e.to_string(), json),
    }
}

pub fn revise(selection: &ConfigSelection, update: bool, json: bool) -> ExitCode {
    let config = match common::parse::load(selection) {
        Ok(config) => config,
        Err(e) => return fail(e.to_string(), json),
    };
    let file = config.file;
    let original = config.original;
    let items = config.items;
    let mut changes = Vec::new();
    for index in config.selected {
        let item = &items[index];
        if is_hash(&item.rev) && (!update || item.track.is_none()) {
            continue;
        }
        let ref_name = item.track.as_deref().unwrap_or(&item.rev).to_owned();
        match remote_hash(&item.url, &ref_name) {
            Ok(Some(hash)) if hash != item.rev => {
                changes.push((index, hash, ref_name));
            }
            Ok(Some(_)) => (),
            Ok(None) => {
                return fail(
                    format!(
                        "No exact branch or tag named '{}' found for {}",
                        ref_name, item.url
                    ),
                    json,
                )
            }
            Err(e) => return fail(e, json),
        }
    }
    let changed = changes.len();
    if changed > 0 {
        // Preserve optional and unknown fields, including on unselected entries.
        let mut entries: Vec<serde_json::Value> = match serde_json::from_slice(&original) {
            Ok(entries) => entries,
            Err(e) => return fail(format!("Could not parse {file}: {e}"), json),
        };
        for (index, hash, reference) in changes {
            entries[index]["rev"] = hash.into();
            entries[index]["track"] = reference.into();
        }
        if let Err(e) = std::fs::write(
            &file,
            serde_json::to_string_pretty(&entries).unwrap() + "\n",
        ) {
            return fail(format!("Could not write {file}: {e}"), json);
        }
    }
    if json {
        println!(
            "{}",
            serde_json::json!({"status":"updated", "changed":changed})
        );
    } else {
        println!("Pinned {changed} revision(s) in {file}");
    }
    ExitCode::SUCCESS
}

fn remote_hash(url: &str, rev: &str) -> Result<Option<String>, String> {
    let out = Command::new("git")
        .args(["ls-remote", "--heads", "--tags", "--", url])
        .output()
        .map_err(|e| format!("git ls-remote failed for {url}: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git ls-remote failed for {url}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let refs = String::from_utf8_lossy(&out.stdout);
    let branch = format!("refs/heads/{rev}");
    let tag = format!("refs/tags/{rev}");
    let peeled_tag = format!("{tag}^{{}}");
    for wanted in [&branch, &peeled_tag, &tag] {
        if let Some((hash, _)) = refs
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .find(|(_, name)| *name == *wanted)
        {
            return Ok(Some(hash.to_owned()));
        }
    }
    if is_hash(rev) {
        Ok(Some(rev.to_owned()))
    } else {
        Ok(None)
    }
}

fn is_hash(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn fail(message: String, json: bool) -> ExitCode {
    if json {
        println!(
            "{}",
            serde_json::json!({"status":"error", "message":message})
        );
    } else {
        eprintln!("{message}");
    }
    ExitCode::from(2)
}
