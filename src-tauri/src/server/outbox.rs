//! File d'envoi : sert à "annuler l'envoi" (quelques secondes de délai) et à l'envoi programmé.
//! L'app reste active dans la zone de notification, les envois partent donc à l'heure.

use super::mime::Draft;
use super::store::JsonStore;
use super::{mailer, App};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: String,
    /// Compte expéditeur (vide : ancien format, premier compte).
    #[serde(default)]
    pub account: String,
    pub send_at: i64,
    pub created_at: i64,
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sending: bool,
    pub draft: Draft,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Data {
    pub jobs: Vec<Job>,
}

pub fn store() -> JsonStore<Data> {
    let s = JsonStore::<Data>::open("outbox.json");
    s.update(|d| d.jobs.iter_mut().for_each(|j| j.sending = false));
    s
}

fn summary(j: &Job) -> Value {
    json!({
        "id": j.id, "account": j.account, "sendAt": j.send_at, "createdAt": j.created_at, "error": j.error,
        "to": j.draft.to, "cc": j.draft.cc, "bcc": j.draft.bcc, "subject": j.draft.subject,
        "attachments": j.draft.attachments.iter().map(|a| a.filename.clone()).collect::<Vec<_>>(),
    })
}

pub fn list(app: &App) -> Vec<Value> {
    let mut jobs = app.outbox.get().jobs;
    jobs.sort_by_key(|j| j.send_at);
    jobs.iter().map(summary).collect()
}

pub fn enqueue(app: &App, draft: Draft, send_at: i64) -> Value {
    let job = Job { id: uuid::Uuid::new_v4().to_string(), account: app.id.clone(), send_at, created_at: now(), error: None, sending: false, draft };
    let out = summary(&job);
    app.outbox.update(|d| d.jobs.push(job));
    app.imap.emit(json!({ "type": "outbox" }));
    out
}

/// Retire un envoi de la file et rend son contenu (pour le rouvrir dans la rédaction).
pub fn cancel(app: &App, id: &str) -> Option<Draft> {
    let draft = app.outbox.update(|d| {
        let i = d.jobs.iter().position(|j| j.id == id && !j.sending)?;
        Some(d.jobs.remove(i).draft)
    });
    if draft.is_some() { app.imap.emit(json!({ "type": "outbox" })); }
    draft
}

pub fn send_soon(app: &App, id: &str) -> bool {
    app.outbox.update(|d| match d.jobs.iter_mut().find(|j| j.id == id) {
        Some(j) => { j.send_at = now(); j.error = None; true }
        None => false,
    })
}

fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub async fn run(app: Arc<App>) {
    loop {
        let due: Vec<Job> = app.outbox.update(|d| {
            let t = now();
            d.jobs.iter_mut().filter(|j| (j.account == app.id || j.account.is_empty()) && j.error.is_none() && !j.sending && j.send_at <= t).map(|j| { j.sending = true; j.clone() }).collect()
        });
        for job in due {
            let subject = if job.draft.subject.is_empty() { crate::server::i18n::tr("(sans objet)", "(no subject)").to_string() } else { job.draft.subject.clone() };
            match mailer::send_now(&app, &job.draft).await {
                Ok(()) => {
                    app.outbox.update(|d| d.jobs.retain(|j| j.id != job.id));
                    app.imap.emit(json!({ "type": "sent", "subject": subject }));
                }
                Err(e) => {
                    let msg = format!("{e:#}");
                    app.outbox.update(|d| if let Some(j) = d.jobs.iter_mut().find(|j| j.id == job.id) { j.error = Some(msg.clone()); j.sending = false; });
                    app.imap.emit(json!({ "type": "outbox-error", "subject": subject, "error": msg }));
                }
            }
            app.imap.emit(json!({ "type": "outbox" }));
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}
