//! Réglages de l'utilisateur (même format que l'ancien settings.json).

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub display_name: String,
    pub signature: String,
    pub trusted_senders: Vec<String>,
    pub hidden_folders: Vec<String>,
    pub notifications: bool,
    pub theme: String,
    pub accent: String,
    pub density: String,
    pub conversations: bool,
    pub undo_send_seconds: u32,
    pub templates: Vec<Value>,
    pub launch_at_startup: bool,
    /// "system", "fr" ou "en".
    pub language: String,
    pub dark_mails: bool,
    /// Classement choisi par l'utilisateur pour certains expéditeurs (adresse -> person | newsletter | notification).
    pub sender_categories: std::collections::HashMap<String, String>,
    /// "normal", "large" ou "larger".
    pub text_size: String,
    /// Recherches gardées dans la barre latérale ({ name, query }).
    pub saved_searches: Vec<Value>,
    /// Archiver un message après y avoir répondu.
    pub archive_after_reply: bool,
    pub rules: Vec<super::rules::Rule>,
    /// "right" ou "bottom".
    pub reading_pane: String,
    /// Raccourcis clavier modifiés (action -> touche).
    pub shortcuts: std::collections::HashMap<String, String>,
    /// Signature propre à certains comptes (identifiant du compte -> HTML).
    pub signatures: std::collections::HashMap<String, String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            display_name: String::new(),
            signature: String::new(),
            trusted_senders: vec![],
            hidden_folders: vec![],
            notifications: true,
            theme: "system".into(),
            accent: "#5b5bd6".into(),
            density: "comfortable".into(),
            conversations: true,
            undo_send_seconds: 10,
            templates: vec![],
            launch_at_startup: true,
            language: "system".into(),
            dark_mails: true,
            sender_categories: Default::default(),
            text_size: "normal".into(),
            saved_searches: vec![],
            archive_after_reply: false,
            rules: vec![],
            reading_pane: "right".into(),
            shortcuts: Default::default(),
            signatures: Default::default(),
        }
    }
}

/// Applique les seuls champs connus d'un objet partiel envoyé par l'interface.
pub fn merge(current: &Settings, patch: &Value) -> Settings {
    let mut v = serde_json::to_value(current).unwrap_or_default();
    if let (Some(obj), Some(p)) = (v.as_object_mut(), patch.as_object()) {
        for (k, val) in p {
            if obj.contains_key(k) { obj.insert(k.clone(), val.clone()); }
        }
    }
    serde_json::from_value(v).unwrap_or_else(|_| current.clone())
}
