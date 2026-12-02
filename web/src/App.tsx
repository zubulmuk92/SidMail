import { lazy, Suspense, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { DownloadCloud, Mail, WifiOff } from 'lucide-react';
import { api, setAccount, setAccountOrder, UNIFIED } from './api';
import { AccountSetup } from './components/AccountSetup';
import { useFeedback } from './components/feedback';
import { MessageList } from './components/MessageList';
import { OutboxView } from './components/OutboxView';
import { Reader, type ReplyMode } from './components/Reader';
import { Sidebar } from './components/Sidebar';
import { ModalShell, Spinner } from './components/ui';
import { OUTBOX, useMailbox, type ActOptions, type ListAction } from './hooks/useMailbox';
import { useShortcuts } from './hooks/useShortcuts';
import { shortcutKeys } from './lib/shortcuts';
import { draftFromMessage, newDraft, replyDraft } from './lib/compose';
import { avatarHue, cx, displayName, escapeHtml, folderKind, folderLabel, prefixSubject } from './lib/format';
import { formatWhen, snoozePresets } from './lib/schedule';
import { groupThreads, type ThreadRow } from './lib/threads';
import type { AccountInfo, Address, Bootstrap, Category, Draft, Followup, Message, MessageSummary, OutboxJob, ServerEvent, Settings, SpecialFolders } from './types';
import { setLang, t } from './i18n';

// Chargés à la demande : l'éditeur de texte riche est la partie la plus lourde de l'interface.
const loadComposer = () => import('./components/Composer');
const loadSettings = () => import('./components/SettingsDialog');
const Composer = lazy(() => loadComposer().then((m) => ({ default: m.Composer })));
const SettingsDialog = lazy(() => loadSettings().then((m) => ({ default: m.SettingsDialog })));
const ShortcutsDialog = lazy(() => loadSettings().then((m) => ({ default: m.ShortcutsDialog })));
const CleanupDialog = lazy(() => import('./components/CleanupDialog').then((m) => ({ default: m.CleanupDialog })));
const CommandPalette = lazy(() => import('./components/CommandPalette').then((m) => ({ default: m.CommandPalette })));

const ACCOUNT_KEY = 'sidmail.account';
const readSaved = () => { try { return localStorage.getItem(ACCOUNT_KEY); } catch { return null; } };

export default function App() {
  const [boot, setBoot] = useState<Bootstrap | null>(null);
  const [bootError, setBootError] = useState<string | null>(null);
  const [accountId, setAccountId] = useState<string | null>(readSaved);

  const start = useCallback((preferred?: string) => {
    setBootError(null);
    api.bootstrap().then((b) => {
      setLang(b.settings?.language);
      const ids = (b.accounts || []).map((a) => a.id);
      const pick = [preferred, readSaved()].find((id) => id && ids.includes(id)) ?? ids[0] ?? null;
      setAccount(pick);
      setAccountOrder(ids);
      setAccountId(pick);
      setBoot(b);
    }).catch((e) => setBootError(e.message));
  }, []);
  useEffect(() => start(), [start]);

  const switchAccount = useCallback((id: string) => {
    try { localStorage.setItem(ACCOUNT_KEY, id); } catch { /* préférence non conservée */ }
    start(id);
  }, [start]);

  if (bootError) {
    return (
      <div className="splash">
        <img className="splash-img" src="/logo.png" alt="SidMail" />
        <h1>{t('Connexion impossible')}</h1>
        <p className="muted">{bootError}</p>
        <button type="button" className="btn btn-primary" onClick={() => start()}>{t('Réessayer')}</button>
      </div>
    );
  }
  if (!boot) return <div className="splash"><img className="splash-img" src="/logo.png" alt="SidMail" /><Spinner size={22} /></div>;
  if (boot.needsLogin) return <div className="splash"><AccountSetup onDone={switchAccount} /></div>;
  const account = boot.accounts?.find((a) => a.id === accountId) ?? boot.accounts?.[0];
  const view: Bootstrap = account ? { ...boot, user: account.user, special: account.special ?? boot.special } : boot;
  return <MailApp key={account?.id ?? 'default'} boot={view} accountId={account?.id ?? null} onSwitchAccount={switchAccount} onAccountsChanged={start} />;
}

/** Ramène un brouillon renvoyé par le serveur (file d'envoi) au format de la rédaction. */
const toComposerDraft = (d: Draft): Draft => ({
  ...d,
  attachments: (d.attachments || []).map((a) => ({
    ...a, id: crypto.randomUUID(), size: a.size ?? Math.floor((a.content.length * 3) / 4),
  })),
});

interface MailAppProps {
  boot: Bootstrap;
  accountId: string | null;
  onSwitchAccount: (id: string) => void;
  onAccountsChanged: (preferred?: string) => void;
}

function MailApp({ boot, accountId, onSwitchAccount, onAccountsChanged }: MailAppProps) {
  const { user } = boot;
  const { toast, pickDate, prompt } = useFeedback();

  // Réseau : bandeau quand la connexion tombe, rechargement à son retour.
  const [online, setOnline] = useState(navigator.onLine);
  useEffect(() => {
    const on = () => { setOnline(true); live.current.mailbox.load(); live.current.mailbox.refreshFolders(); };
    const off = () => setOnline(false);
    window.addEventListener('online', on);
    window.addEventListener('offline', off);
    return () => { window.removeEventListener('online', on); window.removeEventListener('offline', off); };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  const [settings, setSettings] = useState<Settings>(boot.settings);
  const mailbox = useMailbox(boot.special);
  const { folder, folders, openUid, setOpenUid, act } = mailbox;
  const [composer, setComposer] = useState<{ key: number; draft: Draft } | null>(null);
  const [dialog, setDialog] = useState<'settings' | 'shortcuts' | 'palette' | 'addAccount' | 'cleanup' | null>(null);
  const [accounts, setAccounts] = useState<AccountInfo[]>(boot.accounts ?? []);
  const refreshAccounts = useCallback(() => { api.accounts().then(setAccounts).catch(() => {}); }, []);
  useEffect(refreshAccounts, [refreshAccounts]);
  const [navOpen, setNavOpen] = useState(false);
  /** Expéditeur pour lequel on crée une règle (ouvre les réglages dessus). */
  const [ruleFrom, setRuleFrom] = useState<string | null>(null);
  // Une fois la boîte affichée, la rédaction est préchargée : « Nouveau message » s'ouvre sans attente.
  useEffect(() => { const id = setTimeout(() => { loadComposer(); }, 1500); return () => clearTimeout(id); }, []);
  const [collapsed, setCollapsed] = useState(() => { try { return localStorage.getItem('sidmail.collapsed') === '1'; } catch { return false; } });
  const toggleCollapsed = () => setCollapsed((c) => { try { localStorage.setItem('sidmail.collapsed', c ? '0' : '1'); } catch { /* préférence non conservée */ } return !c; });
  const [outbox, setOutbox] = useState<OutboxJob[]>([]);
  const [followups, setFollowups] = useState<Followup[]>([]);
  const [update, setUpdate] = useState<string | null>(boot.update ?? null);
  const [updating, setUpdating] = useState(false);
  const [snoozes, setSnoozes] = useState<Map<string, number>>(new Map());
  const [fallback, setFallback] = useState<MessageSummary | null>(null);
  const searchRef = useRef<HTMLInputElement>(null);

  // Largeur de la liste, réglable à la souris et conservée.
  const [listWidth, setListWidth] = useState(() => { try { return Number(localStorage.getItem('sidmail.listWidth')) || 410; } catch { return 410; } });
  const startResize = (e: React.PointerEvent) => {
    e.preventDefault();
    const startX = e.clientX;
    const startW = listWidth;
    let latest = startW;
    const move = (ev: PointerEvent) => { latest = Math.min(720, Math.max(300, startW + ev.clientX - startX)); setListWidth(latest); };
    const up = () => {
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', up);
      document.body.classList.remove('resizing');
      try { localStorage.setItem('sidmail.listWidth', String(latest)); } catch { /* préférence non conservée */ }
    };
    document.body.classList.add('resizing');
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', up);
  };
  const lastMessage = useRef<Message | null>(null);

  // Les dossiers créés par SidMail (Rappels, Archives) apparaissent après le démarrage.
  const special = useMemo<SpecialFolders>(() => {
    const byName = (re: RegExp) => folders.find((f) => !f.parent && re.test(f.name))?.path ?? null;
    return { ...boot.special, snoozed: boot.special.snoozed ?? byName(/^rappels$/i), archive: boot.special.archive ?? byName(/^archives?$/i) };
  }, [boot.special, folders]);
  const kind = folderKind(folder, special);

  // Boîte triée : dans la boîte de réception, un onglet par type d'expéditeur.
  const [category, setCategoryState] = useState<Category | ''>(() => { try { return (localStorage.getItem('sidmail.category') as Category) || ''; } catch { return ''; } });
  const setCategory = (c: Category | '') => { setCategoryState(c); try { localStorage.setItem('sidmail.category', c); } catch { /* préférence non conservée */ } };
  const allRows = useMemo(() => groupThreads(mailbox.messages, settings.conversations), [mailbox.messages, settings.conversations]);
  const sorted = (folder === 'INBOX' || folder === UNIFIED) && !mailbox.query;
  // Le classement choisi pour un expéditeur l'emporte sur le classement automatique.
  const overrides = settings.senderCategories;
  const categoryOf = useCallback((r: ThreadRow): Category => overrides?.[r.latest.from?.address.toLowerCase() ?? ''] ?? r.latest.category ?? 'person', [overrides]);
  const rows = useMemo(() => (sorted && category ? allRows.filter((r) => categoryOf(r) === category) : allRows), [allRows, sorted, category, categoryOf]);
  const categoryUnread = useMemo(() => {
    const n: Record<string, number> = { person: 0, newsletter: 0, notification: 0 };
    for (const r of allRows) if (r.unread) n[categoryOf(r)] += 1;
    return n;
  }, [allRows, categoryOf]);
  // Un onglet peu rempli : on charge la suite pour avoir de quoi afficher (limité à quelques pages).
  useEffect(() => {
    if (sorted && category && rows.length < 15 && mailbox.hasMore && !mailbox.loading && !mailbox.loadingMore && mailbox.messages.length < 400) mailbox.loadMore();
  }, [sorted, category, rows.length, mailbox]);
  const openRow = useMemo(() => rows.find((r) => openUid !== null && r.uids.includes(openUid)) ?? null, [rows, openUid]);

  // ---- Apparence et titre -----------------------------------------------------------
  useEffect(() => {
    const root = document.documentElement;
    // Sépia et noir profond sont des variantes des thèmes clair et sombre.
    const variant = settings.theme === 'sepia' || settings.theme === 'black' ? settings.theme : '';
    if (settings.theme === 'system') root.removeAttribute('data-theme');
    else root.dataset.theme = { sepia: 'light', black: 'dark' }[variant as 'sepia' | 'black'] ?? settings.theme;
    root.dataset.variant = variant;
    root.style.setProperty('--accent-base', settings.accent);
    root.dataset.density = settings.density;
    // Taille du texte : toute l'interface est agrandie d'un bloc.
    (document.body.style as CSSStyleDeclaration & { zoom: string }).zoom = { normal: '1', large: '1.1', larger: '1.2' }[settings.textSize ?? 'normal'];
  }, [settings.theme, settings.accent, settings.density, settings.textSize]);

  const inboxUnseen = folders.find((f) => f.path === 'INBOX')?.unseen ?? 0;
  useEffect(() => { document.title = inboxUnseen ? `(${inboxUnseen}) SidMail` : 'SidMail'; }, [inboxUnseen]);

  const saveSettings = useCallback(async (patch: Partial<Settings>) => {
    if (patch.language) setLang(patch.language); // avant le rendu, pour que tout s'affiche dans la nouvelle langue
    setSettings((s) => ({ ...s, ...patch })); // effet immédiat, confirmé par le serveur
    try {
      setSettings(await api.saveSettings(patch));
    } catch (e) {
      toast((e as Error).message, { tone: 'error' });
    }
  }, [toast]);

  // ---- File d'envoi et rappels --------------------------------------------------------
  const refreshOutbox = useCallback(() => { api.outbox().then(setOutbox).catch(() => {}); }, []);
  useEffect(refreshOutbox, [refreshOutbox]);
  const refreshFollowups = useCallback(() => { api.followups().then(setFollowups).catch(() => {}); }, []);
  useEffect(refreshFollowups, [refreshFollowups]);

  useEffect(() => {
    if (kind !== 'snoozed') return;
    api.snoozes().then((list) => setSnoozes(new Map(list.map((s) => [s.messageId, s.until])))).catch(() => {});
  }, [kind, mailbox.messages]);

  // ---- Temps réel -------------------------------------------------------------------
  const refreshTimer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const live = useRef({ folder, settings, mailbox });
  live.current = { folder, settings, mailbox };

  useEffect(() => {
    const es = new EventSource('/api/events');
    es.onmessage = (e) => {
      const event = JSON.parse(e.data) as ServerEvent;
      const { folder: current, settings: s, mailbox: mb } = live.current;
      if (event.type === 'outbox') { refreshOutbox(); return; }
      if (event.type === 'followups') { refreshFollowups(); return; }
      if (event.type === 'followup') { refreshFollowups(); toast(t('Toujours pas de réponse à « {subject} »', { subject: event.subject }), { duration: 9000, action: { label: t('Voir'), onClick: () => mb.openFolder(OUTBOX) } }); return; }
      if (event.type === 'update') { setUpdate(event.version); return; }
      if (event.type === 'sent') { toast(t('Message envoyé : {subject}', { subject: event.subject })); mb.refreshFolders(); refreshFollowups(); return; }
      if (event.type === 'outbox-error') { toast(t("Échec de l'envoi de « {subject} » : {error}", { subject: event.subject, error: event.error }), { tone: 'error', duration: 9000 }); return; }
      const mine = !event.account || event.account === accountId;
      clearTimeout(refreshTimer.current);
      refreshTimer.current = setTimeout(() => {
        refreshAccounts();
        // La vue unifiée suit les boîtes de réception de tous les comptes.
        if (current === UNIFIED && event.folder === 'INBOX') mb.refreshTop();
        if (!mine) return;
        mb.refreshFolders();
        if (event.folder === current) mb.refreshTop();
      }, 600);
      if (event.type !== 'new') return;
      const who = event.latest ? displayName(event.latest.from) : t('Nouveau message');
      const subject = event.latest?.subject || '';
      // Dans l'application de bureau, c'est Windows qui affiche la notification.
      if (!boot.native && s.notifications && 'Notification' in window && Notification.permission === 'granted' && !document.hasFocus()) {
        const n = new Notification(who, { body: subject, tag: 'sidmail-new' });
        n.onclick = () => { window.focus(); mb.openFolder('INBOX'); n.close(); };
      } else if (!boot.native && document.hasFocus()) {
        toast(t('Nouveau message de {who}', { who }));
      }
    };
    return () => es.close();
  }, [toast, refreshOutbox, refreshFollowups]);

  // ---- Rédaction --------------------------------------------------------------------
  const compose = useCallback((draft: Draft) => {
    if (composer) { toast(t('Un message est déjà en cours de rédaction'), { tone: 'error' }); return; }
    setComposer({ key: Date.now(), draft });
  }, [composer, toast]);

  const composeNew = (to: Address[] = [], subject = '') => compose(newDraft(settings, to, subject, accountId));

  const userOf = (m: Message) => accounts.find((a) => a.id === m.account)?.user ?? user;
  const textAsHtml = (text: string) => text.split('\n').map((l) => `<p>${escapeHtml(l)}</p>`).join('');
  const reply = async (m: Message, mode: ReplyMode, text = '') => {
    try {
      // Le message peut venir d'un autre compte (vue unifiée) : on répond depuis ce compte-là.
      const d = { ...(await replyDraft(m, mode, settings, userOf(m), m.account ?? accountId)), fromAccount: m.account ?? accountId ?? undefined };
      compose(text ? { ...d, html: textAsHtml(text) + d.html } : d);
    } catch (e) { toast((e as Error).message, { tone: 'error' }); }
  };

  const onDraftChanged = useCallback(() => {
    if (live.current.folder === special.drafts) live.current.mailbox.refreshTop();
    live.current.mailbox.refreshFolders();
  }, [special.drafts]);

  /** Retire un message de la file d'envoi et le rouvre dans la rédaction. */
  const reopenFromOutbox = useCallback(async (job: OutboxJob) => {
    try {
      const { draft } = await api.cancelOutbox(job.id);
      refreshOutbox();
      setComposer({ key: Date.now(), draft: toComposerDraft(draft) });
    } catch (e) {
      toast((e as Error).message, { tone: 'error' });
    }
  }, [refreshOutbox, toast]);

  /** Option : le message auquel on vient de répondre est archivé (compte affiché seulement). */
  const archiveReplied = (d: Draft) => {
    if (!settings.archiveAfterReply || !d.replyTo || (d.fromAccount && d.fromAccount !== accountId)) return;
    if (d.replyTo.folder === special.archive || d.replyTo.folder === special.sent) return;
    api.action(d.replyTo.folder, [d.replyTo.uid], 'archive').then(() => { mailbox.load(); mailbox.refreshFolders(); }).catch(() => {});
  };

  const onSent = (job: OutboxJob | null, scheduled: boolean, sent?: Draft) => {
    if (sent) archiveReplied(sent);
    setComposer(null);
    onDraftChanged();
    refreshOutbox();
    if (!job) { toast(t('Message envoyé')); return; }
    const undo = { label: t('Annuler'), onClick: () => reopenFromOutbox(job) };
    if (scheduled) toast(t('Envoi programmé {when}', { when: formatWhen(job.sendAt) }), { action: undo, duration: 8000 });
    else toast(t('Envoi en cours…'), { action: undo, duration: Math.max(1000, job.sendAt - Date.now()) });
  };

  /** Réponse rapide : envoi direct (avec le délai d'annulation habituel), sans fenêtre de rédaction. */
  const quickReply = async (m: Message, text: string) => {
    try {
      const d = await replyDraft(m, 'reply', settings, userOf(m), m.account ?? accountId);
      const draft = { ...d, html: textAsHtml(text) + d.html, fromAccount: m.account ?? accountId ?? undefined };
      const delay = settings.undoSendSeconds * 1000;
      const res = await api.send(draft, delay > 0 ? Date.now() + delay : undefined);
      refreshOutbox();
      archiveReplied(draft);
      if (!res.queued) { toast(t('Message envoyé')); return; }
      const job = res.queued;
      toast(t('Envoi en cours…'), { action: { label: t('Annuler'), onClick: () => reopenFromOutbox(job) }, duration: Math.max(1000, job.sendAt - Date.now()) });
    } catch (e) {
      toast(t("Échec de l'envoi : {error}", { error: (e as Error).message }), { tone: 'error', duration: 8000 });
      throw e;
    }
  };

  // Préchargement : les voisins du message ouvert s'afficheront sans attente.
  useEffect(() => {
    if (openUid === null || folder === special.drafts) return;
    const i = rows.findIndex((r) => r.uids.includes(openUid));
    for (const r of [rows[i + 1], rows[i + 2], rows[i - 1]]) if (r) api.prefetch(r.latest.folder, r.latest.uid);
  }, [openUid, rows, folder, special.drafts]);

  // ---- Ouverture ---------------------------------------------------------------------
  const openSummary = useCallback(async (m: MessageSummary) => {
    if (m.folder === special.drafts) {
      try {
        compose(await draftFromMessage(await api.message(m.folder, m.uid)));
      } catch (e) {
        toast((e as Error).message, { tone: 'error' });
      }
      return;
    }
    // Dans la vue unifiée, un message de la liste (marqué de son compte) s'ouvre sur place.
    const inPlace = live.current.folder === UNIFIED ? !!m.account : m.folder === live.current.folder;
    if (!inPlace) {
      mailbox.openFolder(m.folder);
      setFallback(m);
    } else {
      setFallback(null);
    }
    setOpenUid(m.uid);
  }, [special.drafts, compose, toast, mailbox, setOpenUid]);

  const openRowItem = (r: ThreadRow) => openSummary(r.latest);

  const onLoaded = useCallback((m: Message) => { lastMessage.current = m; }, []);
  const onSeen = useCallback((f: string, uid: number) => {
    if (f === live.current.folder || live.current.folder === UNIFIED) live.current.mailbox.patchMessages([uid], { seen: true });
    clearTimeout(refreshTimer.current);
    refreshTimer.current = setTimeout(() => live.current.mailbox.refreshFolders(), 400);
  }, []);

  const threadUids = () => openRow?.uids ?? (openUid !== null ? [openUid] : []);

  const onReaderAction = (action: ListAction, opts: ActOptions = {}) => {
    if (openUid === null) return;
    if (action === 'unread') { act('unread', threadUids()); setOpenUid(null); return; }
    if (action === 'flag') { act('flag', [openRow?.latest.uid ?? openUid]); return; }
    act(action, threadUids(), opts);
  };

  const snoozeTargets = async (uids: number[]) => {
    if (!uids.length || kind === 'snoozed') return;
    const until = await pickDate({ title: t('Me le rappeler…'), presets: snoozePresets(), confirmLabel: t('Programmer le rappel') });
    if (until) act('snooze', uids, { until });
  };

  // ---- Raccourcis clavier ------------------------------------------------------------
  const step = (delta: number) => {
    if (!rows.length) return;
    const i = rows.findIndex((r) => openUid !== null && r.uids.includes(openUid));
    const next = rows[Math.min(rows.length - 1, Math.max(0, i === -1 ? 0 : i + delta))];
    if (next) openRowItem(next);
  };
  const targets = () => (mailbox.selected.size ? [...mailbox.selected] : threadUids());

  useEffect(() => {
    // Ctrl+K fonctionne partout, même dans un champ de saisie.
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        setDialog((d) => (d === 'palette' ? null : 'palette'));
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  // Les touches simples sont modifiables (fenêtre des raccourcis) ; les autres sont fixes.
  const keys = shortcutKeys(settings.shortcuts);
  useShortcuts({
    [keys.compose]: () => composeNew(),
    [keys.search]: () => searchRef.current?.focus(),
    [keys.next]: () => step(1), ArrowDown: () => step(1),
    [keys.prev]: () => step(-1), ArrowUp: () => step(-1),
    [keys.reply]: () => lastMessage.current && openUid && reply(lastMessage.current, 'reply'),
    [keys.replyAll]: () => lastMessage.current && openUid && reply(lastMessage.current, 'replyAll'),
    [keys.forward]: () => lastMessage.current && openUid && reply(lastMessage.current, 'forward'),
    [keys.archive]: () => kind !== 'archive' && act('archive', targets()),
    [keys.snooze]: () => snoozeTargets(targets()),
    Delete: () => act('delete', targets()),
    [keys.delete]: () => act('delete', targets()),
    [keys.star]: () => { if (openRow) act(openRow.flagged ? 'unflag' : 'flag', openRow.flagged ? openRow.uids : [openRow.latest.uid]); },
    [keys.unread]: () => { act('unread', targets()); setOpenUid(null); },
    [keys.read]: () => act('read', targets()),
    [keys.select]: () => openRow && mailbox.setSelected((s) => {
      const n = new Set(s);
      const on = openRow.uids.every((u) => n.has(u));
      openRow.uids.forEach((u) => (on ? n.delete(u) : n.add(u)));
      return n;
    }),
    'ctrl+a': () => mailbox.setSelected(new Set(rows.flatMap((r) => r.uids))),
    Escape: () => { if (mailbox.selected.size) mailbox.setSelected(new Set()); else setOpenUid(null); },
    '?': () => setDialog('shortcuts'),
    'g i': () => mailbox.openFolder('INBOX'),
    '[': toggleCollapsed,
  });

  const assistOn = !!settings.assist && settings.assist.mode !== 'off';
  /** Les prochains messages de cette adresse iront directement à la corbeille. */
  const blockSender = async (address: string) => {
        const from = address.toLowerCase();
        if ((settings.rules ?? []).some((r) => r.action === 'trash' && r.from.toLowerCase() === from && !r.subject)) { toast(t('{address} est déjà bloqué', { address })); return; }
        await saveSettings({ rules: [...(settings.rules ?? []), { id: crypto.randomUUID(), enabled: true, from, to: '', subject: '', action: 'trash', folder: '', account: '' }] });
        toast(t('{address} bloqué : ses prochains messages iront à la corbeille', { address }));
  };

  const label = (path: string) => {
    const f = folders.find((x) => x.path === path);
    return f ? folderLabel(f, special) : path;
  };

  const readerVisible = openUid !== null && folder !== OUTBOX;

  return (
    <div className={cx('app', readerVisible && 'reading', navOpen && 'nav-open', collapsed && 'nav-collapsed', settings.readingPane === 'bottom' && 'pane-bottom')} style={{ '--list-w': `${listWidth}px` } as React.CSSProperties}>
      <div className="resizer" onPointerDown={startResize} onDoubleClick={() => { setListWidth(410); try { localStorage.removeItem('sidmail.listWidth'); } catch { /* rien */ } }} title={t('Glisser pour redimensionner')} />
      <div className="nav-scrim" onClick={() => setNavOpen(false)} />
      {!online && <div className="offline" role="status"><WifiOff size={15} /> {t('Hors connexion : tes messages se mettront à jour au retour du réseau.')}</div>}
      {update && (
        <button type="button" className="update-banner" disabled={updating} onClick={async () => {
          setUpdating(true);
          toast(t('Téléchargement de la mise à jour… SidMail va se relancer.'), { duration: 15000 });
          try { await api.installUpdate(); } catch (e) { setUpdating(false); toast((e as Error).message, { tone: 'error', duration: 9000 }); }
        }}>
          {updating ? <Spinner size={14} /> : <DownloadCloud size={15} />} {t('SidMail {version} est disponible : installer', { version: update })}
        </button>
      )}
      <Sidebar
        user={user}
        folders={folders}
        current={folder}
        special={special}
        settings={settings}
        outboxCount={outbox.length + followups.length}
        followupCount={followups.length}
        onOpen={(p) => { mailbox.openFolder(p); setFallback(null); setNavOpen(false); }}
        onCompose={() => composeNew()}
        onPalette={() => setDialog('palette')}
        onOpenSettings={() => setDialog('settings')}
        onSettingsChange={saveSettings}
        onDropMessages={(f, uids) => act('move', uids, { to: f.path, toLabel: folderLabel(f, special) })}
        onFoldersChanged={mailbox.refreshFolders}
        accounts={accounts}
        accountId={accountId}
        unified={UNIFIED}
        collapsed={collapsed}
        onOpenSearch={(q) => { mailbox.openFolder('INBOX'); mailbox.setQuery(q); setNavOpen(false); }}
        onToggleCollapsed={toggleCollapsed}
        onSwitchAccount={onSwitchAccount}
        onAddAccount={() => setDialog('addAccount')}
      />

      {folder === OUTBOX ? (
        <OutboxView
          jobs={outbox}
          followups={followups}
          onFollowUp={(f) => compose({
            ...newDraft(settings, f.to, prefixSubject('Re:', f.subject), f.account),
            inReplyTo: f.id, references: [f.id], fromAccount: f.account,
          })}
          onDropFollowup={(f) => api.removeFollowup(f.id).then(refreshFollowups).catch((e) => toast(e.message, { tone: 'error' }))}
          onMenu={() => setNavOpen(true)}
          onSendNow={(j) => api.sendOutboxNow(j.id).then(refreshOutbox).catch((e) => toast(e.message, { tone: 'error' }))}
          onEdit={reopenFromOutbox}
          onCancel={async (j) => {
            try { await api.cancelOutbox(j.id); refreshOutbox(); toast(t('Envoi annulé')); } catch (e) { toast((e as Error).message, { tone: 'error' }); }
          }}
        />
      ) : (
        <MessageList
          mailbox={mailbox}
          rows={rows}
          user={user}
          special={special}
          conversations={settings.conversations}
          snoozedUntil={snoozes}
          searchRef={searchRef}
          onOpen={openRowItem}
          onAct={(action, uids, opts) => act(action, uids, opts?.to && !opts.toLabel ? { ...opts, toLabel: label(opts.to) } : opts)}
          onMenu={() => setNavOpen(true)}
          onPalette={() => setDialog('palette')}
          category={sorted ? category : null}
          categoryUnread={categoryUnread}
          onCategory={setCategory}
          onCleanup={() => setDialog('cleanup')}
          notes={settings.notes ?? {}}
          vips={settings.vips ?? []}
          onSmartSearch={assistOn ? async (request) => {
            try { return (await api.smartSearch(request)).query; } catch (e) { toast((e as Error).message, { tone: 'error', duration: 8000 }); throw e; }
          } : undefined}
          onSaveSearch={async (query) => {
            const name = await prompt({ title: t('Enregistrer cette recherche'), initial: query, placeholder: t('Nom de la recherche'), confirmLabel: t('Enregistrer') });
            if (name) saveSettings({ savedSearches: [...(settings.savedSearches ?? []).filter((s) => s.query !== query), { name, query }] });
          }}
          accountLabels={Object.fromEntries(accounts.map((a) => [a.id, { short: a.user.split('@')[1]?.split('.')[0] || a.user, user: a.user, hue: avatarHue(a.user) }]))}
        />
      )}

      {readerVisible ? (
        <Reader
          key={`${folder}:${openRow?.key ?? openUid}`}
          folder={folder}
          openUid={openUid!}
          row={openRow}
          fallback={fallback && fallback.uid === openUid ? fallback : null}
          user={user}
          folders={folders}
          special={special}
          settings={settings}
          onLoaded={onLoaded}
          onSeen={onSeen}
          onAction={onReaderAction}
          onReply={reply}
          onQuickReply={quickReply}
          onExpandReply={(m, text) => reply(m, 'reply', text)}
          onToggleDarkMails={() => saveSettings({ darkMails: settings.darkMails === false })}
          onSearchSender={(address) => { mailbox.setQuery(`de:${address}`); setOpenUid(null); }}
          onSetSenderCategory={(address, cat) => {
            saveSettings({ senderCategories: { ...settings.senderCategories, [address.toLowerCase()]: cat } });
            toast(t('Classement enregistré pour {address}', { address }));
          }}
          onBlockSender={blockSender}
          onCreateRule={(address) => { setRuleFrom(address); setDialog('settings'); }}
          assist={assistOn}
          onToggleVip={(address) => {
            const a = address.toLowerCase();
            const list = settings.vips ?? [];
            const on = !list.includes(a);
            saveSettings({ vips: on ? [...list, a] : list.filter((x) => x !== a) });
            toast(on ? t('{address} est prioritaire : signalé dans la liste, notifié même pendant les heures calmes', { address }) : t("{address} n'est plus prioritaire", { address }), { duration: 6000 });
          }}
          onNote={(key, text) => {
            const notes = { ...settings.notes };
            if (text) notes[key] = text; else delete notes[key];
            saveSettings({ notes });
          }}
          onMute={(key, subject) => {
            const list = settings.mutedThreads ?? [];
            if (list.some((m) => m.key === key)) {
              saveSettings({ mutedThreads: list.filter((m) => m.key !== key) });
              toast(t("La conversation n'est plus ignorée"));
              return;
            }
            saveSettings({ mutedThreads: [...list, { key, subject }] });
            toast(t('Conversation ignorée : ses prochains messages seront archivés sans notification.'), { duration: 6000 });
            // Seuls les messages de la boîte de réception sont rangés (pas ceux d'Envoyés, de la corbeille…).
            if (kind === 'inbox') act('archive', threadUids());
          }}
          onMailto={(to, subject) => composeNew([to], subject)}
          onTrustSender={(address) => saveSettings({ trustedSenders: [...new Set([...settings.trustedSenders, address])] })}
          onBack={() => setOpenUid(null)}
        />
      ) : (
        <section className="reader reader-empty">
          <div className="empty">
            <span className="empty-icon empty-icon-lg"><Mail size={30} strokeWidth={1.4} /></span>
            <p>{t('Sélectionne un message pour le lire')}</p>
            <p className="muted small">
              <kbd className="kbd">Ctrl K</kbd> {t('pour chercher partout ·')} <kbd className="kbd">?</kbd> {t('pour les raccourcis')}
            </p>
          </div>
        </section>
      )}

      <Suspense fallback={null}>
      {composer && (
        <Composer
          key={composer.key}
          initial={composer.draft}
          settings={settings}
          onClose={() => { setComposer(null); onDraftChanged(); }}
          onSent={onSent}
          onDraftSaved={onDraftChanged}
          onSaveTemplate={(t) => saveSettings({ templates: [...settings.templates, t] })}
          accounts={accounts}
          defaultAccount={accountId}
          assist={assistOn}
        />
      )}
      {dialog === 'settings' && (
        <SettingsDialog user={user} native={!!boot.native} accountId={accountId} version={boot.version} assistKey={boot.assistKey} ruleFrom={ruleFrom} settings={settings} folders={folders} special={special} onSave={saveSettings} onClose={() => { setDialog(null); setRuleFrom(null); }}
          accounts={accounts}
          onAddAccount={() => setDialog('addAccount')}
          onRemoveAccount={async (id) => {
            try { await api.removeAccount(id); toast(t('Compte retiré')); onAccountsChanged(); } catch (e) { toast((e as Error).message, { tone: 'error' }); }
          }} />
      )}
      {dialog === 'shortcuts' && <ShortcutsDialog custom={settings.shortcuts ?? {}} onSave={saveSettings} onClose={() => setDialog(null)} />}
      {dialog === 'addAccount' && (
        <ModalShell onClose={() => setDialog(null)}>
          <AccountSetup onCancel={() => setDialog(null)} onDone={(id) => { setDialog(null); toast(t('Compte ajouté')); onSwitchAccount(id); }} />
        </ModalShell>
      )}
      {dialog === 'cleanup' && (
        <CleanupDialog
          onClose={() => setDialog(null)}
          onShow={(address) => { mailbox.openFolder('INBOX'); mailbox.setQuery(`de:${address}`); setOpenUid(null); }}
          onBlock={blockSender}
          onMailto={(to, subject) => composeNew([to], subject)}
          onChanged={() => { mailbox.load(); mailbox.refreshFolders(); }}
        />
      )}
      {dialog === 'palette' && (
        <CommandPalette
          folders={folders}
          special={special}
          settings={settings}
          outboxCount={outbox.length}
          onClose={() => setDialog(null)}
          onCompose={() => composeNew()}
          onOpenFolder={(p) => { mailbox.openFolder(p); setFallback(null); }}
          onOpenResult={openSummary}
          onSettings={() => setDialog('settings')}
          onShortcuts={() => setDialog('shortcuts')}
          onCleanup={() => setDialog('cleanup')}
          onSettingsChange={saveSettings}
        />
      )}
      </Suspense>
    </div>
  );
}
