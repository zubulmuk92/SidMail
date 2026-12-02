//! Expéditeurs de la boîte de réception : qui écrit pour la première fois (indicateur dans la liste),
//! et qui prend le plus de place (grand ménage).

use super::imap::Kind;
use super::store::JsonStore;
use super::App;
use anyhow::Result;
use futures::TryStreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;

/// Un expéditeur reste "nouveau" pendant ce délai après son premier message.
const NEW_FOR_SECS: i64 = 14 * 86_400;
const CHUNK: usize = 250;

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Data {
    /// Dernier message de la boîte de réception déjà pris en compte.
    last_uid: u32,
    /// Adresse -> date (secondes) du premier message reçu de cet expéditeur.
    first: HashMap<String, i64>,
}

pub fn store(account_id: &str) -> JsonStore<Data> {
    JsonStore::open(&format!("senders-{account_id}.json"))
}

/// Prend en compte les messages arrivés depuis le dernier passage (tous, la première fois).
pub async fn sync(app: &App) -> Result<()> {
    let last = app.senders.get().last_uid;
    let mut uids: Vec<u32> = app.imap.uid_search("INBOX", &format!("UID {}:*", last + 1)).await?.into_iter().filter(|u| *u > last).collect();
    if uids.is_empty() {
        return Ok(());
    }
    uids.sort_unstable();
    let mut seen: Vec<(String, i64)> = vec![];
    for chunk in uids.chunks(CHUNK) {
        // Une plage plutôt qu'une liste : certaines boîtes ne répondent plus à une commande trop longue.
        let set = format!("{}:{}", chunk[0], chunk[chunk.len() - 1]);
        let fetched = app.imap.run_aux(Some("INBOX"), async |s| Ok(s.uid_fetch(&set, "(UID INTERNALDATE BODY.PEEK[HEADER.FIELDS (FROM)])").await?.try_collect::<Vec<_>>().await?)).await?;
        for f in fetched {
            let from = super::mime::parse_headers(f.header().unwrap_or_default()).from;
            if let (Some(p), Some(date)) = (from, f.internal_date()) {
                seen.push((p.address.to_lowercase(), date.timestamp()));
            }
        }
    }
    let max = *uids.last().unwrap();
    app.senders.update(|d| {
        for (address, date) in seen {
            let first = d.first.entry(address).or_insert(date);
            *first = (*first).min(date);
        }
        d.last_uid = max;
    });
    Ok(())
}

/// Marque les messages dont l'expéditeur écrit depuis peu et à qui on n'a jamais écrit ("firstContact").
pub fn mark(app: &App, messages: &mut [Value]) {
    let now = chrono::Utc::now().timestamp();
    let first = app.senders.get().first;
    let me = app.imap.account.user.to_lowercase();
    for m in messages {
        let address = m["from"]["address"].as_str().unwrap_or("").to_lowercase();
        let recent = first.get(&address).map(|t| now - t < NEW_FOR_SECS).unwrap_or(false);
        if recent && address != me && !app.contacts.wrote_to(&address) {
            m["firstContact"] = json!(true);
        }
    }
}

#[derive(Default)]
struct Stat {
    name: String,
    count: u32,
    size: u64,
    unsubscribe: Option<String>,
}

/// Dernière analyse de chaque compte, gardée quelques minutes : rouvrir la fenêtre ne relit pas toute la boîte.
static RECENT: std::sync::LazyLock<std::sync::Mutex<HashMap<String, (std::time::Instant, Vec<Value>)>>> = std::sync::LazyLock::new(Default::default);
const RECENT_FOR: std::time::Duration = std::time::Duration::from_secs(300);

