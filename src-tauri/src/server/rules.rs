//! Règles automatiques : appliquées aux nouveaux messages de la boîte de réception, tant que l'app tourne.

use super::imap::{Imap, Kind};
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
        // Une adresse complète (blocage d'un expéditeur) vise cet expéditeur seul, pas ceux dont l'adresse la contient.
        let from_ok = if super::senders::is_address(self.from.trim()) {
            m.from.as_ref().map(|p| p.address.eq_ignore_ascii_case(self.from.trim())).unwrap_or(false)
        } else {
            has(&self.from, &from)
        };
        from_ok && has(&self.to, &to) && has(&self.subject, &m.subject)
    }

    /// Recherche IMAP équivalente, pour appliquer la règle aux messages déjà reçus
    /// (sans ceux sur lesquels elle ne changerait rien).
    fn search(&self, imap: &Imap) -> Option<String> {
        if !self.enabled || !self.has_condition() || (self.action == "move" && (self.folder.is_empty() || self.folder == "INBOX")) {
            return None;
        }
        let part = |key: &str, v: &str| (!v.trim().is_empty()).then(|| format!("{key} {}", imap.text(v.trim())));
        let mut parts: Vec<String> = [part("FROM", &self.from), part("TO", &self.to), part("SUBJECT", &self.subject)].into_iter().flatten().collect();
        match self.action.as_str() {
            "read" => parts.push("UNSEEN".into()),
            "star" => parts.push("UNFLAGGED".into()),
            _ => {}
        }
        let query = parts.join(" ");
        // Recherche accentuée : le serveur doit savoir que la requête est en UTF-8.
        let ascii = [&self.from, &self.to, &self.subject].iter().all(|v| v.is_ascii());
        Some(if ascii { query } else { format!("CHARSET UTF-8 {query}") })
    }
}

fn rules_of(app: &App) -> Vec<Rule> {
    app.settings.get().rules.into_iter().filter(|r| r.account.is_empty() || r.account == app.id).collect()
}

/// Exécute l'action d'une règle. Renvoie vrai si les messages ont été traités "en silence" (rangés ou marqués lus).
async fn perform(app: &App, rule: &Rule, uids: &[u32]) -> anyhow::Result<bool> {
    match rule.action.as_str() {
        "move" if !rule.folder.is_empty() && rule.folder != "INBOX" => app.imap.move_to("INBOX", uids, &rule.folder).await.map(|_| true),
        "trash" => {
            let trash = app.imap.ensure(Kind::Trash).await?;
            app.imap.move_to("INBOX", uids, &trash).await.map(|_| true)
        }
        "read" => app.imap.store_flags("INBOX", uids, true, "\\Seen").await.map(|_| true),
        "star" => app.imap.store_flags("INBOX", uids, true, "\\Flagged").await.map(|_| false),
        _ => Ok(false),
    }
}

/// Applique les règles aux messages déjà présents dans la boîte de réception (première règle qui correspond).
/// `dry` : ne fait que compter les messages concernés.
pub async fn run_on_inbox(app: &App, dry: bool) -> anyhow::Result<usize> {
    let mut seen: Vec<u32> = vec![];
    for rule in rules_of(app) {
        let Some(query) = rule.search(&app.imap) else { continue };
        let mut found: Vec<u32> = app.imap.uid_search("INBOX", &query).await?.into_iter().filter(|u| !seen.contains(u)).collect();
        if super::senders::is_address(rule.from.trim()) {
            found = super::senders::exact_from(app, &found, rule.from.trim()).await?;
        }
        if found.is_empty() {
            continue;
        }
        if !dry {
            perform(app, &rule, &found).await?;
        }
        seen.extend(found);
    }
    Ok(seen.len())
}

/// Applique la première règle qui correspond à chaque nouveau message.
/// Renvoie les messages traités "en silence" (déplacés, mis à la corbeille ou marqués lus) : pas de notification pour eux.
pub async fn apply(app: &App, uids: &[u32]) -> Vec<u32> {
    let rules = rules_of(app);
    let muted: Vec<String> = app.settings.get().muted_threads.iter().filter_map(|v| v["key"].as_str().map(String::from)).collect();
    if (rules.is_empty() && muted.is_empty()) || uids.is_empty() {
        return vec![];
    }
    let Ok(list) = app.cache.summaries(&app.imap, "INBOX", uids).await else { return vec![] };
    let mut quiet = vec![];
    for m in &list {
        // Conversation ignorée : le message est marqué lu et archivé, sans notification.
        if muted.contains(&m.thread_key) {
            let done: anyhow::Result<()> = async {
                app.imap.store_flags("INBOX", &[m.uid], true, "\\Seen").await?;
                let archive = app.imap.ensure(Kind::Archive).await?;
                app.imap.move_to("INBOX", &[m.uid], &archive).await
            }
            .await;
            match done {
                Ok(()) => quiet.push(m.uid),
                Err(e) => eprintln!("[conversation ignorée] {e:#}"),
            }
            continue;
        }
        let Some(rule) = rules.iter().find(|r| r.matches(m)) else { continue };
        match perform(app, rule, &[m.uid]).await {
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
        // Bloquer al@free.fr ne touche pas pascal@free.fr ; un bout d'adresse garde le sens "contient".
        assert!(!rule("al@free.fr", "").matches(&msg("pascal@free.fr", "x")));
        assert!(rule("al@free.fr", "").matches(&msg("AL@free.fr", "x")));
        assert!(rule("free.fr", "").matches(&msg("pascal@free.fr", "x")));
        // Une règle sans condition ne s'applique jamais (elle toucherait tous les messages).
        assert!(!rule("", "").matches(&msg("a@b.fr", "x")));
        let mut off = rule("shop", "");
        off.enabled = false;
        assert!(!off.matches(&msg("promo@shop.fr", "x")));
    }
}
