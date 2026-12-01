//! Petits fichiers JSON persistants dans %APPDATA%\SidMail, écrits de façon atomique.

use serde::{de::DeserializeOwned, Serialize};
use std::path::PathBuf;
use std::sync::Mutex;

pub struct JsonStore<T> {
    path: PathBuf,
    data: Mutex<T>,
}

impl<T: Serialize + DeserializeOwned + Default + Clone> JsonStore<T> {
    pub fn open(name: &str) -> Self {
        let path = super::config::data_dir().join(name);
        let data = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Self { path, data: Mutex::new(data) }
    }

    pub fn get(&self) -> T {
        self.data.lock().unwrap().clone()
    }

    /// Modifie et enregistre ; renvoie ce que la fonction renvoie.
    pub fn update<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        let mut guard = self.data.lock().unwrap();
        let out = f(&mut guard);
        if let Ok(json) = serde_json::to_string_pretty(&*guard) {
            let tmp = self.path.with_extension("tmp");
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(&tmp, &self.path);
            }
        }
        out
    }
}
