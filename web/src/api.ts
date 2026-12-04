import type {
  AccountInfo, Address, Bootstrap, Discovery, Followup, ServerConfig, Draft, Folder, ListFilter, MailAction, Message, MessagePage, MessageSummary, OutboxJob, SearchGroup, SenderStat, Settings, Snooze,
} from './types';
import { t } from './i18n';

/** Compte courant : chaque requête le désigne au serveur. */
let currentAccount: string | null = null;
export const setAccount = (id: string | null) => { currentAccount = id; };
export const getAccount = () => currentAccount;

// ---- Vues fusionnées ---------------------------------------------------------------
// La boîte unifiée (boîtes de réception de tous les comptes) et « Tous les mails » (tous les dossiers
// d'un compte) mêlent des messages dont les uid peuvent se répéter. Chacun reçoit donc un identifiant
// global (rang de sa source (compte, dossier) + uid), que cette couche retraduit en (compte, dossier, uid réel)
// à chaque appel : le reste de l'interface manipule des uid comme d'habitude.
export const UNIFIED = '*unified*';
export const ALL_MAIL = '*all*';
export const isMerged = (folder: string) => folder === UNIFIED || folder === ALL_MAIL;
const SHIFT = 2 ** 32;
const sources: { account: string; folder: string }[] = [];
const encodeUid = (account: string, folder: string, uid: number) => {
  let i = sources.findIndex((s) => s.account === account && s.folder === folder);
  if (i < 0) i = sources.push({ account, folder }) - 1;
  return (i + 1) * SHIFT + uid;
};
/** (compte, dossier, uid réel) d'un uid éventuellement global. */
export const locate = (uid: number): { account: string | undefined; folder: string | undefined; uid: number } =>
  (uid >= SHIFT ? { ...sources[Math.floor(uid / SHIFT) - 1], uid: uid % SHIFT } : { account: undefined, folder: undefined, uid });
/** Regroupe des uid par (compte, dossier réel) ; `folder` est le dossier affiché. */
export function bySource(uids: number[], folder: string): { account: string | undefined; folder: string; uids: number[] }[] {
  const groups = new Map<string, { account: string | undefined; folder: string; uids: number[] }>();
  for (const u of uids) {
    const l = locate(u);
    const f = l.folder ?? realFolder(folder);
    const g = groups.get(`${l.account}|${f}`) ?? { account: l.account, folder: f, uids: [] };
    g.uids.push(l.uid);
    groups.set(`${l.account}|${f}`, g);
  }
  return [...groups.values()];
}
const realFolder = (folder: string) => (isMerged(folder) ? 'INBOX' : folder);
const mergedPage = async (path: string, offsets: Record<string, number>, q: string, filter: ListFilter) => {
  const res = await request<{ total: number; hasMore: boolean; messages: MessageSummary[]; offsets: Record<string, number> }>(
    'GET', `${path}?${qs({ offsets: JSON.stringify(offsets), q, filter })}`);
  return { ...res, messages: res.messages.map((m) => ({ ...m, uid: encodeUid(m.account!, m.folder, m.uid) })) };
};

async function request<T>(method: string, path: string, body?: unknown, account?: string): Promise<T> {
  const headers: Record<string, string> = {};
  if (body) headers['Content-Type'] = 'application/json';
  const acc = account ?? currentAccount;
  if (acc) headers['X-Account'] = acc;
  const res = await fetch(`/api${path}`, {
    method,
    headers,
    body: body ? JSON.stringify(body) : undefined,
  });
  const data = await res.json().catch(() => ({}));
  if (res.status === 403) throw new Error(t("Session de l'application expirée : quitte SidMail (icône près de l'horloge) puis relance-le."));
  if (!res.ok) throw new Error(data.error || t('Erreur {status}', { status: res.status }));
  return data as T;
}

const qs = (params: Record<string, string | number | undefined>) =>
  new URLSearchParams(Object.entries(params).filter(([, v]) => v !== undefined && v !== '').map(([k, v]) => [k, String(v)])).toString();

const draftBody = (d: Draft) => ({
  to: d.to, cc: d.cc, bcc: d.bcc, subject: d.subject, html: d.html,
  attachments: d.attachments.map(({ filename, contentType, content }) => ({ filename, contentType, content })),
  draftUid: d.draftUid, inReplyTo: d.inReplyTo, references: d.references, replyTo: d.replyTo, followUpDays: d.followUpDays,
});

