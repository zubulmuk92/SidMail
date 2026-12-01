//! Relances : un message envoyé avec "me prévenir sans réponse sous N jours" est suivi par son Message-ID.
//! À l'échéance, sans réponse trouvée, SidMail le signale (notification et liste « Relances »).

use super::imap::quote;
use super::mime::Person;
use super::store::JsonStore;
use super::App;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    /// Message-ID du message envoyé (avec ses chevrons).
    pub id: String,
    pub account: String,
    pub subject: String,
    pub to: Vec<Person>,
    pub sent_at: i64,
    pub due: i64,
    /// Échéance passée sans réponse.
    #[serde(default)]
    pub overdue: bool,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Data {
    pub items: Vec<Item>,
}

pub fn store() -> JsonStore<Data> {
    JsonStore::open("followups.json")
}

pub fn track(app: &App, id: &str, subject: &str, to: &[Person], days: u32) {
    let now = chrono::Utc::now().timestamp_millis();
    let item = Item { id: id.to_string(), account: app.id.clone(), subject: subject.to_string(), to: to.to_vec(), sent_at: now, due: now + i64::from(days) * 86_400_000, overdue: false };
    app.followups.update(|d| d.items.push(item));
    app.imap.emit(json!({ "type": "followups" }));
}

/// Une réponse cite le message d'origine dans In-Reply-To ou References.
/// Elle est cherchée partout où un message reçu peut se trouver (une règle a pu la ranger hors de la boîte de réception).
pub(super) async fn answered(app: &App, id: &str) -> anyhow::Result<bool> {
    let query = format!("OR HEADER In-Reply-To {0} HEADER References {0}", quote(id));
    let s = app.imap.special().await.unwrap_or_default();
    let skip = [s.sent, s.drafts, s.trash, s.junk];
    for folder in app.imap.folder_paths().await? {
        if skip.iter().flatten().any(|f| *f == folder) {
            continue;
        }
        if !app.imap.uid_search(&folder, &query).await?.is_empty() {
            return Ok(true);
        }
    }
    Ok(false)
}

pub async fn run(app: Arc<App>) {
    loop {
        tokio::time::sleep(Duration::from_secs(20)).await;
        let now = chrono::Utc::now().timestamp_millis();
        for item in app.followups.get().items.into_iter().filter(|i| i.account == app.id) {
            match answered(&app, &item.id).await {
                Ok(true) => {
                    app.followups.update(|d| d.items.retain(|i| i.id != item.id));
                    app.imap.emit(json!({ "type": "followups" }));
                }
                Ok(false) if !item.overdue && item.due <= now => {
                    app.followups.update(|d| d.items.iter_mut().filter(|i| i.id == item.id).for_each(|i| i.overdue = true));
                    app.imap.emit(json!({ "type": "followup", "subject": item.subject, "to": item.to }));
                }
                Ok(false) => {}
                Err(e) => eprintln!("[relances] {e:#}"), // hors connexion : on réessaiera
            }
        }
        tokio::time::sleep(Duration::from_secs(600)).await;
    }
}
