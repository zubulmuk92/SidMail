import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { api, bySource, getAccount, isMerged, UNIFIED } from '../api';
import { useFeedback } from '../components/feedback';
import { formatWhen } from '../lib/schedule';
import type { Folder, ListFilter, MailAction, MessageSummary, SpecialFolders } from '../types';
import { t, tn } from '../i18n';

/** Actions de la liste : celles du serveur, plus mise en rappel et retour de rappel. */
export type ListAction = MailAction | 'snooze' | 'unsnooze';
export interface ActOptions { to?: string; toLabel?: string; until?: number }

/** Dossiers propres à l'interface (pas des dossiers IMAP). */
export const OUTBOX = '__outbox__';
export const isVirtual = (folder: string) => folder.startsWith('__');

const REMOVING: ListAction[] = ['move', 'archive', 'spam', 'notspam', 'delete', 'snooze', 'unsnooze'];
const FLAG_PATCH: Partial<Record<MailAction, Partial<MessageSummary>>> = {
  read: { seen: true }, unread: { seen: false }, flag: { flagged: true }, unflag: { flagged: false },
};
const UNDO_DELAY = 5000;

/** Dernière liste connue de chaque dossier : affichée tout de suite au retour, puis rafraîchie. */
interface CachedList { messages: MessageSummary[]; total: number; hasMore: boolean; page: number; offsets?: Record<string, number> }

/** Place les messages frais en tête et garde, à la suite, les plus anciens déjà chargés. */
function mergeTop(fresh: MessageSummary[], old: MessageSummary[], unified: boolean): MessageSummary[] {
  if (!fresh.length) return [];
  if (!unified) {
    const minUid = Math.min(...fresh.map((m) => m.uid));
    return [...fresh, ...old.filter((m) => m.uid < minUid)];
  }
  // Vue fusionnée : les uid de sources différentes ne se comparent pas, on se repère à la date.
  const ids = new Set(fresh.map((m) => m.uid));
  const oldest = fresh[fresh.length - 1].date ?? '';
  return [...fresh, ...old.filter((m) => !ids.has(m.uid) && (m.date ?? '') < oldest)];
}
const listCache = new Map<string, CachedList>();

// Les listes survivent à la fermeture de l'app : au lancement suivant, la boîte s'affiche tout de suite
// (puis se rafraîchit), et reste consultable sans réseau.
const LISTS_KEY = 'sidmail.lists';
try {
  for (const [k, v] of Object.entries(JSON.parse(localStorage.getItem(LISTS_KEY) || '{}') as Record<string, CachedList>)) listCache.set(k, v);
} catch { /* copie locale illisible : on repart de zéro */ }
let persistTimer: ReturnType<typeof setTimeout> | undefined;
function persistLists() {
  clearTimeout(persistTimer);
  persistTimer = setTimeout(() => {
    // Seule la première page de chaque dossier est gardée, pour les 30 dossiers les plus récents.
    const entries = [...listCache].filter(([k]) => !isMerged(k.slice(k.indexOf('|') + 1))).slice(-30).map(([k, v]) => [k, { ...v, messages: v.messages.slice(0, 50), page: 0, hasMore: v.hasMore || v.messages.length > 50, offsets: undefined }]);
    try { localStorage.setItem(LISTS_KEY, JSON.stringify(Object.fromEntries(entries))); } catch { /* stockage plein : tant pis */ }
  }, 1200);
}
const foldersKey = () => `sidmail.folders.${getAccount()}`;
function savedFolders(): Folder[] {
  try { return JSON.parse(localStorage.getItem(foldersKey()) || '[]'); } catch { return []; }
}
const cacheKey = (folder: string) => `${getAccount()}|${folder}`;

interface Pending { folder: string; uids: number[]; action: ListAction; opts: ActOptions; commit: () => void }

function serverCall(folder: string, uids: number[], action: ListAction, opts: ActOptions) {
  if (action === 'snooze') return api.snooze(folder, uids, opts.until!);
  if (action === 'unsnooze') return api.unsnooze(uids);
  return api.action(folder, uids, action, opts.to);
}

