//! "Me le rappeler plus tard" : le message part dans le dossier Rappels et revient non lu
//! dans son dossier d'origine à la date choisie (retrouvé par son Message-ID).

use super::imap::{quote, Kind};
use super::store::JsonStore;
use super::App;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    /// Compte du message (vide : ancien format, premier compte).
    #[serde(default)]
    pub account: String,
    pub message_id: String,
    pub until: i64,
    pub return_to: String,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Data {
    pub items: Vec<Item>,
}

pub fn store() -> JsonStore<Data> {
    JsonStore::open("snoozes.json")
}

async fn message_ids(app: &App, folder: &str, uids: &[u32]) -> Result<Vec<Option<String>>> {
    let fetches = app.imap.uid_fetch(folder, uids, "(UID BODY.PEEK[HEADER.FIELDS (MESSAGE-ID)])").await?;
    Ok(uids
        .iter()
        .map(|u| fetches.iter().find(|f| f.uid == Some(*u)).and_then(|f| super::mime::parse_headers(f.header().unwrap_or_default()).message_id))
        .collect())
}

pub async fn snooze(app: &App, folder: &str, uids: &[u32], until: i64) -> Result<()> {
    let target = app.imap.ensure(Kind::Snoozed).await?;
    let ids: Vec<String> = message_ids(app, folder, uids).await?.into_iter().flatten().collect();
    if folder != target {
        app.imap.move_to(folder, uids, &target).await?;
    }
    app.snoozes.update(|d| {
        for id in &ids {
            let return_to = d.items.iter().find(|i| &i.message_id == id).map(|i| i.return_to.clone());
            d.items.retain(|i| &i.message_id != id);
            let return_to = if folder == target { return_to.unwrap_or_else(|| "INBOX".into()) } else { folder.to_string() };
            d.items.push(Item { account: app.id.clone(), message_id: id.clone(), until, return_to });
        }
    });
    Ok(())
}

/// Remet tout de suite les messages dans leur dossier d'origine.
pub async fn unsnooze(app: &App, uids: &[u32]) -> Result<()> {
    let target = app.imap.ensure(Kind::Snoozed).await?;
    let ids = message_ids(app, &target, uids).await?;
    let items = app.snoozes.get().items;
    let mut by_dest: Vec<(String, Vec<u32>)> = vec![];
    for (uid, id) in uids.iter().zip(&ids) {
        let dest = id.as_ref().and_then(|id| items.iter().find(|i| &i.message_id == id)).map(|i| i.return_to.clone()).unwrap_or_else(|| "INBOX".into());
        match by_dest.iter_mut().find(|(d, _)| *d == dest) {
            Some((_, list)) => list.push(*uid),
            None => by_dest.push((dest, vec![*uid])),
        }
    }
    for (dest, list) in by_dest {
        app.imap.move_to(&target, &list, &dest).await?;
    }
    let ids: Vec<String> = ids.into_iter().flatten().collect();
    app.snoozes.update(|d| d.items.retain(|i| !ids.contains(&i.message_id)));
    Ok(())
}

pub async fn run(app: Arc<App>) {
    loop {
        let now = chrono::Utc::now().timestamp_millis();
        let due: Vec<Item> = app.snoozes.get().items.into_iter().filter(|i| (i.account == app.id || i.account.is_empty()) && i.until <= now).collect();
        if !due.is_empty() {
            if let Ok(Some(folder)) = app.imap.special().await.map(|s| s.snoozed) {
                for item in due {
                    let result: Result<()> = async {
                        let found = app.imap.uid_search(&folder, &format!("HEADER Message-ID {}", quote(&item.message_id))).await?;
                        if !found.is_empty() {
                            app.imap.store_flags(&folder, &found, false, "\\Seen").await?;
                            app.imap.move_to(&folder, &found, &item.return_to).await?;
                        }
                        Ok(())
                    }.await;
                    match result {
                        Ok(()) => {
                            app.snoozes.update(|d| d.items.retain(|i| i.message_id != item.message_id));
                            app.imap.emit(json!({ "type": "changed", "folder": item.return_to }));
                        }
                        Err(e) => eprintln!("[rappels] {e:#}"), // on réessaiera au prochain passage
                    }
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(30)).await;
    }
}
