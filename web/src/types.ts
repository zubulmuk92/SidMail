export interface Address {
  name: string;
  address: string;
}

export interface Folder {
  path: string;
  name: string;
  delimiter: string;
  parent: string | null;
  specialUse: string | null;
  unseen: number;
  total: number;
  selectable: boolean;
}

export interface MessageSummary {
  uid: number;
  folder: string;
  messageId: string | null;
  threadKey: string;
  subject: string;
  date: string | null;
  from: Address | null;
  to: Address[];
  cc: Address[];
  size: number;
  seen: boolean;
  flagged: boolean;
  answered: boolean;
  draft: boolean;
  hasAttachments: boolean;
  snippet: string;
  category?: Category;
  /** Expéditeur qui écrit depuis peu et à qui on n'a jamais écrit. */
  firstContact?: boolean;
  /** Date limite annoncée dans le message (AAAA-MM-JJ). */
  deadline?: string;
  /** Boîte unifiée : compte d'où vient le message (son uid est alors un identifiant global). */
  account?: string;
}

export type Category = 'person' | 'newsletter' | 'notification';

export interface MessagePage {
  total: number;
  page: number;
  pageSize: number;
  hasMore: boolean;
  messages: MessageSummary[];
}

export interface Invite {
  summary?: string;
  /** Format iCalendar : "20261203T140000", "20261203T130000Z" ou "20261203" (journée entière). */
  start: string;
  end?: string;
  location?: string;
  organizer?: string;
  cancelled: boolean;
  uid?: string;
  organizerEmail?: string;
  /** L'organisateur attend une réponse (accepter, refuser, peut-être). */
  request?: boolean;
  /** Rang de la pièce jointe .ics. */
  index: number;
}

export type Card =
  | { kind: 'code'; value: string }
  | { kind: 'parcel'; carrier: string; number: string; url: string }
  | { kind: 'invoice'; amount: string };

/** Expéditeur de la boîte de réception et ce qu'il y occupe (grand ménage). */
export interface SenderStat {
  address: string;
  name: string;
  count: number;
  size: number;
  unsubscribe: string | null;
}

/** Assistant facultatif : modèle de langage sur ce PC ou service en ligne. */
export interface AssistConfig {
  mode: 'off' | 'local' | 'online';
  localUrl: string;
  localModel: string;
  onlineUrl: string;
  onlineModel: string;
}

export interface Attachment {
  index: number;
  filename: string;
  size: number;
  contentType: string;
}

export interface Message {
  uid: number;
  folder: string;
  subject: string;
  date: string | null;
  messageId: string | null;
  inReplyTo: string | null;
  references: string[];
  from: Address | null;
  to: Address[];
  cc: Address[];
  bcc: Address[];
  replyTo: Address | null;
  html: string;
  text: string;
  seen: boolean;
  flagged: boolean;
  draft: boolean;
  attachments: Attachment[];
  inline: Record<string, string>;
  hasRemoteContent: boolean;
  unsubscribe: string | null;
  /** Invitation d'agenda jointe au message. */
  invite?: Invite | null;
  /** Date limite annoncée dans le message (AAAA-MM-JJ). */
  deadline?: string | null;
  /** Ce que le message contient d'utile en un coup d'œil : code de connexion, colis, facture. */
  cards?: Card[];
  /** Compte auquel appartient le message. */
  account?: string;
}

export interface Settings {
  displayName: string;
  signature: string;
  trustedSenders: string[];
  hiddenFolders: string[];
  notifications: boolean;
  theme: 'system' | 'light' | 'dark' | 'sepia' | 'black';
  accent: string;
  density: 'comfortable' | 'compact';
  conversations: boolean;
  undoSendSeconds: number;
  templates: Template[];
  launchAtStartup?: boolean;
  language?: 'system' | 'fr' | 'en';
  /** Assombrir le contenu des mails en thème sombre. */
  darkMails?: boolean;
  /** Classement choisi pour certains expéditeurs (adresse en minuscules). */
  senderCategories?: Record<string, Category>;
  textSize?: 'normal' | 'large' | 'larger';
  savedSearches?: { name: string; query: string }[];
  /** Archiver un message après y avoir répondu. */
  archiveAfterReply?: boolean;
  rules?: Rule[];
  readingPane?: 'right' | 'bottom';
  /** Raccourcis clavier modifiés (action -> touche). */
  shortcuts?: Record<string, string>;
  /** Signature propre à certains comptes (identifiant du compte -> HTML). */
  signatures?: Record<string, string>;
  assist?: AssistConfig;
  /** Conversations ignorées : leurs nouveaux messages sont archivés sans notification. */
  mutedThreads?: { key: string; subject: string }[];
  /** Notes privées par conversation, gardées sur ce PC. */
  notes?: Record<string, string>;
  /** Heures calmes : pas de notification entre ces deux heures. */
  quietHours?: boolean;
  quietFrom?: string;
  quietTo?: string;
  /** Expéditeurs prioritaires (adresses en minuscules). */
  vips?: string[];
}

