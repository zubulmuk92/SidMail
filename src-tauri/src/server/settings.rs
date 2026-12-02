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
    /// Assistant facultatif (désactivé par défaut).
    pub assist: super::assist::Config,
    /// Conversations ignorées ({ key, subject }) : leurs nouveaux messages sont archivés sans notification.
    pub muted_threads: Vec<Value>,
    /// Notes privées par conversation (clé de conversation -> texte). Gardées sur ce PC seulement.
    pub notes: std::collections::HashMap<String, String>,
    /// Heures calmes : pas de notification entre ces deux heures ("22:00", "07:00").
    pub quiet_hours: bool,
    pub quiet_from: String,
    pub quiet_to: String,
    /// Expéditeurs prioritaires (adresses en minuscules) : signalés dans la liste, notifiés même pendant les heures calmes.
    pub vips: Vec<String>,
}

impl Settings {
    /// Nouveaux messages à annoncer à cette heure : tous, ou seulement ceux des expéditeurs prioritaires pendant les heures calmes.
    pub fn notifiable(&self, messages: Vec<Value>, minutes: u32) -> Vec<Value> {
        if !self.notifications {
            return vec![];
        }
        if self.notifies_at(minutes) {
            return messages;
        }
        messages.into_iter().filter(|m| m["from"]["address"].as_str().map(|a| self.vips.contains(&a.to_lowercase())).unwrap_or(false)).collect()
    }

    /// Les notifications sont-elles permises à cette heure (minutes depuis minuit) ?
    pub fn notifies_at(&self, minutes: u32) -> bool {
        if !self.notifications {
            return false;
        }
        let parse = |v: &str| v.split_once(':').and_then(|(h, m)| Some(h.trim().parse::<u32>().ok()? * 60 + m.trim().parse::<u32>().ok()?));
        let (Some(from), Some(to), true) = (parse(&self.quiet_from), parse(&self.quiet_to), self.quiet_hours) else { return true };
        // Plage qui passe minuit (22:00 -> 07:00) ou non (13:00 -> 14:00).
        let quiet = if from <= to { minutes >= from && minutes < to } else { minutes >= from || minutes < to };
        !quiet
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn quiet_hours() {
        let at = |h: u32, m: u32| h * 60 + m;
        let mut s = super::Settings::default();
        assert!(s.notifies_at(at(23, 0)), "désactivées par défaut");
        s.quiet_hours = true;
        assert!(!s.notifies_at(at(23, 0)) && !s.notifies_at(at(6, 59)) && !s.notifies_at(at(22, 0)));
        assert!(s.notifies_at(at(7, 0)) && s.notifies_at(at(12, 0)) && s.notifies_at(at(21, 59)));
        (s.quiet_from, s.quiet_to) = ("13:00".into(), "14:00".into());
        assert!(!s.notifies_at(at(13, 30)) && s.notifies_at(at(14, 0)) && s.notifies_at(at(2, 0)));
        // Pendant les heures calmes, seuls les expéditeurs prioritaires passent.
        s.vips = vec!["chef@exemple.fr".into()];
        let from = |a: &str| serde_json::json!({ "from": { "address": a } });
        let kept = s.notifiable(vec![from("Chef@exemple.fr"), from("pub@exemple.fr")], at(13, 30));
        assert_eq!(kept.len(), 1);
        assert_eq!(s.notifiable(vec![from("pub@exemple.fr")], at(15, 0)).len(), 1, "hors heures calmes : tout passe");
        s.notifications = false;
        assert!(!s.notifies_at(at(12, 0)));
        assert!(s.notifiable(vec![from("chef@exemple.fr")], at(15, 0)).is_empty(), "notifications coupées : rien ne passe");
    }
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
            assist: Default::default(),
            muted_threads: vec![],
            notes: Default::default(),
            quiet_hours: false,
            quiet_from: "22:00".into(),
            quiet_to: "07:00".into(),
            vips: vec![],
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
