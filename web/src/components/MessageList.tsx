import { useEffect, useMemo, useRef, useState } from 'react';
import {
  AlarmClock, Archive, Bookmark, CheckCheck, Eraser, FolderInput, Crown, Hourglass, Sparkles, StickyNote, Inbox, Mail, MailOpen, Menu as MenuIcon, OctagonAlert, Paperclip,
  RefreshCw, Reply, Search, Star, Trash2, Undo2, X,
} from 'lucide-react';
import type { ActOptions, ListAction, Mailbox } from '../hooks/useMailbox';
import { cx, dateGroup, folderKind, folderLabel, shortDate } from '../lib/format';
import { formatWhen, snoozePresets } from '../lib/schedule';
import { participants, type ThreadRow } from '../lib/threads';
import { ALL_MAIL, api, isMerged, UNIFIED } from '../api';
import type { Category, ListFilter, SpecialFolders } from '../types';
import { useFeedback } from './feedback';
import { Avatar, IconButton, Menu, Spinner } from './ui';
import { locale, t, tn } from '../i18n';

const FILTERS: { value: ListFilter; label: string }[] = [
  { value: '', label: 'Tous' },
  { value: 'unread', label: 'Non lus' },
  { value: 'flagged', label: 'Suivis' },
  { value: 'attachments', label: 'Pièces jointes' },
];

interface Props {
  mailbox: Mailbox;
  rows: ThreadRow[];
  user: string;
  special: SpecialFolders;
  conversations: boolean;
  snoozedUntil: Map<string, number>;
  searchRef: React.RefObject<HTMLInputElement | null>;
  onOpen: (row: ThreadRow) => void;
  onAct: (action: ListAction, uids: number[], opts?: ActOptions) => void;
  onMenu: () => void;
  onPalette: () => void;
  /** Onglet de la boîte triée ('' : tout) ; null hors boîte de réception. */
  category: Category | '' | null;
  categoryUnread: Record<string, number>;
  onCategory: (c: Category | '') => void;
  /** Étiquette de chaque compte, affichée sur les lignes de la vue unifiée. */
  accountLabels: Record<string, { short: string; user: string; hue: number }>;
  onSaveSearch: (query: string) => void;
  onCleanup: () => void;
  /** Notes privées, par clé de conversation. */
  notes: Record<string, string>;
  /** Expéditeurs prioritaires. */
  vips: string[];
  /** Assistant activé : traduit une demande en langage naturel en recherche. */
  onSmartSearch?: (request: string) => Promise<string>;
}

const CATEGORIES: { value: Category | ''; label: string }[] = [
  { value: '', label: 'Tout' },
  { value: 'person', label: 'Personnes' },
  { value: 'newsletter', label: 'Newsletters' },
  { value: 'notification', label: 'Notifications' },
];