/** Règle automatique appliquée aux nouveaux messages de la boîte de réception. */
export interface Rule {
  id: string;
  enabled: boolean;
  from: string;
  to: string;
  subject: string;
  action: 'move' | 'trash' | 'read' | 'star';
  folder: string;
  /** Compte concerné (vide : tous). */
  account: string;
}

/** Message envoyé dont on attend une réponse. */
export interface Followup {
  id: string;
  account: string;
  subject: string;
  to: Address[];
  sentAt: number;
  due: number;
  overdue: boolean;
}

export interface Template {
  id: string;
  name: string;
  html: string;
}

export interface SpecialFolders {
  sent: string | null;
  drafts: string | null;
  trash: string | null;
  junk: string | null;
  archive: string | null;
  snoozed: string | null;
}

export interface AccountInfo {
  id: string;
  user: string;
  name: string;
  provider: string | null;
  special?: SpecialFolders;
  unseen?: number;
}

export type Security = 'tls' | 'starttls';
export interface ServerConfig { host: string; port: number; security: Security }

export interface Discovery {
  found: boolean;
  source: string;
  provider: string | null;
  providerName: string | null;
  username: string;
  imap: ServerConfig;
  smtp: ServerConfig;
  auth: 'password' | 'appPassword' | 'oAuthMicrosoft';
  help: string | null;
  acceptInvalidCerts: boolean;
  /** Connexion par le navigateur disponible chez ce fournisseur. */
  oauth: 'microsoft' | 'google' | null;
}

export interface Bootstrap {
  accounts?: AccountInfo[];
  user: string;
  settings: Settings;
  special: SpecialFolders;
  /** Application de bureau : notifications gérées par Windows. */
  native?: boolean;
  /** Aucun compte enregistré : afficher l'écran de connexion. */
  needsLogin?: boolean;
  /** Version plus récente prête à être installée. */
  update?: string | null;
  /** Version installée. */
  version?: string;
  /** Une clé est enregistrée pour le service en ligne de l'assistant. */
  assistKey?: boolean;
}

/** Pièce jointe côté navigateur, contenu en base64. */
export interface LocalAttachment {
  id: string;
  filename: string;
  contentType: string;
  size: number;
  content: string;
}

export interface Draft {
  to: Address[];
  cc: Address[];
  bcc: Address[];
  subject: string;
  html: string;
  attachments: LocalAttachment[];
  draftUid?: number | null;
  inReplyTo?: string | null;
  references?: string[];
  replyTo?: { folder: string; uid: number } | null;
  /** Compte expéditeur (plusieurs comptes). */
  fromAccount?: string;
  /** Me prévenir si personne n'a répondu au bout de ce nombre de jours. */
  followUpDays?: number | null;
}

export interface OutboxJob {
  id: string;
  account?: string;
  sendAt: number;
  createdAt: number;
  error: string | null;
  to: Address[];
  cc: Address[];
  bcc: Address[];
  subject: string;
  attachments: string[];
}

export interface Snooze {
  messageId: string;
  until: number;
  returnTo: string;
}

export interface SearchGroup {
  folder: string;
  total: number;
  messages: MessageSummary[];
}

export type MailAction = 'read' | 'unread' | 'flag' | 'unflag' | 'move' | 'archive' | 'spam' | 'notspam' | 'delete';
export type ListFilter = '' | 'unread' | 'flagged' | 'attachments';

export type ServerEvent =
  | { type: 'new'; folder: string; account?: string; count: number; latest: { from: Address | null; subject: string } | null }
  | { type: 'changed'; folder: string; account?: string }
  | { type: 'outbox' }
  | { type: 'followups' }
  | { type: 'followup'; subject: string }
  | { type: 'update'; version: string }
  | { type: 'sent'; subject: string }
  | { type: 'outbox-error'; subject: string; error: string };
