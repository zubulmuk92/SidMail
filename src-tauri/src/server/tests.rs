//! Test d'intégration du moteur contre un vrai serveur IMAP/SMTP jetable (GreenMail).
//!
//! Ignoré par défaut. Pour le lancer :
//!   docker run -d --name greenmail -p 3025:3025 -p 3143:3143 -p 3465:3465 -p 3993:3993 \
//!     -e GREENMAIL_OPTS="-Dgreenmail.setup.test.all -Dgreenmail.hostname=0.0.0.0 -Dgreenmail.users=test:secret@example.com" \
//!     greenmail/standalone:2.1.2
//!   SIDMAIL_IT=1 cargo test --lib server::tests -- --nocapture

use super::config::{Account, Security, Server};
use super::imap::{Imap, Kind};
use super::mime::{Draft, OutAttachment, Person};
use super::*;
use std::time::Duration;

fn account() -> Account {
    let host = std::env::var("SIDMAIL_IT_HOST").unwrap_or_else(|_| "127.0.0.1".into());
    Account {
        id: "it".into(),
        user: "test@example.com".into(),
        username: "test".into(), // GreenMail : identifiant = partie avant le @
        name: "Testeur".into(),
        imap: Server { host: host.clone(), port: 3993, security: Security::Tls },
        smtp: Server { host, port: 3465, security: Security::Tls },
        sent_copy: None,
        accept_invalid_certs: true, // certificat auto-signé de GreenMail
        provider: None,
        oauth: None,
        pass: "secret".into(),
    }
}

fn app() -> Arc<App> {
    let dir = std::env::temp_dir().join(format!("sidmail-it-{}", uuid::Uuid::new_v4()));
    std::env::set_var("SIDMAIL_DATA_DIR", &dir);
    Arc::new(App {
        id: "it".into(),
        imap: Imap::new(account()),
        cache: messages::Caches::new("it"),
        sent_copy: std::sync::Mutex::new(None),
        tasks: std::sync::Mutex::new(vec![]),
        settings: Arc::new(store::JsonStore::open("settings.json")),
        contacts: Arc::new(contacts::Contacts::new()),
        outbox: Arc::new(outbox::store()),
        snoozes: Arc::new(snooze::store()),
        followups: Arc::new(followups::store()),
        senders: senders::store("it"),
    })
}

fn me() -> Person {
    Person { name: "Testeur".into(), address: "test@example.com".into() }
}

