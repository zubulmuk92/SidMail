import { AlertTriangle, BellRing, CalendarClock, Hourglass, Menu as MenuIcon, Paperclip, Pencil, Reply, Send, X } from 'lucide-react';
import { displayName } from '../lib/format';
import { formatWhen } from '../lib/schedule';
import type { Followup, OutboxJob } from '../types';
import { IconButton } from './ui';
import { t } from '../i18n';

interface Props {
  jobs: OutboxJob[];
  followups: Followup[];
  onSendNow: (job: OutboxJob) => void;
  onEdit: (job: OutboxJob) => void;
  onCancel: (job: OutboxJob) => void;
  /** Écrit une relance au destinataire resté silencieux. */
  onFollowUp: (f: Followup) => void;
  onDropFollowup: (f: Followup) => void;
  onMenu: () => void;
}

/** Messages en attente d'envoi (programmés ou dans leur délai d'annulation) et messages dont on attend une réponse. */
export function OutboxView({ jobs, followups, onSendNow, onEdit, onCancel, onFollowUp, onDropFollowup, onMenu }: Props) {
  return (
    <section className="list-pane">
      <header className="list-head">
        <div className="list-title">
          <IconButton icon={MenuIcon} label={t('Dossiers')} onClick={onMenu} className="only-narrow" />
          <h1>{t('Programmés')}</h1>
          <span className="muted count">{jobs.length}</span>
        </div>
        <p className="muted small list-note">{t("Ces messages partent à l'heure prévue, tant que SidMail est lancé sur ce PC.")}</p>
      </header>
      <div className="list-scroll">
        {!jobs.length && (
          <div className={followups.length ? 'empty empty-short' : 'empty'}>
            <span className="empty-icon"><CalendarClock size={26} /></span>
            <p>{t('Aucun envoi programmé')}</p>
          </div>
        )}
        <ul className="rows">
          {jobs.map((j) => (
            <li key={j.id} className="row outbox-row">
              <div className="row-main">
                <div className="row-top">
                  <span className="row-from">{t('À : ')}{[...j.to, ...j.cc, ...j.bcc].map(displayName).join(', ')}</span>
                  <span className={j.error ? 'row-date error-text' : 'row-date snooze-date'}>
                    {j.error ? <><AlertTriangle size={12} /> {t('Échec')}</> : <><CalendarClock size={12} /> {formatWhen(j.sendAt)}</>}
                  </span>
                </div>
                <div className="row-subject">{j.subject || t('(sans objet)')}</div>
                {j.error && <div className="row-snippet error-text">{j.error}</div>}
                {j.attachments.length > 0 && (
                  <div className="row-snippet"><Paperclip size={12} /> {j.attachments.join(', ')}</div>
                )}
              </div>
              <div className="outbox-actions">
                <IconButton icon={Send} label={j.error ? t('Réessayer maintenant') : t('Envoyer maintenant')} size={16} onClick={() => onSendNow(j)} />
                <IconButton icon={Pencil} label={t('Modifier (retire de la file)')} size={16} onClick={() => onEdit(j)} />
                <IconButton icon={X} label={t("Annuler l'envoi")} size={16} onClick={() => onCancel(j)} />
              </div>
            </li>
          ))}
        </ul>

        {followups.length > 0 && (
          <>
            <h2 className="list-section">{t('Relances')} <span className="muted count">{followups.length}</span></h2>
            <p className="muted small list-note list-note-in">{t("Messages envoyés dont tu attends une réponse. Ils disparaissent d'ici dès qu'on te répond.")}</p>
            <ul className="rows">
              {followups.map((f) => (
                <li key={f.id} className="row outbox-row">
                  <div className="row-main">
                    <div className="row-top">
                      <span className="row-from">{t('À : ')}{f.to.map(displayName).join(', ')}</span>
                      <span className={f.overdue ? 'row-date error-text' : 'row-date snooze-date'}>
                        {f.overdue ? <><BellRing size={12} /> {t('Pas de réponse')}</> : <><Hourglass size={12} /> {formatWhen(f.due)}</>}
                      </span>
                    </div>
                    <div className="row-subject">{f.subject || t('(sans objet)')}</div>
                    <div className="row-snippet">{t('Envoyé {when}', { when: formatWhen(f.sentAt) })}</div>
                  </div>
                  <div className="outbox-actions">
                    <IconButton icon={Reply} label={t('Relancer')} size={16} onClick={() => onFollowUp(f)} />
                    <IconButton icon={X} label={t('Ne plus suivre ce message')} size={16} onClick={() => onDropFollowup(f)} />
                  </div>
                </li>
              ))}
            </ul>
          </>
        )}
      </div>
    </section>
  );
}