export function MessageList(props: Props) {
  const { mailbox, rows, special, snoozedUntil, searchRef, onOpen, onAct } = props;
  const { folder, folders, selected, setSelected, openUid, loading, loadingMore, error, hasMore, total, filter } = mailbox;
  const { pickDate } = useFeedback();
  const [draftQuery, setDraftQuery] = useState(mailbox.query);
  const [thinking, setThinking] = useState(false);
  const anchor = useRef<string | null>(null);
  const sentinel = useRef<HTMLDivElement>(null);
  const hoverTimer = useRef<ReturnType<typeof setTimeout>>(undefined);
  /** Menu du clic droit : position et ligne visée. */
  const [context, setContext] = useState<{ x: number; y: number; row: ThreadRow } | null>(null);
  useEffect(() => {
    if (!context) return;
    const close = () => setContext(null);
    const esc = (e: KeyboardEvent) => { if (e.key === 'Escape') close(); };
    window.addEventListener('mousedown', close);
    window.addEventListener('scroll', close, true);
    window.addEventListener('keydown', esc);
    return () => { window.removeEventListener('mousedown', close); window.removeEventListener('scroll', close, true); window.removeEventListener('keydown', esc); };
  }, [context]);
  const unified = folder === UNIFIED;
  // La vue unifiée se comporte comme une boîte de réception.
  const kind = unified ? 'inbox' : folderKind(folder, special);
  const showRecipients = kind === 'sent' || kind === 'drafts';
  const current = folders.find((f) => f.path === folder);

  useEffect(() => setDraftQuery(mailbox.query), [mailbox.query]);

  // Recherche lancée après une courte pause de frappe.
  useEffect(() => {
    if (draftQuery.trim() === mailbox.query) return;
    const t = setTimeout(() => mailbox.setQuery(draftQuery.trim()), 450);
    return () => clearTimeout(t);
  }, [draftQuery, mailbox]);

  // Défilement infini.
  const loadMore = mailbox.loadMore;
  useEffect(() => {
    const el = sentinel.current;
    if (!el) return;
    const io = new IntersectionObserver((entries) => entries[0].isIntersecting && loadMore(), { rootMargin: '400px' });
    io.observe(el);
    return () => io.disconnect();
  }, [loadMore]);

  useEffect(() => {
    if (openUid) document.querySelector(`[data-uids~="${openUid}"]`)?.scrollIntoView({ block: 'nearest' });
  }, [openUid]);

  const selection = [...selected];
  const selectionMode = selection.length > 0;
  const isRowSelected = (r: ThreadRow) => r.uids.every((u) => selected.has(u));
  const selectedRows = useMemo(() => rows.filter((r) => r.uids.some((u) => selected.has(u))), [rows, selected]);

  const toggleRow = (r: ThreadRow) => setSelected((s) => {
    const n = new Set(s);
    const on = r.uids.every((u) => n.has(u));
    r.uids.forEach((u) => (on ? n.delete(u) : n.add(u)));
    return n;
  });

  const onRowClick = (e: React.MouseEvent, r: ThreadRow) => {
    if (e.shiftKey && anchor.current !== null) {
      const a = rows.findIndex((x) => x.key === anchor.current);
      const b = rows.findIndex((x) => x.key === r.key);
      const [from, to] = a < b ? [a, b] : [b, a];
      setSelected(new Set(rows.slice(from, to + 1).flatMap((x) => x.uids)));
      return;
    }
    anchor.current = r.key;
    if (e.ctrlKey || e.metaKey || selectionMode) { toggleRow(r); return; }
    onOpen(r);
  };

  const snooze = async (uids: number[]) => {
    const until = await pickDate({ title: t('Me le rappeler…'), presets: snoozePresets(), confirmLabel: t('Programmer le rappel') });
    if (until) onAct('snooze', uids, { until });
  };

  // Pas de déplacement depuis la vue unifiée : les dossiers diffèrent d'un compte à l'autre.
  const moveTargets = unified ? [] : folders.filter((f) => f.selectable && f.path !== folder);
  const isSnoozedFolder = kind === 'snoozed';

  const bulkBar = (
    <div className="bulk-bar">
      <input
        type="checkbox"
        className="check"
        aria-label={t('Tout sélectionner')}
        checked={selectedRows.length === rows.length && rows.length > 0}
        ref={(el) => { if (el) el.indeterminate = selectionMode && selectedRows.length < rows.length; }}
        onChange={(e) => setSelected(e.target.checked ? new Set(rows.flatMap((r) => r.uids)) : new Set())}
      />
      <span className="bulk-count">{tn(selectedRows.length, '{n} sélectionné', '{n} sélectionnés')}</span>
      <div className="bulk-actions">
        {kind !== 'archive' && <IconButton icon={Archive} label={t('Archiver (E)')} onClick={() => onAct('archive', selection)} />}
        <IconButton icon={Trash2} label={t('Supprimer (Suppr)')} onClick={() => onAct('delete', selection)} />
        {isSnoozedFolder
          ? <IconButton icon={Undo2} label={t('Remettre à sa place')} onClick={() => onAct('unsnooze', selection)} />
          : <IconButton icon={AlarmClock} label={t('Me le rappeler (H)')} onClick={() => snooze(selection)} />}
        {selectedRows.some((r) => r.unread)
          ? <IconButton icon={MailOpen} label={t('Marquer comme lu')} onClick={() => onAct('read', selection)} />
          : <IconButton icon={Mail} label={t('Marquer comme non lu')} onClick={() => onAct('unread', selection)} />}
        <IconButton icon={Star} label={t('Suivre')} onClick={() => onAct(selectedRows.every((r) => r.flagged) ? 'unflag' : 'flag', selection)} />
        {!unified && (
          <Menu
            trigger={(open) => <IconButton icon={FolderInput} label={t('Déplacer vers')} onClick={open} />}
            items={moveTargets.map((f) => ({ label: folderLabel(f, special), onSelect: () => onAct('move', selection, { to: f.path, toLabel: folderLabel(f, special) }) }))}
          />
        )}
        {kind === 'junk'
          ? <IconButton icon={Inbox} label={t('Pas un spam')} onClick={() => onAct('notspam', selection)} />
          : <IconButton icon={OctagonAlert} label={t('Signaler comme spam')} onClick={() => onAct('spam', selection)} />}
        <IconButton icon={X} label={t('Annuler la sélection (Échap)')} onClick={() => setSelected(new Set())} />
      </div>
    </div>
  );

  let lastGroup = '';
  return (
    <section className="list-pane">
      <div className={cx('progress', (loading || loadingMore) && 'on')} aria-hidden />
      <header className="list-head">
        <div className="list-title">
          <IconButton icon={MenuIcon} label={t('Dossiers')} onClick={props.onMenu} className="only-narrow" />
          <h1>{unified ? t('Toutes les boîtes') : folder === ALL_MAIL ? t('Tous les mails') : current ? folderLabel(current, special) : folder}</h1>
          <span className="muted count">{total.toLocaleString(locale())}</span>
          <span className="spacer" />
          {kind === 'inbox' && !unified && <IconButton icon={Eraser} label={t('Grand ménage')} size={16} onClick={props.onCleanup} />}
          <IconButton icon={RefreshCw} label={t('Actualiser')} size={16} onClick={() => { mailbox.load(); mailbox.refreshFolders(); }} />
          {(kind === 'custom' || kind === 'inbox') && (
            <IconButton icon={CheckCheck} label={t('Tout marquer comme lu')} size={16}
              onClick={async () => {
                // Effet immédiat sur ce qui est affiché ; le dossier entier est traité côté serveur.
                mailbox.patchMessages(mailbox.messages.map((m) => m.uid), { seen: true });
                if (isMerged(folder) || props.category) { onAct('read', rows.filter((r) => r.unread).flatMap((r) => r.uids)); return; }
                try { await api.markFolderRead(folder); } catch { /* la liste se resynchronise au prochain rafraîchissement */ }
                mailbox.refreshFolders();
              }} />
          )}
        </div>
        {props.category !== null && (
          <div className="tabs" role="tablist">
            {CATEGORIES.map((c) => (
              <button key={c.value} type="button" role="tab" aria-selected={props.category === c.value}
                className={cx('tab', props.category === c.value && 'active')} onClick={() => props.onCategory(c.value)}>
                {t(c.label)}
                {c.value && props.categoryUnread[c.value] > 0 && <span className="tab-count">{props.categoryUnread[c.value]}</span>}
              </button>
            ))}
          </div>
        )}
        <label className="search">
          <Search size={16} />
          <input
            ref={searchRef}
            type="search"
            placeholder={t('Rechercher dans ce dossier')}
            title={t('Rechercher dans ce dossier (de:, objet:, a:pj…)')}
            value={draftQuery}
            onChange={(e) => setDraftQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') mailbox.setQuery(draftQuery.trim());
              if (e.key === 'Escape') { setDraftQuery(''); mailbox.setQuery(''); e.currentTarget.blur(); }
            }}
          />
          {draftQuery
            ? (
              <>
                {props.onSmartSearch && !/[:"]/.test(draftQuery) && draftQuery.trim().includes(' ') && (
                  <button type="button" className="icon-btn icon-btn-sm" disabled={thinking} title={t('Chercher en langage naturel')} aria-label={t('Chercher en langage naturel')}
                    onClick={async () => {
                      setThinking(true);
                      try { const q = await props.onSmartSearch!(draftQuery.trim()); if (q) { setDraftQuery(q); mailbox.setQuery(q); } } catch { /* l'erreur est déjà affichée */ } finally { setThinking(false); }
                    }}>
                    <Sparkles size={14} />
                  </button>
                )}
                {mailbox.query && (
                  <button type="button" className="icon-btn icon-btn-sm" title={t('Enregistrer cette recherche')} aria-label={t('Enregistrer cette recherche')} onClick={() => props.onSaveSearch(mailbox.query)}><Bookmark size={14} /></button>
                )}
                <button type="button" className="icon-btn icon-btn-sm" aria-label={t('Effacer')} onClick={() => { setDraftQuery(''); mailbox.setQuery(''); }}><X size={14} /></button>
              </>
            )
            : <button type="button" className="kbd-hint" title={t('Rechercher partout (Ctrl+K)')} onClick={props.onPalette}>{t('Partout')} <kbd className="kbd">Ctrl K</kbd></button>}
        </label>
        {selectionMode ? bulkBar : (
          <div className="chips">
            {FILTERS.map((f) => (
              <button key={f.value} type="button" className={cx('chip', filter === f.value && 'active')} onClick={() => mailbox.setFilter(f.value)}>
                {t(f.label)}
              </button>
            ))}
          </div>
        )}
      </header>

      <div className="list-scroll">
        {loading && !rows.length && <SkeletonRows />}
        {error && (
          <div className="empty">
            <p>Impossible de charger les messages : {error}</p>
            <button type="button" className="btn" onClick={mailbox.load}>{t('Réessayer')}</button>
          </div>
        )}
        {!loading && !error && !rows.length && <EmptyState kind={kind} filtered={!!(mailbox.query || filter)} />}
        <ul className={cx('rows', loading && rows.length > 0 && 'stale')}>
          {rows.map((r) => {
            const m = r.latest;
            const group = dateGroup(m.date);
            const header = group !== lastGroup ? <li className="group-label" key={`g-${group}-${r.key}`}>{group}</li> : null;
            lastGroup = group;
            const person = showRecipients ? m.to[0] ?? null : m.from;
            const rowSelected = isRowSelected(r);
            const until = m.messageId ? snoozedUntil.get(m.messageId) : undefined;
            const count = r.messages.length;
            return [
              header,
              <li
                key={r.key}
                data-uids={r.uids.join(' ')}
                className={cx('row', r.unread && 'unread', r.uids.includes(openUid ?? -1) && 'open', rowSelected && 'selected')}
                onClick={(e) => onRowClick(e, r)}
                onMouseEnter={() => {
                  // Préchargement au survol, après une courte pause pour ignorer un simple passage de souris.
                  clearTimeout(hoverTimer.current);
                  if (kind !== 'drafts') hoverTimer.current = setTimeout(() => api.prefetch(m.folder, m.uid), 140);
                }}
                onMouseLeave={() => clearTimeout(hoverTimer.current)}
                onContextMenu={(e) => { e.preventDefault(); setContext({ x: e.clientX, y: e.clientY, row: r }); }}
                draggable
                onDragStart={(e) => {
                  const uids = rowSelected ? selection : r.uids;
                  e.dataTransfer.setData('application/x-sidmail', JSON.stringify(uids));
                  e.dataTransfer.effectAllowed = 'move';
                }}
              >
                <div className={cx('row-lead', selectionMode && 'selecting')} onClick={(e) => { e.stopPropagation(); anchor.current = r.key; toggleRow(r); }}>
                  <span className="row-avatar"><Avatar address={person} /></span>
                  <input type="checkbox" className="check row-check" checked={rowSelected} readOnly aria-label={t('Sélectionner')} />
                </div>
                <div className="row-main">
                  <div className="row-top">
                    <span className="row-from">
                      <span className="row-people">
                        {showRecipients && t('À : ')}
                        {participants(r, props.user, showRecipients) || t('(aucun)')}
                      </span>
                      {count > 1 && <span className="thread-count">{count}</span>}
                      {m.from && props.vips.includes(m.from.address.toLowerCase()) && <span className="vip" title={t('Expéditeur prioritaire')}><Crown size={12} aria-label={t('Expéditeur prioritaire')} /></span>}
                      {m.firstContact && <span className="new-sender" title={t("Cet expéditeur t'écrit depuis peu et tu ne lui as jamais écrit.")}>{t('Nouveau')}</span>}
                      {folder === ALL_MAIL && m.folder !== 'INBOX' && (
                        <span className="account-tag" style={{ '--tag-hue': [...m.folder].reduce((h, c) => (h * 31 + c.charCodeAt(0)) % 360, 7) } as React.CSSProperties}>
                          {folderLabel(folders.find((f) => f.path === m.folder) ?? { path: m.folder, name: m.folder }, special)}
                        </span>
                      )}
                      {unified && m.account && props.accountLabels[m.account] && (
                        <span className="account-tag" style={{ '--tag-hue': props.accountLabels[m.account].hue } as React.CSSProperties} title={props.accountLabels[m.account].user}>
                          {props.accountLabels[m.account].short}
                        </span>
                      )}
                    </span>
                    <span className="row-meta">
                      {props.notes[m.threadKey] && <span title={props.notes[m.threadKey]} className="row-note"><StickyNote size={13} aria-label={t('Note')} /></span>}
                      {r.answered && <Reply size={13} className="muted" aria-label={t('Répondu')} />}
                      {r.hasAttachments && <Paperclip size={13} className="muted" aria-label={t('Pièce jointe')} />}
                      {m.deadline && !until && (
                        <span className="row-deadline" title={t('Échéance annoncée dans le message')}>
                          <Hourglass size={11} /> {new Date(`${m.deadline}T00:00`).toLocaleDateString(locale(), { day: 'numeric', month: 'short' })}
                        </span>
                      )}
                      {until
                        ? <span className="row-date snooze-date"><AlarmClock size={12} /> {formatWhen(until)}</span>
                        : <span className="row-date">{shortDate(m.date)}</span>}
                    </span>
                  </div>
                  <div className="row-subject">{m.subject}</div>
                  {m.snippet && <div className="row-snippet">{m.snippet}</div>}
                </div>
                <button
                  type="button"
                  className={cx('star', r.flagged && 'on')}
                  aria-label={r.flagged ? t('Ne plus suivre') : t('Suivre')}
                  onClick={(e) => { e.stopPropagation(); onAct(r.flagged ? 'unflag' : 'flag', r.flagged ? r.uids : [m.uid]); }}
                >
                  <Star size={16} strokeWidth={1.8} />
                </button>
                <div className="row-hover" onClick={(e) => e.stopPropagation()}>
                  {kind !== 'archive' && <IconButton icon={Archive} label={t('Archiver')} size={16} onClick={() => onAct('archive', r.uids)} />}
                  <IconButton icon={Trash2} label={t('Supprimer')} size={16} onClick={() => onAct('delete', r.uids)} />
                  {isSnoozedFolder
                    ? <IconButton icon={Undo2} label={t('Remettre à sa place')} size={16} onClick={() => onAct('unsnooze', r.uids)} />
                    : <IconButton icon={AlarmClock} label={t('Me le rappeler')} size={16} onClick={() => snooze(r.uids)} />}
                  <IconButton icon={r.unread ? MailOpen : Mail} label={r.unread ? t('Marquer comme lu') : t('Marquer comme non lu')} size={16}
                    onClick={() => onAct(r.unread ? 'read' : 'unread', r.uids)} />
                </div>
              </li>,
            ];
          })}
        </ul>
        <div ref={sentinel} className="sentinel">{(loadingMore || (hasMore && rows.length > 0)) && <Spinner />}</div>
      </div>
    {context && (() => {
        // Clic droit sur une ligne sélectionnée : l'action vise toute la sélection.
        const r = context.row;
        const inSelection = r.uids.every((u) => selected.has(u));
        const uids = inSelection ? selection : r.uids;
        const item = (label: string, Icon: typeof Archive, run: () => void, danger = false) => (
          <button type="button" role="menuitem" className={cx('menu-item', danger && 'danger')} onMouseDown={(e) => e.stopPropagation()} onClick={() => { setContext(null); run(); }}>
            <Icon size={16} strokeWidth={1.8} /><span>{label}</span>
          </button>
        );
        const from = r.latest.from?.address;
        return (
          <div className="menu context-menu" role="menu" style={{ left: Math.min(context.x, window.innerWidth - 250), top: Math.min(context.y, window.innerHeight - 330) }}>
            {item(t('Ouvrir'), MailOpen, () => onOpen(r))}
            {item(r.unread ? t('Marquer comme lu') : t('Marquer comme non lu'), r.unread ? MailOpen : Mail, () => onAct(r.unread ? 'read' : 'unread', uids))}
            {item(r.flagged ? t('Ne plus suivre') : t('Suivre'), Star, () => onAct(r.flagged ? 'unflag' : 'flag', r.flagged ? uids : [r.latest.uid]))}
            <div className="menu-sep" />
            {kind !== 'archive' && item(t('Archiver'), Archive, () => onAct('archive', uids))}
            {isSnoozedFolder ? item(t('Remettre à sa place'), Undo2, () => onAct('unsnooze', uids)) : item(t('Me le rappeler'), AlarmClock, () => snooze(uids))}
            {kind === 'junk' ? item(t('Pas un spam'), Inbox, () => onAct('notspam', uids)) : item(t('Signaler comme spam'), OctagonAlert, () => onAct('spam', uids))}
            {item(t('Supprimer'), Trash2, () => onAct('delete', uids), true)}
            {from && (
              <>
                <div className="menu-sep" />
                {item(t('Voir tous ses messages'), Search, () => mailbox.setQuery(`de:${from}`))}
              </>
            )}
          </div>
        );
      })()}
    </section>
  );
}


function EmptyState({ kind, filtered }: { kind: string; filtered: boolean }) {
  const text = filtered ? t('Aucun résultat')
    : kind === 'inbox' ? t('Boîte de réception vide. Profite !')
      : kind === 'snoozed' ? t('Aucun rappel en attente')
        : kind === 'drafts' ? t('Aucun brouillon')
          : t('Aucun message ici');
  return (
    <div className="empty">
      <span className="empty-icon">{kind === 'snoozed' ? <AlarmClock size={26} /> : <Inbox size={26} />}</span>
      <p>{text}</p>
    </div>
  );
}

function SkeletonRows() {
  return (
    <ul className="rows">
      {Array.from({ length: 8 }, (_, i) => (
        <li key={i} className="row skeleton">
          <span className="sk sk-avatar" />
          <div className="row-main"><span className="sk sk-line w40" /><span className="sk sk-line w80" /><span className="sk sk-line w60" /></div>
        </li>
      ))}
    </ul>
  );
}