/// Attend qu'une recherche dans un dossier trouve au moins un message.
async fn wait_for(app: &App, folder: &str, query: &str) -> Vec<u32> {
    for _ in 0..30 {
        if let Ok(found) = app.imap.uid_search(folder, query).await {
            if !found.is_empty() {
                return found;
            }
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    panic!("rien trouvé dans {folder} pour {query}");
}

#[tokio::test]
async fn full_cycle_against_greenmail() {
    if std::env::var("SIDMAIL_IT").is_err() {
        eprintln!("test d'intégration ignoré (SIDMAIL_IT non défini)");
        return;
    }
    let app = app();

    // Connexion et dossiers.
    let folders = app.imap.folders().await.expect("dossiers");
    assert!(folders.iter().any(|f| f.path == "INBOX"));
    mailer::test_smtp(&app.imap.account).await.expect("connexion SMTP");

    // Envoi avec accents et pièce jointe.
    let subject = "Réunion d'équipe : ordre du jour";
    let draft = Draft {
        to: vec![me()],
        subject: subject.into(),
        html: "<p>Bonjour, voici l'<b>ordre du jour</b> de la réunion.</p>".into(),
        attachments: vec![OutAttachment { filename: "note é.txt".into(), content_type: Some("text/plain".into()), content: "Y29udGVudQ==".into() }],
        ..Default::default()
    };
    mailer::send_now(&app, &draft).await.expect("envoi");

    // GreenMail ne range pas les envois : la copie dans Envoyés doit être détectée puis faite.
    assert_eq!(*app.sent_copy.lock().unwrap(), Some(true), "copie dans Envoyés");
    let sent = app.imap.ensure(Kind::Sent).await.unwrap();
    wait_for(&app, &sent, "ALL").await;

    // Réception, liste avec aperçu, recherche accentuée.
    let uids = wait_for(&app, "INBOX", &messages::criteria(&app.imap, "réunion", "")).await;
    let list = app.cache.list(&app.imap, "INBOX", 0, "", "").await.unwrap();
    let first = &list["messages"][0];
    assert_eq!(first["subject"], subject);
    assert!(first["snippet"].as_str().unwrap().contains("ordre du jour"), "aperçu : {first}");
    assert_eq!(first["hasAttachments"], true);

    // Lecture et pièce jointe.
    let msg = app.cache.read(&app.imap, "INBOX", uids[0]).await.unwrap();
    assert!(msg["html"].as_str().unwrap().contains("ordre du jour"));
    let att = app.cache.attachment(&app.imap, "INBOX", uids[0], 0).await.unwrap().expect("pièce jointe");
    assert_eq!(att.bytes, b"contenu");
    assert_eq!(att.filename, "note é.txt");

    // Réponse, puis conversation de deux messages.
    let reply = Draft {
        to: vec![me()],
        subject: format!("Re: {subject}"),
        html: "<p>Réponse</p>".into(),
        in_reply_to: msg["messageId"].as_str().map(String::from),
        references: Some(vec![msg["messageId"].as_str().unwrap().to_string()]),
        ..Default::default()
    };
    mailer::send_now(&app, &reply).await.expect("réponse");
    wait_for(&app, "INBOX", "SUBJECT \"Re:\"").await;
    let key = msg["messageId"].as_str().unwrap();
    let thread = app.cache.thread(&app.imap, key, &["INBOX".to_string()]).await.unwrap();
    assert!(thread.len() >= 2, "conversation : {} message(s)", thread.len());

    // Brouillon : enregistrement retrouvé par son identifiant, puis suppression.
    let (uid, drafts) = mailer::save_draft(&app, &Draft { subject: "Brouillon".into(), ..Default::default() }).await.unwrap();
    let uid = uid.expect("UID du brouillon");
    mailer::drop_draft(&app, Some(uid)).await;
    assert!(app.imap.uid_search(&drafts, "ALL").await.unwrap().is_empty());

    // Archivage (dossier créé à la volée) et corbeille.
    let archive = app.imap.ensure(Kind::Archive).await.unwrap();
    app.imap.move_to("INBOX", &[uids[0]], &archive).await.unwrap();
    wait_for(&app, &archive, "ALL").await;
    let trash = app.imap.ensure(Kind::Trash).await.unwrap();
    let archived = app.imap.uid_search(&archive, "ALL").await.unwrap();
    app.imap.move_to(&archive, &archived, &trash).await.unwrap();
    assert!(app.imap.uid_search(&archive, "ALL").await.unwrap().is_empty());

    // Rappel : le message part dans Rappels puis revient à sa place.
    let inbox = app.imap.uid_search("INBOX", "ALL").await.unwrap();
    snooze::snooze(&app, "INBOX", &inbox[..1], chrono::Utc::now().timestamp_millis() + 3_600_000).await.unwrap();
    let snoozed = app.imap.ensure(Kind::Snoozed).await.unwrap();
    let parked = wait_for(&app, &snoozed, "ALL").await;
    snooze::unsnooze(&app, &parked).await.unwrap();
    assert!(app.imap.uid_search(&snoozed, "ALL").await.unwrap().is_empty());

    // Règle appliquée après coup : compte d'abord, puis marque comme lu ce qui correspond.
    app.settings.update(|s| s.rules = vec![rules::Rule { id: "r".into(), enabled: true, subject: "réunion".into(), action: "read".into(), ..Default::default() }]);
    app.imap.store_flags("INBOX", &app.imap.uid_search("INBOX", "ALL").await.unwrap(), false, "\\Seen").await.unwrap();
    let matching = rules::run_on_inbox(&app, true).await.unwrap();
    assert!(matching >= 1, "règle : {matching} message(s)");
    assert!(!app.imap.uid_search("INBOX", "UNSEEN").await.unwrap().is_empty(), "le comptage ne modifie rien");
    assert_eq!(rules::run_on_inbox(&app, false).await.unwrap(), matching);
    assert_eq!(rules::run_on_inbox(&app, true).await.unwrap(), 0, "plus rien à traiter");
    app.settings.update(|s| s.rules.clear());

    // Conversation ignorée : un nouveau message du fil est marqué lu et archivé à l'arrivée.
    let muted = Draft { to: vec![me()], subject: "Fil bavard".into(), html: "<p>Premier</p>".into(), ..Default::default() };
    mailer::send_now(&app, &muted).await.unwrap();
    let first = wait_for(&app, "INBOX", "SUBJECT \"Fil bavard\"").await;
    let key = app.cache.summaries(&app.imap, "INBOX", &first).await.unwrap()[0].thread_key.clone();
    app.settings.update(|s| s.muted_threads = vec![serde_json::json!({ "key": key, "subject": "Fil bavard" })]);
    let quiet = rules::apply(&app, &first).await;
    assert_eq!(quiet, first, "message de la conversation ignorée traité en silence");
    assert!(app.imap.uid_search("INBOX", "SUBJECT \"Fil bavard\"").await.unwrap().is_empty(), "sorti de la boîte de réception");
    let archive = app.imap.ensure(Kind::Archive).await.unwrap();
    assert_eq!(app.imap.uid_search(&archive, "SEEN SUBJECT \"Fil bavard\"").await.unwrap().len(), 1, "archivé et lu");
    app.settings.update(|s| s.muted_threads.clear());

    // Grand ménage : une adresse qui en contient une autre n'est pas touchée (tous les messages viennent de test@example.com).
    let before = app.imap.uid_search("INBOX", "ALL").await.unwrap();
    assert!(!app.imap.uid_search("INBOX", "FROM \"est@example.com\"").await.unwrap().is_empty(), "le serveur, lui, répond « contient »");
    assert_eq!(senders::trash_all(&app, "est@example.com").await.unwrap(), 0);
    assert_eq!(app.imap.uid_search("INBOX", "ALL").await.unwrap(), before, "rien n'a bougé");
    assert_eq!(senders::exact_from(&app, &before, "TEST@example.com").await.unwrap().len(), before.len());
    assert!(senders::trash_all(&app, "@").await.is_err());

    // Relance : un envoi suivi est enregistré, et reconnu comme répondu dès qu'une réponse arrive.
    let tracked = Draft { to: vec![me()], subject: "Devis".into(), html: "<p>Alors ?</p>".into(), follow_up_days: Some(3), ..Default::default() };
    mailer::send_now(&app, &tracked).await.expect("envoi suivi");
    let item = app.followups.get().items.into_iter().next().expect("relance enregistrée");
    wait_for(&app, "INBOX", "SUBJECT \"Devis\"").await;
    assert!(!followups::answered(&app, &item.id).await.unwrap(), "pas encore de réponse");
    let answer = Draft { to: vec![me()], subject: "Re: Devis".into(), html: "<p>Oui</p>".into(), in_reply_to: Some(item.id.clone()), references: Some(vec![item.id.clone()]), ..Default::default() };
    mailer::send_now(&app, &answer).await.unwrap();
    wait_for(&app, "INBOX", "SUBJECT \"Re: Devis\"").await;
    assert!(followups::answered(&app, &item.id).await.unwrap(), "réponse reconnue");

    // Réponse à une invitation : le message iCalendar arrive chez l'organisateur.
    let ics = "BEGIN:VCALENDAR
METHOD:REQUEST
BEGIN:VEVENT
UID:it-1
SUMMARY:Point projet
DTSTART:20261203T140000Z
ORGANIZER:mailto:test@example.com
END:VEVENT
END:VCALENDAR";
    mailer::reply_invite(&app, ics, "ACCEPTED").await.expect("réponse à l'invitation");
    let got = wait_for(&app, "INBOX", "SUBJECT \"Point projet\"").await;
    let reply = app.cache.read(&app.imap, "INBOX", got[0]).await.unwrap();
    assert_eq!(reply["invite"]["uid"], "it-1", "invitation relue : {reply}");

    eprintln!("cycle complet OK ({} dossiers)", app.imap.folders().await.unwrap().len());
}
