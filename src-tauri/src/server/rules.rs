//! Règles automatiques : appliquées aux nouveaux messages de la boîte de réception, tant que l'app tourne.

use super::imap::Kind;
use super::messages::Summary;
use super::App;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Rule {
    pub id: String,
    pub enabled: bool,
    /// Conditions (toutes celles qui sont remplies doivent correspondre, sans tenir compte de la casse).
    pub from: String,
    pub to: String,
    pub subject: String,
    /// "move", "trash", "read" ou "star".
    pub action: String,
    /// Dossier de destination pour "move".
    pub folder: String,
    /// Compte concerné (vide : tous).
    pub account: String,
}

impl Rule {
    fn has_condition(&self) -> bool {
        !(self.from.trim().is_empty() && self.to.trim().is_empty() && self.subject.trim().is_empty())
    }

    pub fn matches(&self, m: &Summary) -> bool {
        if !self.enabled || !self.has_condition() {
            return false;
        }
        let has = |needle: &str, hay: &str| needle.trim().is_empty() || hay.to_lowercase().contains(&needle.trim().to_lowercase());
        let from = m.from.as_ref().map(|p| format!("{} {}", p.name, p.address)).unwrap_or_default();
        let to: String = m.to.iter().chain(&m.cc).map(|p| format!("{} {} ", p.name, p.address)).collect();
        has(&self.from, &from) && has(&self.to, &to) && has(&self.subject, &m.subject)
    }
}

/// Applique la première règle qui correspond à chaque nouveau message.
/// Renvoie les messages traités "en silence" (déplacés, mis à la corbeille ou marqués lus) : pas de notification pour eux.
pub async fn apply(app: &App, uids: &[u32]) -> Vec<u32> {
    let rules: Vec<Rule> = app.settings.get().rules.into_iter().filter(|r| r.account.is_empty() || r.account == app.id).collect();
    if rules.is_empty() || uids.is_empty() {
        return vec![];
    }
    let Ok(list) = app.cache.summaries(&app.imap, "INBOX", uids).await else { return vec![] };
    let mut quiet = vec![];
    for m in &list {
        let Some(rule) = rules.iter().find(|r| r.matches(m)) else { continue };
        let done = match rule.action.as_str() {
            "move" if !rule.folder.is_empty() && rule.folder != "INBOX" => app.imap.move_to("INBOX", &[m.uid], &rule.folder).await.map(|_| true),
            "trash" => match app.imap.ensure(Kind::Trash).await {
                Ok(trash) => app.imap.move_to("INBOX", &[m.uid], &trash).await.map(|_| true),
                Err(e) => Err(e),
            },
            "read" => app.imap.store_flags("INBOX", &[m.uid], true, "\\Seen").await.map(|_| true),
            "star" => app.imap.store_flags("INBOX", &[m.uid], true, "\\Flagged").await.map(|_| false),
            _ => Ok(false),
        };
        match done {
            Ok(true) => quiet.push(m.uid),
            Ok(false) => {}
            Err(e) => eprintln!("[règles] {e:#}"),
        }
    }
    quiet
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::Person;

    fn msg(from: &str, subject: &str) -> Summary {
        Summary {
            uid: 1, folder: "INBOX".into(), message_id: None, thread_key: "k".into(), subject: subject.into(), date: None,
            from: Some(Person { name: "Promo Shop".into(), address: from.into() }), to: vec![Person { name: String::new(), address: "moi@exemple.fr".into() }],
            cc: vec![], size: 0, seen: false, flagged: false, answered: false, draft: false, has_attachments: false, snippet: String::new(), category: "person",
        }
    }

    #[test]
    fn matching() {
        let rule = |from: &str, subject: &str| Rule { enabled: true, from: from.into(), subject: subject.into(), action: "trash".into(), ..Default::default() };
        assert!(rule("promo@shop.fr", "").matches(&msg("Promo@Shop.fr", "Soldes")));
        assert!(rule("shop", "soldes").matches(&msg("promo@shop.fr", "Grandes SOLDES d'hiver")));
        assert!(!rule("shop", "facture").matches(&msg("promo@shop.fr", "Soldes")));
        assert!(rule("promo shop", "").matches(&msg("x@y.fr", "s")), "le nom de l'expéditeur compte aussi");
        // Une règle sans condition ne s'applique jamais (elle toucherait tous les messages).
        assert!(!rule("", "").matches(&msg("a@b.fr", "x")));
        let mut off = rule("shop", "");
        off.enabled = false;
        assert!(!off.matches(&msg("promo@shop.fr", "x")));
    }
}
