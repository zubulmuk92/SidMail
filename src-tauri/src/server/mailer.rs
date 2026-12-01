//! Envoi SMTP, copie dans Envoyés et brouillons.

use super::config::{self, Account, Security};
use super::imap::{quote, Kind};
use super::mime::{self, Draft, Person};
use super::App;
use anyhow::{anyhow, Result};
use lettre::address::Envelope;
use lettre::transport::smtp::authentication::{Credentials, Mechanism};
use lettre::transport::smtp::client::{Tls, TlsParameters};
use lettre::{AsyncSmtpTransport, AsyncTransport, Tokio1Executor};
use std::time::Duration;

pub fn from_person(app: &App) -> Person {
    Person { name: app.display_name(), address: app.imap.account.user.clone() }
}

async fn transport(account: &Account) -> Result<AsyncSmtpTransport<Tokio1Executor>> {
    let s = &account.smtp;
    let params = TlsParameters::builder(s.host.clone())
        .dangerous_accept_invalid_certs(account.accept_invalid_certs)
        .dangerous_accept_invalid_hostnames(account.accept_invalid_certs)
        .build()?;
    let tls = match s.security {
        Security::Tls => Tls::Wrapper(params),
        Security::Starttls => Tls::Required(params),
    };
    let builder = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(s.host.clone())
        .port(s.port)
        .tls(tls)
        .timeout(Some(Duration::from_secs(30)));
    let builder = match account.oauth {
        Some(provider) => {
            let token = super::imap::oauth_token(account, provider).await?;
            builder.credentials(Credentials::new(account.username.clone(), token)).authentication(vec![Mechanism::Xoauth2])
        }
        None => builder.credentials(Credentials::new(account.username.clone(), account.pass.clone())),
    };
    Ok(builder.build())
}

/// Vérifie qu'on peut se connecter et s'identifier sur le serveur d'envoi.
pub async fn test_smtp(account: &Account) -> Result<()> {
    let ok = transport(account).await?
        .test_connection()
        .await
        .map_err(|e| anyhow!("{} {}:{} : {e}", crate::server::i18n::tr("Serveur d'envoi", "Outgoing server"), account.smtp.host, account.smtp.port))?;
    if ok { Ok(()) } else { Err(anyhow!("{} ({})", crate::server::i18n::tr("Le serveur d'envoi refuse la connexion", "The outgoing server refuses the connection"), account.smtp.host)) }
}

async fn smtp_send(account: &Account, recipients: &[String], raw: &[u8]) -> Result<()> {
    let to = recipients.iter().map(|r| r.parse()).collect::<Result<Vec<_>, _>>().map_err(|e| anyhow!("{} : {e}", crate::server::i18n::tr("Adresse invalide", "Invalid address")))?;
    let envelope = Envelope::new(Some(account.user.parse()?), to)?;
    transport(account).await?.send_raw(&envelope, raw).await.map_err(|e| anyhow!("{} : {e}", crate::server::i18n::tr("Envoi refusé par le serveur", "The server refused to send")))?;
    Ok(())
}

pub async fn drop_draft(app: &App, uid: Option<u32>) {
    let Some(uid) = uid else { return };
    if let Ok(drafts) = app.imap.ensure(Kind::Drafts).await {
        let _ = app.imap.delete(&drafts, &[uid]).await;
    }
}

/// Range l'envoi dans « Envoyés » si le serveur ne le fait pas déjà.
/// Inconnu (fournisseur non répertorié) : on regarde si le message y apparaît tout seul, et on retient la réponse.
async fn file_sent_copy(app: &App, raw: &[u8], message_id: &str) {
    let Ok(sent) = app.imap.ensure(Kind::Sent).await else { return };
    let known = *app.sent_copy.lock().unwrap();
    let copy = match known {
        Some(v) => v,
        None => {
            tokio::time::sleep(Duration::from_secs(4)).await;
            let found = app.imap.uid_search(&sent, &format!("HEADER Message-ID {}", quote(message_id))).await.map(|v| !v.is_empty()).unwrap_or(false);
            *app.sent_copy.lock().unwrap() = Some(!found);
            let mut account = app.imap.account.clone();
            account.sent_copy = Some(!found);
            config::update_meta(&account);
            !found
        }
    };
    if copy {
        if let Err(e) = app.imap.append(&sent, "(\\Seen)", raw).await {
            eprintln!("[envoyés] {e:#}");
        }
    }
}

/// Envoie tout de suite : SMTP, copie dans Envoyés si besoin, original marqué répondu, brouillon retiré.
pub async fn send_now(app: &App, d: &Draft) -> Result<()> {
    let recipients = d.recipients();
    if recipients.is_empty() {
        return Err(anyhow!(crate::server::i18n::tr("Ajoute au moins un destinataire", "Add at least one recipient")));
    }
    let (raw, id) = mime::build_raw(&from_person(app), d, false)?;
    smtp_send(&app.imap.account, &recipients, &raw).await?;
    file_sent_copy(app, &raw, &id).await;
    if let Some(r) = &d.reply_to {
        let _ = app.imap.store_flags(&r.folder, &[r.uid], true, "\\Answered").await;
    }
    drop_draft(app, d.draft_uid).await;
    app.contacts.add(d.to.iter().chain(&d.cc).chain(&d.bcc), 5.0);
    if let Some(days) = d.follow_up_days.filter(|n| *n > 0) {
        super::followups::track(app, &id, &d.subject, &d.to, days);
    }
    Ok(())
}

/// Répond à une invitation d'agenda : la réponse part à l'organisateur et est rangée dans Envoyés.
pub async fn reply_invite(app: &App, ics: &str, partstat: &str) -> Result<()> {
    let (organizer, _, raw, id) = mime::build_invite_reply(&from_person(app), ics, partstat)?;
    smtp_send(&app.imap.account, &[organizer], &raw).await?;
    file_sent_copy(app, &raw, &id).await;
    Ok(())
}

/// Enregistre le brouillon et renvoie son UID (retrouvé par son Message-ID après l'ajout).
pub async fn save_draft(app: &App, d: &Draft) -> Result<(Option<u32>, String)> {
    let drafts = app.imap.ensure(Kind::Drafts).await?;
    let (raw, id) = mime::build_raw(&from_person(app), d, true)?;
    app.imap.append(&drafts, "(\\Draft \\Seen)", &raw).await?;
    let uid = app.imap.uid_search(&drafts, &format!("HEADER Message-ID {}", quote(&id))).await.ok().and_then(|v| v.first().copied());
    drop_draft(app, d.draft_uid).await;
    Ok((uid, drafts))
}
