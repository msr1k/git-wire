use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};

static JSON_MODE: AtomicBool = AtomicBool::new(false);

pub fn set_json_mode(enabled: bool) {
    JSON_MODE.store(enabled, Ordering::Relaxed);
}

pub fn text(args: fmt::Arguments<'_>) {
    if !JSON_MODE.load(Ordering::Relaxed) {
        println!("{args}");
    }
}
