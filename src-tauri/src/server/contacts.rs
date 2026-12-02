//! Carnet d'adresses construit automatiquement à partir des messages vus et envoyés.

use super::imap::Imap;
use super::mime::{self, Person};
use super::store::JsonStore;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::RwLock;

#[derive(Clone, Default, Serialize, Deserialize)]
struct Contact {
    email: String,
    name: String,
    score: f64,
    last: i64,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Data {
    /// Ancien format (un seul compte) : carnet déjà rempli.
    #[serde(default)]
    seeded: bool,
    /// Comptes dont les messages ont déjà servi à remplir le carnet.
    #[serde(default)]
    seeded_for: Vec<String>,
    contacts: HashMap<String, Contact>,
}

/// Poids d'un message envoyé : à partir de ce score, on a écrit au moins une fois à ce contact.
const WROTE: f64 = 5.0;

/// Carnet commun à tous les comptes.
pub struct Contacts {
    me: RwLock<HashSet<String>>,
    store: JsonStore<Data>,
}

impl Contacts {
    pub fn new() -> Self {
        Self { me: RwLock::new(HashSet::new()), store: JsonStore::open("contacts.json") }
    }

    /// Les adresses de l'utilisateur ne sont jamais proposées comme contacts.
    pub fn register_me(&self, email: &str) {
        self.me.write().unwrap().insert(email.trim().to_lowercase());
    }

    pub fn add<'a>(&self, people: impl Iterator<Item = &'a Person>, weight: f64) {
        let list: Vec<&Person> = people.collect();
        if list.is_empty() { return; }
        let now = chrono::Utc::now().timestamp_millis();
        let me = self.me.read().unwrap().clone();
        self.store.update(|d| {
            for p in list {
                let email = p.address.trim().to_lowercase();
                let skip = email.is_empty() || me.contains(&email) || !email.contains('@')
                    || ["noreply", "no-reply", "ne-pas-repondre", "mailer-daemon"].iter().any(|s| email.contains(s));
                if skip { continue; }
                let c = d.contacts.entry(email.clone()).or_insert_with(|| Contact { email, ..Default::default() });
                if c.name.is_empty() && !p.name.is_empty() { c.name = p.name.clone(); }
                // Les simples passages dans une liste (poids faible) plafonnent sous le seuil d'un envoi.
                c.score = if weight >= WROTE { c.score + weight } else { c.score.max((c.score + weight).min(WROTE - 1.0)) };
                c.last = now;
            }
        });
    }

    /// A-t-on déjà écrit à cette adresse ? (un envoi pèse 5, un simple message reçu beaucoup moins)
    pub fn wrote_to(&self, email: &str) -> bool {
        self.store.get().contacts.get(&email.trim().to_lowercase()).map(|c| c.score >= WROTE).unwrap_or(false)
    }

    pub fn search(&self, q: &str) -> Vec<Person> {
        let needle = q.trim().to_lowercase();
        if needle.is_empty() { return vec![]; }
        let d = self.store.get();
        let mut found: Vec<&Contact> = d.contacts.values().filter(|c| c.email.contains(&needle) || c.name.to_lowercase().contains(&needle)).collect();
        found.sort_by(|a, b| b.score.total_cmp(&a.score).then(b.last.cmp(&a.last)));
        found.into_iter().take(8).map(|c| Person { name: c.name.clone(), address: c.email.clone() }).collect()
    }

    /// Premier lancement : derniers envois (poids fort) et derniers reçus.
    pub async fn seed(&self, imap: &Imap) {
        let user = imap.account.user.to_lowercase();
        let data = self.store.get();
        if data.seeded_for.contains(&user) { return; }
        if data.seeded && data.seeded_for.is_empty() {
            // Carnet rempli par l'ancienne version (un seul compte) : on le rattache à ce compte.
            self.store.update(|d| d.seeded_for.push(user));
            return;
        }
        let sent = imap.special().await.ok().and_then(|s| s.sent);
        for (folder, use_recipients, weight) in [(sent, true, 5.0), (Some("INBOX".to_string()), false, 1.0)] {
            let Some(folder) = folder else { continue };
            let Ok(total) = imap.exists(&folder).await else { continue };
            if total == 0 { continue; }
            // Par lots de 250, pour ne pas bloquer longtemps la connexion partagée.
            let mut people: Vec<Person> = vec![];
            let mut start = total.saturating_sub(1500).max(1);
            while start <= total {
                let seqs = format!("{start}:{}", (start + 249).min(total));
                let fetched = imap.run_aux(Some(&folder), async |s| {
                    use futures::TryStreamExt;
                    Ok(s.fetch(&seqs, "BODY.PEEK[HEADER.FIELDS (FROM TO CC)]").await?.try_collect::<Vec<_>>().await?)
                }).await;
                for f in fetched.unwrap_or_default() {
                    let h = mime::parse_headers(f.header().unwrap_or_default());
                    if use_recipients { people.extend(h.to.into_iter().chain(h.cc)); } else { people.extend(h.from); }
                }
                start += 250;
            }
            self.add(people.iter(), weight);
        }
        self.store.update(|d| d.seeded_for.push(user));
        eprintln!("Carnet d'adresses : {} contacts", self.store.get().contacts.len());
    }
}
