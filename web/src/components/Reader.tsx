import { useEffect, useMemo, useRef, useState } from 'react';
import {
  AlarmClock, Archive, Ban, Bell, BellOff, Crown, Filter, Hourglass, KeyRound, Languages, Package, Receipt, Sparkles, StickyNote, CalendarDays, ChevronsDownUp, ChevronsUpDown, Printer, MapPin, ShieldCheck, ChevronLeft, ChevronRight, Code, Copy, Maximize2, Newspaper, PenSquare, Search, User, X, Moon, Send, Sun, ArrowLeft, Download, Eye, File, FileArchive, FileImage, FileText, FolderInput, Forward, ImageOff,
  Inbox, Mail, MailX, MoreHorizontal, OctagonAlert, Reply, ReplyAll, Star, Trash2, Undo2,
} from 'lucide-react';
import { ALL_MAIL, api, isMerged, UNIFIED } from '../api';
import type { ActOptions, ListAction } from '../hooks/useMailbox';
import { cx, displayName, fileSize, folderKind, folderLabel, fullAddress, isDarkTheme, longDate, shortDate, textToHtml } from '../lib/format';
import { misleadingLink, stripTrackers } from '../lib/privacy';
import { snoozePresets } from '../lib/schedule';
import type { ThreadRow } from '../lib/threads';
import type { Address, Attachment, Card, Category, Folder, Invite, Message, MessageSummary, Settings, SpecialFolders } from '../types';
import { useFeedback } from './feedback';
import { Avatar, IconButton, Menu, Spinner } from './ui';
import { locale, t, tn } from '../i18n';

export type ReplyMode = 'reply' | 'replyAll' | 'forward';

interface Props {
  folder: string;
  openUid: number;
  row: ThreadRow | null;
  fallback: MessageSummary | null;
  user: string;
  folders: Folder[];
  special: SpecialFolders;
  settings: Settings;
  onLoaded: (m: Message) => void;
  onSeen: (folder: string, uid: number) => void;
  onAction: (action: ListAction, opts?: ActOptions) => void;
  onReply: (m: Message, mode: ReplyMode) => void;
  onMailto: (to: Address, subject?: string) => void;
  onTrustSender: (address: string) => void;
  onBack: () => void;
  /** Réponse rapide en bas de conversation : envoie le texte tel quel. */
  onQuickReply: (m: Message, text: string) => Promise<void>;
  /** Ouvre la fenêtre de rédaction, avec un texte déjà commencé. */
  onExpandReply: (m: Message, text: string) => void;
  onToggleDarkMails: () => void;
  /** Affiche tous les messages de cet expéditeur. */
  onSearchSender: (address: string) => void;
  onSetSenderCategory: (address: string, category: Category) => void;
  /** Ses prochains messages iront directement à la corbeille. */
  onBlockSender: (address: string) => void;
  /** Ouvre les réglages sur une nouvelle règle pour cet expéditeur. */
  onCreateRule: (address: string) => void;
  /** Assistant activé (résumé de la conversation, réponse proposée). */
  assist: boolean;
  /** Ignore (ou cesse d'ignorer) la conversation : ses prochains messages seront archivés sans notification. */
  onMute: (key: string, subject: string) => void;
  /** Enregistre la note privée de la conversation (vide : supprimée). */
  onNote: (key: string, text: string) => void;
  /** Marque (ou démarque) cet expéditeur comme prioritaire. */
  onToggleVip: (address: string) => void;
}