/// Expéditeurs de la boîte de réception, du plus encombrant au moins encombrant.
pub async fn overview(app: &App) -> Result<Vec<Value>> {
    if let Some((at, list)) = RECENT.lock().unwrap().get(&app.id) {
        if at.elapsed() < RECENT_FOR {
            return Ok(list.clone());
        }
    }
    let mut uids = app.imap.uid_search("INBOX", "ALL").await?;
    uids.sort_unstable();
    let mut stats: HashMap<String, Stat> = HashMap::new();
    for chunk in uids.chunks(CHUNK) {
        // Une plage plutôt qu'une liste : certaines boîtes ne répondent plus à une commande trop longue.
        let set = format!("{}:{}", chunk[0], chunk[chunk.len() - 1]);
        let fetched = app.imap.run_aux(Some("INBOX"), async |s| Ok(s.uid_fetch(&set, "(UID RFC822.SIZE BODY.PEEK[HEADER.FIELDS (FROM LIST-UNSUBSCRIBE)])").await?.try_collect::<Vec<_>>().await?)).await?;
        for f in fetched {
            let (from, unsubscribe) = super::mime::sender_info(f.header().unwrap_or_default());
            let Some(p) = from else { continue };
            let s = stats.entry(p.address.to_lowercase()).or_default();
            if s.name.is_empty() { s.name = p.name; }
            s.count += 1;
            s.size += u64::from(f.size.unwrap_or(0));
            if unsubscribe.is_some() { s.unsubscribe = unsubscribe; }
        }
    }
    let mut list: Vec<(String, Stat)> = stats.into_iter().collect();
    list.sort_by(|a, b| b.1.count.cmp(&a.1.count).then(b.1.size.cmp(&a.1.size)));
    let out: Vec<Value> = list.into_iter().map(|(address, s)| json!({ "address": address, "name": s.name, "count": s.count, "size": s.size, "unsubscribe": s.unsubscribe })).collect();
    RECENT.lock().unwrap().insert(app.id.clone(), (std::time::Instant::now(), out.clone()));
    Ok(out)
}

/// Une adresse complète et rien d'autre ("a@b.c", sans espace ni caractère spécial).
pub fn is_address(s: &str) -> bool {
    let ok = |c: char| c.is_ascii_alphanumeric() || "._%+-@".contains(c);
    match s.split_once('@') {
        Some((local, domain)) => !local.is_empty() && domain.contains('.') && !domain.contains('@') && !domain.starts_with('.') && !domain.ends_with('.') && s.chars().all(ok),
        None => false,
    }
}

/// Parmi ces messages de la boîte de réception, ceux dont l'expéditeur est exactement cette adresse.
/// La recherche du serveur ("FROM") ne sait dire que "contient" : chercher al@free.fr trouve aussi pascal@free.fr.
pub async fn exact_from(app: &App, uids: &[u32], address: &str) -> Result<Vec<u32>> {
    let fetched = app.imap.uid_fetch("INBOX", uids, "(UID BODY.PEEK[HEADER.FIELDS (FROM)])").await?;
    Ok(fetched
        .iter()
        .filter(|f| super::mime::parse_headers(f.header().unwrap_or_default()).from.map(|p| p.address.eq_ignore_ascii_case(address)).unwrap_or(false))
        .filter_map(|f| f.uid)
        .collect())
}

/// Met à la corbeille tous les messages de la boîte de réception venant de cette adresse. Renvoie leur nombre.
pub async fn trash_all(app: &App, address: &str) -> Result<usize> {
    let address = address.trim();
    if !is_address(address) {
        anyhow::bail!(super::i18n::tr("Adresse invalide", "Invalid address"));
    }
    let candidates = app.imap.uid_search("INBOX", &format!("FROM {}", super::imap::quote(address))).await?;
    let found = exact_from(app, &candidates, address).await?;
    if !found.is_empty() {
        let trash = app.imap.ensure(Kind::Trash).await?;
        app.imap.move_to("INBOX", &found, &trash).await?;
    }
    // L'analyse gardée en mémoire ne contient plus cet expéditeur.
    if let Some((_, list)) = RECENT.lock().unwrap().get_mut(&app.id) {
        list.retain(|s| s["address"] != address.to_lowercase());
    }
    Ok(found.len())
}

#[cfg(test)]
mod tests {
    #[test]
    fn full_addresses_only() {
        for ok in ["al@free.fr", "prenom.nom+liste@sous.domaine.example"] {
            assert!(super::is_address(ok), "{ok}");
        }
        for bad in ["@", "free.fr", "al@free", "a b@free.fr", "al@free.fr\r\nx", "al@@free.fr", "\"al\"@free.fr", ".@.", "al@.fr"] {
            assert!(!super::is_address(bad), "{bad}");
        }
    }
}