function beacon(p: Pending) {
  const [url, body] = p.action === 'snooze' ? ['/api/snooze', { folder: p.folder, uids: p.uids, until: p.opts.until }]
    : p.action === 'unsnooze' ? ['/api/unsnooze', { uids: p.uids }]
      : ['/api/actions', { folder: p.folder, uids: p.uids, action: p.action, to: p.opts.to }];
  for (const g of bySource(p.uids, p.folder)) {
    const account = g.account ?? getAccount();
    const target = account ? `${url}?account=${encodeURIComponent(account)}` : (url as string);
    const payload = { ...(body as object), uids: g.uids, ...('folder' in (body as object) ? { folder: g.folder } : {}) };
    navigator.sendBeacon(target, new Blob([JSON.stringify(payload)], { type: 'application/json' }));
  }
}

/** État de la boîte : dossiers, liste paginée, sélection et actions (avec annulation). */
export function useMailbox(special: SpecialFolders) {
  const { toast } = useFeedback();
  const [folders, setFolders] = useState<Folder[]>(savedFolders);
  const [folder, setFolder] = useState('INBOX');
  const [query, setQuery] = useState('');
  const [filter, setFilter] = useState<ListFilter>('');
  const [messages, setMessages] = useState<MessageSummary[]>([]);
  const [total, setTotal] = useState(0);
  const [page, setPage] = useState(0);
  const [hasMore, setHasMore] = useState(false);
  const [loading, setLoading] = useState(true);
  const [loadingMore, setLoadingMore] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [selected, setSelected] = useState<Set<number>>(new Set());
  const [openUid, setOpenUid] = useState<number | null>(null);
  const [hidden, setHidden] = useState<Set<string>>(new Set());

  // Référence vers la vue courante, pour ignorer les réponses arrivées trop tard.
  const view = useRef({ folder, query, filter });
  view.current = { folder, query, filter };
  const requestId = useRef(0);
  const pending = useRef(new Set<Pending>());

  /** Positions de reprise dans chaque compte (vue unifiée). */
  const offsets = useRef<Record<string, number>>({});
  const fetchPage = useCallback(async (f: string, p: number, q: string, fl: ListFilter, keepOffsets = false) => {
    if (!isMerged(f)) return api.messages(f, p, q, fl);
    const res = await (f === UNIFIED ? api.unified : api.allMail)(p === 0 ? {} : offsets.current, q, fl);
    if (!keepOffsets) offsets.current = res.offsets;
    return { total: res.total, hasMore: res.hasMore, messages: res.messages, page: p, pageSize: res.messages.length };
  }, []);

  const refreshFolders = useCallback(async () => {
    try {
      const list = await api.folders();
      setFolders(list);
      try { localStorage.setItem(foldersKey(), JSON.stringify(list)); } catch { /* non conservé */ }
    } catch { /* garde l'ancienne liste */ }
  }, []);

  const load = useCallback(async () => {
    const id = ++requestId.current;
    const { folder: f, query: q, filter: fl } = view.current;
    if (isVirtual(f)) { setMessages([]); setTotal(0); setHasMore(false); setLoading(false); return; }
    setError(null);
    const cached = !q && !fl ? listCache.get(cacheKey(f)) : undefined;
    if (cached) {
      // Affichage immédiat de la dernière liste connue, rafraîchie juste après.
      setMessages(cached.messages); setTotal(cached.total); setHasMore(cached.hasMore); setPage(cached.page);
      if (cached.offsets) offsets.current = cached.offsets;
      setLoading(false);
    } else {
      setMessages([]);
      setLoading(true);
    }
    try {
      // Liste déjà affichée depuis le cache : on rafraîchit le haut sans perdre la position de reprise.
      const res = await fetchPage(f, 0, q, fl, !!cached);
      if (id !== requestId.current) return;
      if (cached && res.messages.length) {
        setMessages((old) => mergeTop(res.messages, old, isMerged(f)));
        setTotal(res.total);
        if (cached.page === 0) setHasMore(res.hasMore);
      } else {
        setMessages(res.messages);
        setTotal(res.total);
        setHasMore(res.hasMore);
        setPage(0);
      }
    } catch (e) {
      // Une liste déjà affichée (copie locale) reste à l'écran si le rafraîchissement échoue.
      if (id === requestId.current && !cached) setError((e as Error).message);
    } finally {
      if (id === requestId.current) setLoading(false);
    }
  }, [fetchPage]);

  const loadMore = useCallback(async () => {
    if (!hasMore || loadingMore || loading) return;
    const id = requestId.current;
    const { folder: f, query: q, filter: fl } = view.current;
    setLoadingMore(true);
    try {
      const res = await fetchPage(f, page + 1, q, fl);
      if (id !== requestId.current) return;
      setMessages((old) => {
        const seen = new Set(old.map((m) => m.uid));
        return [...old, ...res.messages.filter((m) => !seen.has(m.uid))];
      });
      setPage(res.page);
      setHasMore(res.hasMore);
      setTotal(res.total);
    } catch (e) {
      toast((e as Error).message, { tone: 'error' });
    } finally {
      setLoadingMore(false);
    }
  }, [hasMore, loadingMore, loading, page, toast, fetchPage]);

  /** Rafraîchit le haut de la liste (nouveaux messages, drapeaux) sans perdre le défilement. */
  const refreshTop = useCallback(async () => {
    const id = requestId.current;
    const { folder: f, query: q, filter: fl } = view.current;
    if (isVirtual(f)) return;
    try {
      const res = await fetchPage(f, 0, q, fl, true);
      if (id !== requestId.current) return;
      setMessages((old) => mergeTop(res.messages, old, isMerged(f)));
      setTotal(res.total);
      if (page === 0) setHasMore(res.hasMore);
    } catch { /* silencieux : rafraîchissement d'arrière-plan */ }
  }, [page, fetchPage]);

  useEffect(() => { load(); }, [folder, query, filter, load]);

  // Préchauffage : quelques secondes après le démarrage, on charge Envoyés et Brouillons en arrière-plan,
  // pour que leur première ouverture soit immédiate elle aussi.
  useEffect(() => {
    const timer = setTimeout(async () => {
      for (const f of [special.sent, special.drafts]) {
        if (!f || listCache.has(cacheKey(f))) continue;
        try {
          const res = await api.messages(f, 0, '', '');
          if (!listCache.has(cacheKey(f))) listCache.set(cacheKey(f), { messages: res.messages, total: res.total, hasMore: res.hasMore, page: 0 });
        } catch { /* sans importance : le dossier se chargera à l'ouverture */ }
      }
    }, 4000);
    return () => clearTimeout(timer);
  }, [special.sent, special.drafts]);

  // Mémorise la vue par défaut du dossier (sans recherche ni filtre).
  useEffect(() => {
    if (loading || query || filter || isVirtual(folder)) return;
    listCache.delete(cacheKey(folder)); // remis en fin de file : le plus récent est gardé en priorité
    listCache.set(cacheKey(folder), { messages, total, hasMore, page, offsets: isMerged(folder) ? offsets.current : undefined });
    persistLists();
  }, [messages, total, hasMore, page, loading, query, filter, folder]);
  useEffect(() => { refreshFolders(); }, [refreshFolders]);

  // Fermeture de l'onglet : on applique tout de suite les actions encore annulables.
  useEffect(() => {
    const flush = () => {
      for (const p of pending.current) beacon(p);
      pending.current.clear();
    };
    window.addEventListener('pagehide', flush);
    return () => window.removeEventListener('pagehide', flush);
  }, []);

  const openFolder = useCallback((path: string) => {
    setFolder(path);
    setQuery('');
    setFilter('');
    setSelected(new Set());
    setOpenUid(null);
  }, []);

  const visible = useMemo(
    () => messages.filter((m) => !hidden.has(`${folder}:${m.uid}`)),
    [messages, hidden, folder],
  );

  const patchMessages = useCallback((uids: number[], patch: Partial<MessageSummary>) => {
    setMessages((list) => list.map((m) => (uids.includes(m.uid) ? { ...m, ...patch } : m)));
  }, []);

  const act = useCallback(async (action: ListAction, uids: number[], opts: ActOptions = {}) => {
    if (!uids.length) return;
    const f = view.current.folder;

    if (!REMOVING.includes(action)) {
      patchMessages(uids, FLAG_PATCH[action as MailAction]!);
      try {
        await api.action(f, uids, action as MailAction);
        refreshFolders();
      } catch (e) {
        toast((e as Error).message, { tone: 'error' });
        load();
      }
      return;
    }

    // Retrait de la liste : effet immédiat à l'écran, envoi au serveur après le délai d'annulation.
    const keys = uids.map((u) => `${f}:${u}`);
    setHidden((h) => new Set([...h, ...keys]));
    setSelected(new Set());
    setOpenUid((current) => {
      if (current === null || !uids.includes(current)) return current;
      const list = visible.filter((m) => !uids.includes(m.uid) || m.uid === current);
      const i = list.findIndex((m) => m.uid === current);
      const next = list.slice(i + 1).find((m) => !uids.includes(m.uid)) || list.slice(0, i).reverse().find((m) => !uids.includes(m.uid));
      return next?.uid ?? null;
    });
    const unhide = () => setHidden((h) => { const n = new Set(h); keys.forEach((k) => n.delete(k)); return n; });

    const entry: Pending = {
      folder: f, uids, action, opts,
      commit: async () => {
        pending.current.delete(entry);
        try {
          await serverCall(f, uids, action, opts);
          if (view.current.folder === f) {
            setMessages((list) => list.filter((m) => !uids.includes(m.uid)));
            setTotal((t) => Math.max(0, t - uids.length));
          }
        } catch (e) {
          toast((e as Error).message, { tone: 'error' });
        } finally {
          unhide();
          refreshFolders();
        }
      },
    };
    pending.current.add(entry);
    const timer = setTimeout(entry.commit, UNDO_DELAY);

    const n = uids.length;
    const label = {
      delete: f === special.trash
        ? tn(n, '{n} message supprimé définitivement', '{n} messages supprimés définitivement')
        : tn(n, '{n} message mis à la corbeille', '{n} messages mis à la corbeille'),
      archive: tn(n, '{n} message archivé', '{n} messages archivés'),
      spam: tn(n, '{n} message signalé comme spam', '{n} messages signalés comme spam'),
      notspam: tn(n, '{n} message remis dans la boîte de réception', '{n} messages remis dans la boîte de réception'),
      move: tn(n, '{n} message déplacé vers {folder}', '{n} messages déplacés vers {folder}', { folder: opts.toLabel || opts.to || '' }),
      snooze: tn(n, 'Rappel {when} : {n} message mis de côté', 'Rappel {when} : {n} messages mis de côté', { when: formatWhen(opts.until || 0) }),
      unsnooze: tn(n, '{n} message remis à sa place', '{n} messages remis à sa place'),
    }[action as 'delete'];
    toast(label, {
      duration: UNDO_DELAY,
      action: {
        label: t('Annuler'),
        onClick: () => { clearTimeout(timer); pending.current.delete(entry); unhide(); },
      },
    });
  }, [patchMessages, refreshFolders, toast, load, visible, special.trash]);

  return {
    folders, folder, query, filter, messages: visible, total, hasMore, loading, loadingMore, error,
    selected, openUid,
    setQuery, setFilter, setSelected, setOpenUid, openFolder,
    load, loadMore, refreshTop, refreshFolders, patchMessages, act,
  };
}

export type Mailbox = ReturnType<typeof useMailbox>;