export function Reader(props: Props) {
  const { folder, openUid, row, fallback, folders, special, settings } = props;
  const { pickDate, toast } = useFeedback();
  const [summary, setSummary] = useState<string | null>(null);
  const [summarizing, setSummarizing] = useState(false);
  const kind = folderKind(folder, special);
  const opened = row?.messages.find((m) => m.uid === openUid) ?? fallback;
  const noteKey = opened?.threadKey ?? '';
  const savedNote = settings.notes?.[noteKey] ?? '';
  const [note, setNote] = useState(savedNote);
  const [noteOpen, setNoteOpen] = useState(!!savedNote);
  const muted = !!settings.mutedThreads?.some((m) => m.key === noteKey);

  // Base immédiate (messages du fil déjà dans la liste), complétée par le fil complet du serveur.
  const base = useMemo(() => (row ? [...row.messages].reverse() : opened ? [opened] : []), [row, opened]);
  const [thread, setThread] = useState<MessageSummary[]>(base);
  const [loadingThread, setLoadingThread] = useState(false);
  const threadKey = opened?.threadKey;

  useEffect(() => {
    setThread(base);
    if (!settings.conversations || !threadKey || threadKey.startsWith('uid:')) return;
    let cancelled = false;
    setLoadingThread(true);
    api.thread(folder, threadKey, opened?.account, isMerged(folder) ? opened?.folder : undefined)
      .then((list) => {
        if (cancelled || !list.length) return;
        const hasOpened = list.some((m) => m.uid === openUid);
        setThread(hasOpened || !opened ? list : [...list, opened].sort((a, b) => +new Date(a.date || 0) - +new Date(b.date || 0)));
      })
      .catch(() => { /* on garde la base */ })
      .finally(() => { if (!cancelled) setLoadingThread(false); });
    return () => { cancelled = true; };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [folder, openUid, threadKey, settings.conversations]);

  if (!opened) return <section className="reader"><div className="empty"><Spinner size={24} /></div></section>;

  const last = thread[thread.length - 1];
  const subject = opened.subject;
  const flagged = row ? row.flagged : opened.flagged;
  const unified = folder === UNIFIED;
  const moveTargets = unified ? [] : folders.filter((f) => f.selectable && f.path !== folder);

  const snooze = async () => {
    const until = await pickDate({ title: t('Me le rappeler…'), presets: snoozePresets(), confirmLabel: t('Programmer le rappel') });
    if (until) props.onAction('snooze', { until });
  };

  return (
    <section className="reader">
      <div className="reader-bar">
        <IconButton icon={ArrowLeft} label={t('Retour à la liste')} onClick={props.onBack} className="only-narrow" />
        {kind !== 'archive' && <IconButton icon={Archive} label={t('Archiver (E)')} onClick={() => props.onAction('archive')} />}
        <IconButton icon={Trash2} label={t('Supprimer (Suppr)')} onClick={() => props.onAction('delete')} />
        {kind === 'snoozed'
          ? <IconButton icon={Undo2} label={t('Remettre à sa place')} onClick={() => props.onAction('unsnooze')} />
          : <IconButton icon={AlarmClock} label={t('Me le rappeler (H)')} onClick={snooze} />}
        {!unified && (
          <Menu
            trigger={(open) => <IconButton icon={FolderInput} label={t('Déplacer vers…')} onClick={open} />}
            items={moveTargets.map((f) => ({ label: folderLabel(f, special), onSelect: () => props.onAction('move', { to: f.path, toLabel: folderLabel(f, special) }) }))}
            align="left"
          />
        )}
        <span className="bar-sep" />
        <IconButton icon={Mail} label={t('Marquer comme non lu (U)')} onClick={() => props.onAction('unread')} />
        {kind === 'junk'
          ? <IconButton icon={Inbox} label={t('Pas un spam')} onClick={() => props.onAction('notspam')} />
          : <IconButton icon={OctagonAlert} label={t('Signaler comme spam')} onClick={() => props.onAction('spam')} />}
        {noteKey && !noteKey.startsWith('uid:') && <IconButton icon={StickyNote} label={t('Note privée')} active={noteOpen} onClick={() => setNoteOpen((o) => !o || !!note)} />}
        {noteKey && !noteKey.startsWith('uid:') && (
          <IconButton icon={BellOff} label={muted ? t('Ne plus ignorer la conversation') : t('Ignorer la conversation')} active={muted} onClick={() => props.onMute(noteKey, opened?.subject ?? '')} />
        )}
        <span className="spacer" />
        {loadingThread && <Spinner size={14} />}
        {props.assist && (summarizing
          ? <span className="icon-btn"><Spinner size={15} /></span>
          : (
            <IconButton icon={Sparkles} label={t('Résumer la conversation')} onClick={async () => {
              setSummarizing(true);
              try { setSummary((await api.summarize(thread, opened?.account)).text); } catch (e) { toast((e as Error).message, { tone: 'error', duration: 8000 }); } finally { setSummarizing(false); }
            }} />
          ))}
        {isDarkTheme() && (
          <IconButton icon={settings.darkMails === false ? Moon : Sun} label={settings.darkMails === false ? t('Assombrir les mails') : t('Afficher les mails sur fond clair')} onClick={props.onToggleDarkMails} />
        )}
      </div>

      <div className="reader-scroll">
        <div className="reader-head">
          <h2 className="reader-subject">{subject}</h2>
          {thread.length > 1 && <span className="thread-pill">{t('{n} messages', { n: thread.length })}</span>}
          <button
            type="button"
            className={cx('star star-lg', flagged && 'on')}
            aria-label={flagged ? t('Ne plus suivre') : t('Suivre')}
            onClick={() => props.onAction(flagged ? 'unflag' : 'flag')}
          >
            <Star size={20} strokeWidth={1.8} />
          </button>
        </div>

        {muted && <p className="notice muted-notice"><BellOff size={14} /> {t('Conversation ignorée : ses prochains messages seront archivés sans notification.')}</p>}
        {noteOpen && (
          <textarea
            className="thread-note"
            rows={Math.min(6, Math.max(2, note.split('\n').length))}
            placeholder={t('Note privée sur cette conversation (visible de toi seul, gardée sur ce PC)…')}
            aria-label={t('Note privée')}
            value={note}
            onChange={(e) => setNote(e.target.value)}
            onBlur={() => { if (note.trim() !== savedNote) props.onNote(noteKey, note.trim()); if (!note.trim()) setNoteOpen(false); }}
            onKeyDown={(e) => { if (e.key === 'Escape') { e.stopPropagation(); e.currentTarget.blur(); } }}
          />
        )}
        {summary && (
          <div className="summary" role="status">
            <div className="summary-head"><Sparkles size={14} /> {t('Résumé')}<span className="spacer" /><IconButton icon={X} label={t('Fermer')} size={14} onClick={() => setSummary(null)} /></div>
            {summary.split('\n').filter((l) => l.trim()).map((l, i) => <p key={i}>{l}</p>)}
          </div>
        )}

        <Thread {...props} thread={thread} last={last} />
      </div>
    </section>
  );
}

/** Conversation : messages repliés par défaut, sauf le dernier, les non lus et celui qu'on a ouvert. */
function Thread(props: Props & { thread: MessageSummary[]; last: MessageSummary }) {
  const { thread, last, openUid, folder } = props;
  const keyOf = (m: MessageSummary) => `${m.folder}:${m.uid}`;
  const [expanded, setExpanded] = useState<Set<string>>(new Set());
  const [showAll, setShowAll] = useState(false);

  useEffect(() => {
    setExpanded(new Set(thread.filter((m) => m === last || !m.seen || (m.uid === openUid && (m.folder === folder || isMerged(folder)))).map(keyOf)));
    setShowAll(thread.length <= 5);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [thread]);

  const toggle = (m: MessageSummary) => setExpanded((s) => {
    const n = new Set(s);
    if (n.has(keyOf(m))) n.delete(keyOf(m)); else n.add(keyOf(m));
    return n;
  });

  // Fil long : on regroupe les anciens messages repliés derrière une seule ligne.
  const hidden = showAll ? [] : thread.slice(1, -2).filter((m) => !expanded.has(keyOf(m)));
  const allOpen = thread.every((m) => expanded.has(keyOf(m)));
  return (
    <div className="thread">
      {thread.length > 2 && (
        <button type="button" className="link-btn muted thread-toggle" onClick={() => { setShowAll(true); setExpanded(allOpen ? new Set([keyOf(last)]) : new Set(thread.map(keyOf))); }}>
          {allOpen ? <><ChevronsDownUp size={14} /> {t('Tout replier')}</> : <><ChevronsUpDown size={14} /> {t('Tout déplier')}</>}
        </button>
      )}
      {thread.map((m, i) => {
        if (hidden.includes(m)) {
          return hidden[0] === m ? (
            <button key="more" type="button" className="thread-more" onClick={() => setShowAll(true)}>
              {t('{n} messages plus anciens', { n: hidden.length }).split(String(hidden.length)).map((part, i) => (i === 0 ? <span key={i} className="thread-more-count">{hidden.length}</span> : part))}
            </button>
          ) : null;
        }
        return (
          <MessageCard
            key={keyOf(m)}
            {...props}
            summary={m}
            expanded={expanded.has(keyOf(m))}
            isLast={i === thread.length - 1}
            onToggle={() => toggle(m)}
          />
        );
      })}
    </div>
  );
}

interface CardProps extends Props {
  thread: MessageSummary[];
  summary: MessageSummary;
  expanded: boolean;
  isLast: boolean;
  onToggle: () => void;
}

function MessageCard(props: CardProps) {
  const { summary, expanded, isLast, settings, special } = props;
  const { toast } = useFeedback();
  const [msg, setMsg] = useState<Message | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [showDetails, setShowDetails] = useState(false);
  const [allowRemote, setAllowRemote] = useState(false);
  const [translation, setTranslation] = useState<string | null>(null);
  const [translating, setTranslating] = useState(false);
  // Pixels espions : retirés du contenu dans tous les cas, et comptés.
  const cleaned = useMemo(() => (msg?.html ? stripTrackers(msg.html) : { html: '', trackers: 0 }), [msg]);

  useEffect(() => {
    if (!expanded || msg) return;
    let cancelled = false;
    api.message(summary.folder, summary.uid)
      .then((m) => {
        if (cancelled) return;
        setMsg(m);
        if (!summary.seen) {
          // La lecture ne marque plus rien côté serveur (préchargement) : c'est l'ouverture qui le fait.
          api.action(summary.folder, [summary.uid], 'read').catch(() => {});
          props.onSeen(summary.folder, summary.uid);
        }
        if (isLast) props.onLoaded(m);
      })
      .catch((e) => { if (!cancelled) setError(e.message); });
    return () => { cancelled = true; };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [expanded, summary.folder, summary.uid]);

  const fromMe = summary.from?.address.toLowerCase() === props.user.toLowerCase();
  const otherFolder = props.folder === ALL_MAIL ? summary.folder !== 'INBOX' : summary.folder !== (props.folder === UNIFIED ? 'INBOX' : props.folder);

  if (!expanded) {
    return (
      <button type="button" className={cx('card card-collapsed', !summary.seen && 'unread')} onClick={props.onToggle}>
        <Avatar address={summary.from} size={32} />
        <span className="card-name">{fromMe ? t('Moi') : displayName(summary.from)}</span>
        <span className="card-snippet">{summary.snippet}</span>
        <span className="card-date">{shortDate(summary.date)}</span>
      </button>
    );
  }

  const trusted = !!msg?.from && settings.trustedSenders.includes(msg.from.address.toLowerCase());
  const remoteOk = allowRemote || trusted;
  const recipients = msg ? [...msg.to, ...msg.cc] : [...summary.to, ...summary.cc];
  const names = recipients.map((a) => (a.address.toLowerCase() === props.user.toLowerCase() ? t('moi') : displayName(a)));
  const recipientSummary = names.length > 3 ? tn(names.length - 3, '{list} et {n} autre', '{list} et {n} autres', { list: names.slice(0, 3).join(', ') }) : names.join(', ');

  const unsubscribe = () => {
    if (!msg?.unsubscribe) return;
    if (msg.unsubscribe.startsWith('mailto:')) {
      const [address, query] = msg.unsubscribe.slice(7).split('?');
      props.onMailto({ name: '', address: decodeURIComponent(address) }, new URLSearchParams(query || '').get('subject') || 'unsubscribe');
    } else {
      window.open(msg.unsubscribe, '_blank', 'noopener');
    }
  };

  return (
    <article className="card">
      <header className="card-head" onClick={(e) => { if (!(e.target as HTMLElement).closest('button, a')) props.onToggle(); }}>
        <Avatar address={summary.from} size={40} />
        <div className="sender-main">
          <div className="sender-line">
            <strong>{fromMe ? t('Moi') : displayName(summary.from)}</strong>
            {summary.from && <span className="muted">{summary.from.address}</span>}
            {otherFolder && <span className="folder-tag">{folderLabel({ path: summary.folder, name: summary.folder }, special)}</span>}
          </div>
          <button type="button" className="link-btn muted" onClick={() => setShowDetails((s) => !s)}>
            {t('à {names}', { names: recipientSummary || t('(aucun destinataire)') })} ▾
          </button>
        </div>
        <span className="muted sender-date" title={longDate(summary.date)}>{shortDate(summary.date)}</span>
        {msg && (
          <div className="card-actions">
            <IconButton icon={Reply} label={t('Répondre')} size={16} onClick={() => props.onReply(msg, 'reply')} />
            <Menu
              trigger={(open) => <IconButton icon={MoreHorizontal} label={t('Plus')} size={16} onClick={open} />}
              items={[
                { label: t('Répondre à tous'), icon: ReplyAll, onSelect: () => props.onReply(msg, 'replyAll') },
                { label: t('Transférer'), icon: Forward, onSelect: () => props.onReply(msg, 'forward') },
                ...(props.assist ? [{
                  label: t('Traduire'), icon: Languages, disabled: translating, onSelect: async () => {
                    setTranslating(true);
                    try { setTranslation((await api.translate(msg)).text); } catch (e) { toast((e as Error).message, { tone: 'error', duration: 8000 }); } finally { setTranslating(false); }
                  },
                }] : []),
                ...(msg.from ? [
                  'sep' as const,
                  { label: t('Voir tous ses messages'), icon: Search, onSelect: () => props.onSearchSender(msg.from!.address) },
                  { label: t('Lui écrire'), icon: PenSquare, onSelect: () => props.onMailto(msg.from!) },
                  { label: t("Copier l'adresse"), icon: Copy, onSelect: () => { navigator.clipboard.writeText(msg.from!.address).then(() => toast(t('Adresse copiée'))).catch(() => {}); } },
                  'sep' as const,
                  { label: t('Toujours classer dans Personnes'), icon: User, onSelect: () => props.onSetSenderCategory(msg.from!.address, 'person') },
                  { label: t('Toujours classer dans Newsletters'), icon: Newspaper, onSelect: () => props.onSetSenderCategory(msg.from!.address, 'newsletter') },
                  { label: t('Toujours classer dans Notifications'), icon: Bell, onSelect: () => props.onSetSenderCategory(msg.from!.address, 'notification') },
                  { label: settings.vips?.includes(msg.from.address.toLowerCase()) ? t('Ne plus traiter comme prioritaire') : t('Expéditeur prioritaire'), icon: Crown, onSelect: () => props.onToggleVip(msg.from!.address) },
                  { label: t('Créer une règle pour cet expéditeur…'), icon: Filter, onSelect: () => props.onCreateRule(msg.from!.address) },
                  { label: t('Bloquer cet expéditeur'), icon: Ban, danger: true, onSelect: () => props.onBlockSender(msg.from!.address) },
                ] : []),
                'sep' as const,
                { label: t('Télécharger le message (.eml)'), icon: Download, onSelect: () => { const a = document.createElement('a'); a.href = api.rawUrl(msg.folder, msg.uid, true, msg.account); a.download = 'message.eml'; a.click(); } },
                { label: t('Imprimer'), icon: Printer, onSelect: () => printMessage(msg, cleaned.html, remoteOk) },
                { label: t("Voir l'original"), icon: Code, onSelect: () => window.open(api.rawUrl(msg.folder, msg.uid, false, msg.account), '_blank') },
              ]}
            />
          </div>
        )}
      </header>

      {showDetails && msg && (
        <dl className="details">
          <dt>{t('De')}</dt><dd>{msg.from ? fullAddress(msg.from) : ''}</dd>
          {msg.replyTo && msg.replyTo.address !== msg.from?.address && <><dt>{t('Répondre à')}</dt><dd>{fullAddress(msg.replyTo)}</dd></>}
          <dt>{t('À')}</dt><dd>{msg.to.map(fullAddress).join(', ')}</dd>
          {msg.cc.length > 0 && <><dt>{t('Cc')}</dt><dd>{msg.cc.map(fullAddress).join(', ')}</dd></>}
          {msg.bcc.length > 0 && <><dt>{t('Cci')}</dt><dd>{msg.bcc.map(fullAddress).join(', ')}</dd></>}
          <dt>{t('Date')}</dt><dd>{longDate(msg.date)}</dd>
        </dl>
      )}

      {error && <p className="muted">Impossible d'afficher ce message : {error}</p>}
      {!msg && !error && <div className="card-loading"><Spinner size={18} /></div>}

      {msg && (
        <>
          {msg.invite && <InviteCard msg={msg} invite={msg.invite} user={props.user} />}
          <Insights msg={msg} snoozed={folderKind(props.folder, special) === 'snoozed'} onRemind={(until) => props.onAction('snooze', { until })} />

          {(msg.unsubscribe || cleaned.trackers > 0 || (msg.hasRemoteContent && !remoteOk)) && (
            <div className="notices">
              {msg.hasRemoteContent && !remoteOk && (
                <div className="notice">
                  <ImageOff size={15} />
                  <span>{t('Images distantes masquées pour protéger ta vie privée.')}</span>
                  <button type="button" className="link-btn" onClick={() => setAllowRemote(true)}>{t('Afficher')}</button>
                  {msg.from && (
                    <button type="button" className="link-btn" onClick={() => props.onTrustSender(msg.from!.address.toLowerCase())}>
                      {t('Toujours pour cet expéditeur')}
                    </button>
                  )}
                </div>
              )}
              {cleaned.trackers > 0 && (
                <span className="pill pill-shield" title={t('Images invisibles servant à savoir si et quand tu ouvres le message. Elles ont été retirées.')}>
                  <ShieldCheck size={14} /> {tn(cleaned.trackers, '{n} traceur bloqué', '{n} traceurs bloqués')}
                </span>
              )}
              {msg.unsubscribe && <button type="button" className="pill" onClick={unsubscribe}><MailX size={14} /> {t('Se désabonner')}</button>}
            </div>
          )}

          {translating && <div className="card-loading"><Spinner size={16} /></div>}
          {translation && (
            <div className="summary" role="status">
              <div className="summary-head"><Languages size={14} /> {t('Traduction')}<span className="spacer" /><IconButton icon={X} label={t('Fermer')} size={14} onClick={() => setTranslation(null)} /></div>
              {translation.split('\n').filter((l) => l.trim()).map((l, i) => <p key={i}>{l}</p>)}
            </div>
          )}

          {msg.attachments.some((x) => x.index !== msg.invite?.index) && <Attachments msg={msg} />}

          <MailFrame message={msg} html={cleaned.html} allowRemote={remoteOk} dark={settings.darkMails !== false && isDarkTheme()} onMailto={(a) => props.onMailto(a)} />

          {isLast && (
            <QuickReply msg={msg} onSend={props.onQuickReply} onExpand={props.onExpandReply}
              onSuggest={props.assist ? async (hint) => (await api.suggestReply(props.thread, hint, msg.account)).text : undefined} />
          )}
          {isLast && (
            <div className="reply-row">
              <button type="button" className="btn" onClick={() => props.onReply(msg, 'reply')}><Reply size={16} /> {t('Répondre')}</button>
              {recipients.length > 1 && <button type="button" className="btn" onClick={() => props.onReply(msg, 'replyAll')}><ReplyAll size={16} /> {t('Répondre à tous')}</button>}
              <button type="button" className="btn" onClick={() => props.onReply(msg, 'forward')}><Forward size={16} /> {t('Transférer')}</button>
            </div>
          )}
        </>
      )}
    </article>
  );
}

/** Formats affichables dans l'app sans risque (les autres sont seulement téléchargeables). */
const canPreview = (a: Attachment) => /^image\/(png|jpe?g|gif|webp|bmp)$|^application\/pdf$|^text\/plain$/i.test(a.contentType);

function Attachments({ msg }: { msg: Message }) {
  const [viewing, setViewing] = useState<number | null>(null);
  const previewable = msg.attachments.filter(canPreview);
  return (
    <div className="attachments">
      {msg.attachments.filter((x) => x.index !== msg.invite?.index).map((a) => {
        const Icon = a.contentType.startsWith('image/') ? FileImage
          : /zip|rar|7z|tar|gzip/.test(a.contentType) ? FileArchive
            : /pdf|text|word|document|sheet|presentation/.test(a.contentType) ? FileText : File;
        const preview = canPreview(a);
        const isImage = preview && a.contentType.startsWith('image/') && a.size < 8 * 1024 * 1024;
        return (
          <div key={a.index} className={cx('attachment', preview && 'clickable')} onClick={() => preview && setViewing(previewable.indexOf(a))}>
            {isImage
              ? <img className="attachment-thumb" src={api.attachmentUrl(msg.folder, msg.uid, a.index, true, msg.account)} alt="" loading="lazy" />
              : <span className="attachment-icon"><Icon size={20} strokeWidth={1.6} /></span>}
            <div className="attachment-info">
              <span className="attachment-name" title={a.filename}>{a.filename}</span>
              <span className="muted">{fileSize(a.size)}</span>
            </div>
            {preview && <span className="icon-btn icon-btn-sm" title={t('Aperçu')}><Eye size={15} /></span>}
            <a className="icon-btn icon-btn-sm" title={t('Télécharger')} href={api.attachmentUrl(msg.folder, msg.uid, a.index, false, msg.account)} download={a.filename} onClick={(e) => e.stopPropagation()}><Download size={15} /></a>
          </div>
        );
      })}
      {viewing !== null && <Viewer msg={msg} items={previewable} start={viewing} onClose={() => setViewing(null)} />}
    </div>
  );
}

/** Visionneuse de pièces jointes : images, PDF et texte, avec navigation au clavier. */
function Viewer({ msg, items, start, onClose }: { msg: Message; items: Attachment[]; start: number; onClose: () => void }) {
  const ref = useRef<HTMLDialogElement>(null);
  const [index, setIndex] = useState(start);
  useEffect(() => { ref.current?.showModal(); }, []);
  const item = items[index];
  const url = api.attachmentUrl(msg.folder, msg.uid, item.index, true, msg.account);
  const step = (d: number) => setIndex((i) => (i + d + items.length) % items.length);
  return (
    <dialog
      ref={ref}
      className="viewer"
      onCancel={(e) => { e.preventDefault(); onClose(); }}
      onClick={(e) => { if (e.target === ref.current || (e.target as HTMLElement).classList.contains('viewer-stage')) onClose(); }}
      onKeyDown={(e) => { if (e.key === 'ArrowRight') step(1); if (e.key === 'ArrowLeft') step(-1); }}
    >
      <header className="viewer-bar">
        <span className="viewer-name">{item.filename}</span>
        <span className="muted">{fileSize(item.size)}{items.length > 1 ? ` · ${index + 1} / ${items.length}` : ''}</span>
        <span className="spacer" />
        <a className="icon-btn" title={t('Télécharger')} href={api.attachmentUrl(msg.folder, msg.uid, item.index, false, msg.account)} download={item.filename}><Download size={18} /></a>
        <IconButton icon={X} label={t('Fermer')} onClick={onClose} />
      </header>
      <div className="viewer-stage">
        {items.length > 1 && <button type="button" className="viewer-nav prev" aria-label={t('Précédent')} onClick={() => step(-1)}><ChevronLeft size={26} /></button>}
        {item.contentType.startsWith('image/')
          ? <img key={url} className="viewer-image" src={url} alt={item.filename} />
          : <iframe key={url} className="viewer-doc" src={url} title={item.filename} />}
        {items.length > 1 && <button type="button" className="viewer-nav next" aria-label={t('Suivant')} onClick={() => step(1)}><ChevronRight size={26} /></button>}
      </div>
    </dialog>
  );
}

const FRAME_CSS = `
  html { overflow-x: auto; overflow-y: hidden; }
  body { margin: 0; padding: 18px 20px; font: 14.5px/1.6 "Inter Variable", "Segoe UI", system-ui, sans-serif; color: #1f2328; word-wrap: break-word; }
  img { max-width: 100%; height: auto; }
  blockquote { margin: 0 0 0 4px; padding-left: 12px; border-left: 3px solid #d0d7de; color: #57606a; }
  pre { white-space: pre-wrap; }
  a { color: #4f46e5; }
  .plain { white-space: pre-wrap; }
`;

// Thème sombre. Texte brut : simples couleurs claires. HTML : inversion des couleurs, images remises à l'endroit.
const DARK_PLAIN_CSS = `
  body { color: #e4e4e9; }
  a { color: #a5b4fc; }
  blockquote { border-left-color: #3a3a42; color: #a8a8b3; }
`;
const DARK_HTML_CSS = `
  /* Le fond du cadre reste sombre ; seul le contenu est inversé (un fond posé sur body ne serait pas inversé). */
  html { background: #151517; }
  body { filter: invert(1) hue-rotate(180deg); }
  img, video, picture, svg, [background], [style*="background-image"] { filter: invert(1) hue-rotate(180deg); }
`;

/** Corps du message dans un cadre isolé : aucun script, images distantes bloquées par défaut. */
function MailFrame({ message, html, allowRemote, dark, onMailto }: { message: Message; html: string; allowRemote: boolean; dark: boolean; onMailto: (a: Address) => void }) {
  const ref = useRef<HTMLIFrameElement>(null);
  const [height, setHeight] = useState(120);
  /** Lien survolé : sa vraie destination, et le domaine affiché s'il est trompeur. */
  const [hovered, setHovered] = useState<{ href: string; shown: string | null } | null>(null);

  const srcDoc = useMemo(() => {
    let body = html || `<div class="plain">${textToHtml(message.text)}</div>`;
    for (const [cid, data] of Object.entries(message.inline)) body = body.split(`cid:${cid}`).join(data);
    const remote = allowRemote ? ' https: http:' : '';
    const csp = `default-src 'none'; img-src data:${remote}; style-src 'unsafe-inline'${remote}; font-src data:${remote}; media-src data:`;
    return `<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="${csp}"><base target="_blank"><style>${FRAME_CSS}${dark ? (message.html ? DARK_HTML_CSS : DARK_PLAIN_CSS) : ''}</style></head><body>${body}</body></html>`;
  }, [message, html, allowRemote, dark]);

  const onLoad = () => {
    const doc = ref.current?.contentDocument;
    if (!doc) return;
    const measure = () => setHeight(Math.max(doc.documentElement.scrollHeight, doc.body?.scrollHeight || 0) + 4);
    measure();
    new ResizeObserver(measure).observe(doc.body);
    doc.querySelectorAll('img').forEach((img) => img.addEventListener('load', measure));
    // Destination réelle des liens, affichée au survol comme dans un navigateur.
    doc.addEventListener('mouseover', (e) => {
      const a = (e.target as Element).closest?.('a[href]') as HTMLAnchorElement | null;
      if (!a || !/^https?:/i.test(a.href)) { setHovered(null); return; }
      setHovered({ href: a.href, shown: misleadingLink(a.textContent || '', a.href) });
    });
    doc.addEventListener('mouseleave', () => setHovered(null));
    doc.addEventListener('click', (e) => {
      const link = (e.target as Element).closest?.('a[href^="mailto:"]') as HTMLAnchorElement | null;
      if (!link) return;
      e.preventDefault();
      onMailto({ name: '', address: decodeURIComponent(link.href.slice(7).split('?')[0]) });
    });
  };

  return (
    <>
    {hovered && (
      <div className={cx('link-preview', hovered.shown && 'warn')} role="status">
        {hovered.shown && <strong>{t('Attention : ce lien affiche {shown} mais mène ailleurs.', { shown: hovered.shown })} </strong>}
        <span>{hovered.href}</span>
      </div>
    )}
    <iframe
      ref={ref}
      className={cx('mail-frame', dark && 'mail-frame-dark')}
      title={t('Contenu du message')}
      sandbox="allow-same-origin allow-popups allow-popups-to-escape-sandbox"
      srcDoc={srcDoc}
      onLoad={onLoad}
      onMouseLeave={() => setHovered(null)}
      style={{ height }}
    />
    </>
  );
}

/** Réponse rapide : un champ en bas de la conversation, sans ouvrir la fenêtre de rédaction. */
function QuickReply({ msg, onSend, onExpand, onSuggest }: {
  msg: Message;
  onSend: (m: Message, text: string) => Promise<void>;
  onExpand: (m: Message, text: string) => void;
  /** Assistant : propose une réponse ; ce qui est déjà écrit sert de consigne ("accepte poliment"). */
  onSuggest?: (hint: string) => Promise<string>;
}) {
  const { toast } = useFeedback();
  const [text, setText] = useState('');
  const [busy, setBusy] = useState(false);
  const [suggesting, setSuggesting] = useState(false);
  const suggest = async () => {
    if (!onSuggest || suggesting) return;
    setSuggesting(true);
    try { setText(await onSuggest(text)); } catch (e) { toast((e as Error).message, { tone: 'error', duration: 8000 }); } finally { setSuggesting(false); }
  };
  const send = async () => {
    if (!text.trim() || busy) return;
    setBusy(true);
    try {
      await onSend(msg, text);
      setText('');
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className={cx('quick-reply', text && 'active', onSuggest && 'with-suggest')}>
      {onSuggest && (
        <button type="button" className="suggest-btn" disabled={suggesting} onClick={suggest}
          title={t('Propose une réponse. Écris d\'abord une consigne (« accepte poliment ») pour l\'orienter.')}>
          {suggesting ? <Spinner size={13} /> : <Sparkles size={13} />} {t('Proposer une réponse')}
        </button>
      )}
      <textarea
        rows={text ? Math.min(10, Math.max(3, text.split('\n').length + 1)) : 1}
        placeholder={t('Répondre à {name}…', { name: displayName(msg.replyTo || msg.from) })}
        aria-label={t('Réponse rapide')}
        value={text}
        onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => {
          if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') { e.preventDefault(); send(); }
          if (e.key === 'Escape') { e.stopPropagation(); e.currentTarget.blur(); }
        }}
      />
      {text && (
        <div className="quick-actions">
          <button type="button" className="btn btn-primary" onClick={send} disabled={busy}>
            {busy ? <Spinner size={15} /> : <Send size={15} />} {t('Envoyer')}
          </button>
          <span className="muted small">Ctrl + {t('Entrée')}</span>
          <span className="spacer" />
          <IconButton icon={Maximize2} label={t('Ouvrir dans la fenêtre de rédaction')} size={16} onClick={() => { onExpand(msg, text); setText(''); }} />
        </div>
      )}
    </div>
  );
}

/** Date iCalendar ("20261203T140000", "…Z" ou "20261203") vers une date et l'indication "journée entière". */
function parseIcsDate(v: string): { date: Date; allDay: boolean } | null {
  const m = v.match(/^(\d{4})(\d{2})(\d{2})(?:T(\d{2})(\d{2})(\d{2})?(Z)?)?/);
  if (!m) return null;
  const [y, mo, d, h, mi] = [m[1], m[2], m[3], m[4] ?? '0', m[5] ?? '0'].map(Number);
  if (m[4] === undefined) return { date: new Date(y, mo - 1, d), allDay: true };
  // Sans "Z", l'heure est prise comme heure locale (le fuseau précisé dans l'invitation n'est pas converti).
  return { date: m[7] ? new Date(Date.UTC(y, mo - 1, d, h, mi)) : new Date(y, mo - 1, d, h, mi), allDay: false };
}

/** Ce que le message contient d'utile en un coup d'œil : échéance, code de connexion, colis, facture. */
function Insights({ msg, snoozed, onRemind }: { msg: Message; snoozed: boolean; onRemind: (until: number) => void }) {
  const { toast } = useFeedback();
  const cards = msg.cards ?? [];
  if (!msg.deadline && !cards.length) return null;
  const due = msg.deadline ? new Date(`${msg.deadline}T08:00`) : null;
  const card = (c: Card, i: number) => {
    if (c.kind === 'code') {
      return (
        <div key={i} className="insight">
          <KeyRound size={16} />
          <span>{t('Code de connexion')}</span>
          <strong className="insight-code">{c.value}</strong>
          <button type="button" className="btn" onClick={() => navigator.clipboard.writeText(c.value.replace(/[\s-]/g, '')).then(() => toast(t('Code copié'))).catch(() => {})}>{t('Copier')}</button>
        </div>
      );
    }
    if (c.kind === 'parcel') {
      return (
        <div key={i} className="insight">
          <Package size={16} />
          <span>{t('Colis {carrier}', { carrier: c.carrier })}</span>
          <strong>{c.number}</strong>
          <button type="button" className="btn" onClick={() => window.open(c.url, '_blank', 'noopener')}>{t('Suivre le colis')}</button>
        </div>
      );
    }
    return (
      <div key={i} className="insight">
        <Receipt size={16} />
        <span>{t('Montant')}</span>
        <strong>{c.amount}</strong>
      </div>
    );
  };
  return (
    <div className="insights">
      {due && (
        <div className="insight insight-due">
          <Hourglass size={16} />
          <span>{t('Échéance')}</span>
          <strong>{due.toLocaleDateString(locale(), { weekday: 'long', day: 'numeric', month: 'long' })}</strong>
          {!snoozed && due.getTime() > Date.now() && <button type="button" className="btn" onClick={() => onRemind(due.getTime())}>{t('Me le rappeler ce jour-là')}</button>}
        </div>
      )}
      {cards.map(card)}
    </div>
  );
}

const RSVP = ['accepted', 'tentative', 'declined'] as const;

function InviteCard({ msg, invite, user }: { msg: Message; invite: Invite; user: string }) {
  const { toast } = useFeedback();
  // La réponse donnée est retenue sur ce PC, pour la retrouver en rouvrant le message.
  const rsvpKey = `sidmail.rsvp.${invite.uid}`;
  const [answer, setAnswer] = useState<string | null>(() => { try { return localStorage.getItem(rsvpKey); } catch { return null; } });
  const [busy, setBusy] = useState(false);
  const respond = async (response: (typeof RSVP)[number]) => {
    setBusy(true);
    try {
      await api.inviteReply(msg, invite.index, response);
      setAnswer(response);
      try { localStorage.setItem(rsvpKey, response); } catch { /* non conservé */ }
      toast(t('Réponse envoyée à {name}', { name: invite.organizer || invite.organizerEmail || '' }));
    } catch (e) {
      toast((e as Error).message, { tone: 'error' });
    } finally {
      setBusy(false);
    }
  };
  const canReply = !!invite.request && !invite.cancelled && invite.organizerEmail !== user.toLowerCase();
  const start = parseIcsDate(invite.start);
  if (!start) return null;
  const end = invite.end ? parseIcsDate(invite.end) : null;
  const day = start.date.toLocaleDateString(locale(), { weekday: 'long', day: 'numeric', month: 'long', year: 'numeric' });
  const time = (d: Date) => d.toLocaleTimeString(locale(), { hour: '2-digit', minute: '2-digit' });
  const sameDay = end && end.date.toDateString() === start.date.toDateString();
  const when = start.allDay ? day : `${day} · ${time(start.date)}${end && sameDay ? ` – ${time(end.date)}` : ''}`;
  return (
    <div className={cx('invite', invite.cancelled && 'cancelled')}>
      <div className="invite-date" aria-hidden>
        <span>{start.date.toLocaleDateString(locale(), { month: 'short' })}</span>
        <strong>{start.date.getDate()}</strong>
      </div>
      <div className="invite-main">
        <div className="invite-title">{invite.cancelled && <span className="invite-tag">{t('Annulé')}</span>}{invite.summary || t('Événement')}</div>
        <div className="invite-line"><CalendarDays size={14} /> {when}</div>
        {invite.location && <div className="invite-line"><MapPin size={14} /> {invite.location}</div>}
        {invite.organizer && <div className="invite-line muted">{t('Organisé par {name}', { name: invite.organizer })}</div>}
      </div>
      {!invite.cancelled && (
        <a className="btn" href={api.attachmentUrl(msg.folder, msg.uid, invite.index, false, msg.account)} download="invitation.ics">
          {t("Ajouter à l'agenda")}
        </a>
      )}
      {canReply && (
        <div className="invite-rsvp">
          {RSVP.map((r) => (
            <button key={r} type="button" className={cx('btn', answer === r && 'btn-primary')} disabled={busy} onClick={() => respond(r)}>
              {{ accepted: t('Accepter'), tentative: t('Peut-être'), declined: t('Refuser') }[r]}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

/**
 * Impression d'un message : il est recopié dans un cadre invisible, sans script, avec son en-tête.
 * Les traceurs restent retirés ; les images distantes ne s'impriment que si elles étaient affichées.
 */
function printMessage(msg: Message, cleanedHtml: string, allowRemote: boolean) {
  let body = cleanedHtml || `<div class="plain">${textToHtml(msg.text)}</div>`;
  for (const [cid, data] of Object.entries(msg.inline)) body = body.split(`cid:${cid}`).join(data);
  const esc = (v: string) => v.replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]!);
  const line = (label: string, value: string) => (value ? `<tr><th>${esc(label)}</th><td>${esc(value)}</td></tr>` : '');
  const remote = allowRemote ? ' https: http:' : '';
  const head = `<h1>${esc(msg.subject)}</h1><table class="print-head">${line(t('De'), msg.from ? fullAddress(msg.from) : '')}${line(t('À'), msg.to.map(fullAddress).join(', '))}${line(t('Cc'), msg.cc.map(fullAddress).join(', '))}${line(t('Date'), longDate(msg.date))}</table><hr>`;
  const css = `${FRAME_CSS} body{padding:0} h1{font-size:18px;margin:0 0 10px} .print-head{border-collapse:collapse;font-size:12.5px;margin-bottom:10px} .print-head th{text-align:left;vertical-align:top;padding:1px 12px 1px 0;color:#555;font-weight:600;white-space:nowrap} hr{border:0;border-top:1px solid #ccc;margin:12px 0}`;
  const frame = document.createElement('iframe');
  frame.setAttribute('sandbox', 'allow-same-origin allow-modals');
  frame.style.cssText = 'position:fixed;right:0;bottom:0;width:0;height:0;border:0;visibility:hidden';
  frame.srcdoc = `<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:${remote}; style-src 'unsafe-inline'${remote}; font-src data:${remote}"><title>${esc(msg.subject)}</title><style>${css}</style></head><body>${head}${body}</body></html>`;
  frame.onload = () => {
    const w = frame.contentWindow;
    if (!w) return;
    w.addEventListener('afterprint', () => frame.remove());
    w.focus();
    w.print();
    // Filet de sécurité si l'événement de fin d'impression n'arrive pas.
    setTimeout(() => frame.remove(), 120_000);
  };
  document.body.appendChild(frame);
}
