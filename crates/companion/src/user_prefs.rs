use crate::local_time::local_time;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::Path,
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

pub const PREFS_FILE: &str = "user_prefs.json";
static WRITE_LOCK: Mutex<()> = Mutex::new(());
static TEMP_ID: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preference {
    pub category: String,
    pub value: String,
    pub learned_at: String,
}

pub fn load_preferences(path: impl AsRef<Path>) -> Vec<Preference> {
    let Some(json) = fs::read_to_string(path)
        .ok()
        .and_then(|data| serde_json::from_str::<Value>(&data).ok())
    else {
        return Vec::new();
    };
    let mut prefs = Vec::new();
    if let Some(entries) = json["preferences"].as_array() {
        for entry in entries {
            // Legacy files may omit fields. Keep entries preceding an invalid field.
            let pref = if entry.is_object() {
                match serde_json::from_value::<Preference>(entry.clone()) {
                    Ok(pref) => pref,
                    Err(_) => break,
                }
            } else {
                continue;
            };
            if !pref.value.is_empty() {
                prefs.push(pref);
            }
        }
    }
    prefs
}

pub fn save_preferences(prefs: &[Preference], path: impl AsRef<Path>) -> bool {
    let Ok(_guard) = WRITE_LOCK.lock() else {
        return false;
    };
    save_unlocked(prefs, path.as_ref())
}

fn save_unlocked(prefs: &[Preference], path: &Path) -> bool {
    let Ok(data) = serde_json::to_vec_pretty(&json!({"preferences": prefs})) else {
        return false;
    };
    let Some(filename) = path.file_name() else {
        return false;
    };
    let id = TEMP_ID.fetch_add(1, Ordering::Relaxed);
    let mut temporary_name = filename.to_os_string();
    temporary_name.push(format!(".{}.{}.tmp", std::process::id(), id));
    let temporary = path.with_file_name(temporary_name);
    let Ok(mut file) = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&temporary)
    else {
        return false;
    };
    let written = file.write_all(&data).and_then(|_| file.sync_all());
    drop(file);
    let result = written.and_then(|_| fs::rename(&temporary, path));
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result.is_ok()
}

pub fn add_preference(category: &str, value: &str, path: impl AsRef<Path>) -> bool {
    if value.is_empty() {
        return false;
    }
    let Ok(_guard) = WRITE_LOCK.lock() else {
        return false;
    };
    let path = path.as_ref();
    let mut prefs = load_preferences(path);
    if let Some(existing) = prefs.iter_mut().find(|pref| pref.value == value) {
        existing.category = category.into();
    } else {
        let Some(time) = local_time() else {
            return false;
        };
        prefs.push(Preference {
            category: category.into(),
            value: value.into(),
            learned_at: format!(
                "{:04}-{:02}-{:02}",
                time.tm_year + 1900,
                time.tm_mon + 1,
                time.tm_mday
            ),
        });
    }
    save_unlocked(&prefs, path)
}

pub fn render_preferences_line(path: impl AsRef<Path>) -> String {
    let prefs = load_preferences(path);
    if prefs.is_empty() {
        return String::new();
    }
    let items: Vec<_> = prefs
        .iter()
        .map(|p| {
            if p.category.is_empty() {
                p.value.clone()
            } else {
                format!("{} ({})", p.value, p.category)
            }
        })
        .collect();
    format!("Gostos conhecidos do usuário: {}", items.join(", "))
}