const messageCache = new Map<string, Promise<Message>>();

export const api = {
  bootstrap: () => request<Bootstrap>('GET', '/bootstrap'),
  discover: (email: string) => request<Discovery>('POST', '/discover', { email }),
  addAccount: (p: { email: string; password: string; name: string; username: string; imap: ServerConfig; smtp: ServerConfig; acceptInvalidCerts: boolean; provider: string | null }) =>
    request<{ ok: boolean; id: string }>('POST', '/login', p),
  accounts: () => request<AccountInfo[]>('GET', '/accounts'),
  oauthStart: (provider: 'microsoft' | 'google', email: string) => request<{ url: string; state: string }>('POST', '/oauth/start', { provider, email }),
  oauthStatus: (state: string) => request<{ done: boolean; id?: string; error?: string }>('GET', `/oauth/status?state=${encodeURIComponent(state)}`),
  removeAccount: (id: string) => request('DELETE', `/accounts/${encodeURIComponent(id)}`),
  saveSettings: (s: Partial<Settings>) => request<Settings>('PUT', '/settings', s),

  folders: () => request<Folder[]>('GET', '/folders'),
  createFolder: (path: string) => request('POST', '/folders', { path }),
  renameFolder: (path: string, newPath: string) => request('PATCH', '/folders', { path, newPath }),
  deleteFolder: (path: string) => request('DELETE', `/folders?${qs({ path })}`),
  emptyFolder: (folder: string) => request('POST', '/folders/empty', { folder }),
  markFolderRead: (folder: string) => request<{ ok: boolean; count: number }>('POST', '/folders/read', { folder }),

  messages: (folder: string, page: number, q: string, filter: ListFilter) =>
    request<MessagePage>('GET', `/messages?${qs({ folder, page, q, filter })}`),
  /** Message complet, gardé en mémoire : rouvrir ou précharger un message ne refait pas l'aller-retour. */
  message: (folder: string, uid: number): Promise<Message> => {
    const key = `${currentAccount}|${folder}|${uid}`;
    const hit = messageCache.get(key);
    if (hit) { messageCache.delete(key); messageCache.set(key, hit); return hit; }
    const at = locate(uid);
    // peek : la lecture ne marque pas le message comme lu (c'est l'ouverture réelle qui le fait).
    const p = request<Message>('GET', `/messages/${at.uid}?${qs({ folder: at.folder ?? realFolder(folder), peek: 1 })}`, undefined, at.account)
      .then((m) => ({ ...m, account: at.account ?? currentAccount ?? undefined }));
    messageCache.set(key, p);
    p.catch(() => messageCache.delete(key));
    if (messageCache.size > 80) messageCache.delete(messageCache.keys().next().value!);
    return p;
  },
  prefetch: (folder: string, uid: number) => { api.message(folder, uid).catch(() => {}); },
  forgetMessage: (folder: string, uid: number) => { messageCache.delete(`${currentAccount}|${folder}|${uid}`); },
  attachmentUrl: (folder: string, uid: number, index: number, inline = false, account?: string) =>
    `/api/messages/${uid}/attachments/${index}?${qs({ folder: realFolder(folder), inline: inline ? 1 : undefined, account: account ?? currentAccount ?? undefined })}`,
  /** Message d'origine : affichage brut, ou téléchargement en .eml. */
  rawUrl: (folder: string, uid: number, download: boolean, account?: string) =>
    `/api/messages/${uid}/raw?${qs({ folder: realFolder(folder), download: download ? 1 : undefined, account: account ?? currentAccount ?? undefined })}`,
  action: async (folder: string, uids: number[], action: MailAction, to?: string) => {
    for (const g of bySource(uids, folder)) {
      if (action === 'move' && g.folder === to) continue;
      await request('POST', '/actions', { folder: g.folder, uids: g.uids, action, to }, g.account);
    }
    return { ok: true };
  },
  /** Boîte unifiée : une page de messages de tous les comptes, à partir des positions données. */
  unified: (offsets: Record<string, number>, q: string, filter: ListFilter) => mergedPage('/unified', offsets, q, filter),
  /** Tous les mails du compte courant : une page de messages de tous ses dossiers. */
  allMail: (offsets: Record<string, number>, q: string, filter: ListFilter) => mergedPage('/all', offsets, q, filter),

  send: (d: Draft, sendAt?: number) => request<{ ok: boolean; queued?: OutboxJob }>('POST', '/send', { ...draftBody(d), sendAt }, d.fromAccount),
  outbox: () => request<OutboxJob[]>('GET', '/outbox'),
  cancelOutbox: (id: string) => request<{ draft: Draft }>('DELETE', `/outbox/${id}`),
  sendOutboxNow: (id: string) => request('POST', `/outbox/${id}/send`),
  saveDraft: (d: Draft) => request<{ uid: number | null; folder: string }>('POST', '/drafts', draftBody(d), d.fromAccount),
  deleteDraft: (uid: number, account?: string) => request('DELETE', `/drafts/${uid}`, undefined, account),

  /** Fil d'une conversation ; `view` est le dossier affiché, `folder` celui du message ouvert. */
  thread: async (view: string, key: string, account?: string, folder = realFolder(view)) => {
    const list = await request<MessageSummary[]>('GET', `/thread?${qs({ folder, key })}`, undefined, account);
    // Fil ouvert depuis une vue fusionnée : ses messages reçoivent eux aussi un identifiant global.
    return account && isMerged(view) ? list.map((m) => ({ ...m, account, uid: encodeUid(account, m.folder, m.uid) })) : list;
  },
  search: (q: string) => request<SearchGroup[]>('GET', `/search?${qs({ q })}`),
  snoozes: () => request<Snooze[]>('GET', '/snoozes'),
  snooze: async (folder: string, uids: number[], until: number) => {
    for (const g of bySource(uids, folder)) await request('POST', '/snooze', { folder: g.folder, uids: g.uids, until }, g.account);
  },
  unsnooze: (uids: number[]) => request('POST', '/unsnooze', { uids }),

  contacts: (q: string) => request<Address[]>('GET', `/contacts?${qs({ q })}`),

  /** Répond à une invitation d'agenda : la réponse part par mail à l'organisateur. */
  inviteReply: (m: Message, index: number, response: 'accepted' | 'tentative' | 'declined') =>
    request('POST', '/invite/reply', { folder: realFolder(m.folder), uid: m.uid, index, response }, m.account),
  followups: () => request<Followup[]>('GET', '/followups'),
  removeFollowup: (id: string) => request('DELETE', `/followups?${qs({ id })}`),
  /** Grand ménage : expéditeurs de la boîte de réception, par volume. */
  senders: () => request<SenderStat[]>('GET', '/senders'),
  trashSender: (address: string) => request<{ count: number }>('POST', '/senders/trash', { address }),

  // Assistant (désactivé par défaut). Les messages sont désignés par leur dossier et leur uid réels.
  assistKey: (key: string) => request<{ assistKey: boolean }>('PUT', '/assist/key', { key }),
  assistTest: () => request<{ answer: string }>('POST', '/assist/test'),
  summarize: (messages: MessageSummary[], account?: string) =>
    request<{ text: string }>('POST', '/assist/summarize', { messages: messages.map((m) => ({ folder: realFolder(m.folder), uid: locate(m.uid).uid })) }, account),
  suggestReply: (messages: MessageSummary[], hint: string, account?: string) =>
    request<{ text: string }>('POST', '/assist/reply', { messages: messages.map((m) => ({ folder: realFolder(m.folder), uid: locate(m.uid).uid })), hint }, account),
  smartSearch: (q: string) => request<{ query: string }>('POST', '/assist/search', { q }),
  translate: (m: Message) => request<{ text: string }>('POST', '/assist/translate', { messages: [{ folder: realFolder(m.folder), uid: m.uid }] }, m.account),
  rewrite: (text: string, style: 'fix' | 'shorter' | 'formal' | 'friendly') => request<{ text: string }>('POST', '/assist/rewrite', { q: text, hint: style }),

  installUpdate: () => request('POST', '/update/install'),
  checkUpdate: () => request<{ version: string | null }>('POST', '/update/check'),
  /** Applique les règles aux messages déjà reçus (dry : compte seulement). */
  runRules: (dry: boolean) => request<{ count: number }>('POST', '/rules/run', { dry }),
};
