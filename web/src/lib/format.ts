import { getLang, locale, t } from '../i18n';
import type { Address, Folder, LocalAttachment, SpecialFolders } from '../types';

const DAY = 86_400_000;
const startOfDay = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();

/** Date courte pour la liste : heure si aujourd'hui, jour si cette semaine, sinon date. */
export function shortDate(value: string | null): string {
  if (!value) return '';
  const d = new Date(value);
  const diff = startOfDay(new Date()) - startOfDay(d);
  if (diff <= 0) return d.toLocaleTimeString(locale(), { hour: '2-digit', minute: '2-digit' });
  if (diff === DAY) return t('Hier');
  if (diff < 7 * DAY) return d.toLocaleDateString(locale(), { weekday: 'short' });
  if (d.getFullYear() === new Date().getFullYear()) return d.toLocaleDateString(locale(), { day: 'numeric', month: 'short' });
  return d.toLocaleDateString(locale(), { day: '2-digit', month: '2-digit', year: '2-digit' });
}

export const longDate = (value: string | null) =>
  value ? new Date(value).toLocaleString(locale(), { weekday: 'long', day: 'numeric', month: 'long', year: 'numeric', hour: '2-digit', minute: '2-digit' }) : '';

/** Libellé du groupe de dates dans la liste. */
export function dateGroup(value: string | null): string {
  if (!value) return t('Sans date');
  const d = new Date(value);
  const today = startOfDay(new Date());
  const day = startOfDay(d);
  if (day >= today) return t("Aujourd'hui");
  if (day === today - DAY) return t('Hier');
  if (day > today - 7 * DAY) return t('Cette semaine');
  const now = new Date();
  if (d.getFullYear() === now.getFullYear() && d.getMonth() === now.getMonth()) return t('Ce mois-ci');
  const label = d.toLocaleDateString(locale(), { month: 'long', year: 'numeric' });
  return label[0].toUpperCase() + label.slice(1);
}

export function fileSize(bytes: number): string {
  if (bytes < 1024) return t('{n} o', { n: bytes });
  if (bytes < 1024 * 1024) return t('{n} Ko', { n: Math.round(bytes / 1024) });
  return t('{n} Mo', { n: (bytes / 1024 / 1024).toLocaleString(locale(), { maximumFractionDigits: 1 }) });
}

export const displayName = (a: Address | null | undefined) => (a ? a.name || a.address.split('@')[0] : t('Inconnu'));
export const fullAddress = (a: Address) => (a.name ? `${a.name} <${a.address}>` : a.address);

export function initials(a: Address | null | undefined): string {
  const name = displayName(a).replace(/[^\p{L}\p{N} ]/gu, ' ').trim();
  const parts = name.split(/\s+/).filter(Boolean);
  return ((parts[0]?.[0] || '?') + (parts.length > 1 ? parts[parts.length - 1][0] : '')).toUpperCase();
}

export function avatarHue(key: string): number {
  let h = 0;
  for (const ch of key) h = (h * 31 + ch.charCodeAt(0)) % 360;
  return h;
}

// ---- Dossiers -----------------------------------------------------------------------
export type FolderKind = 'inbox' | 'snoozed' | 'drafts' | 'sent' | 'archive' | 'junk' | 'trash' | 'custom';

export function folderKind(path: string, special: SpecialFolders): FolderKind {
  if (path === 'INBOX') return 'inbox';
  for (const k of ['snoozed', 'drafts', 'sent', 'archive', 'junk', 'trash'] as const) if (special[k] === path) return k;
  return 'custom';
}

const LABELS: Record<Exclude<FolderKind, 'custom'>, string> = {
  inbox: 'Boîte de réception', snoozed: 'Rappels', drafts: 'Brouillons', sent: 'Envoyés', archive: 'Archives', junk: 'Spam', trash: 'Corbeille',
};

export function folderLabel(folder: Pick<Folder, 'path' | 'name'>, special: SpecialFolders): string {
  const kind = folderKind(folder.path, special);
  return kind === 'custom' ? folder.name : t(LABELS[kind]);
}

export const SYSTEM_ORDER: FolderKind[] = ['inbox', 'snoozed', 'drafts', 'sent', 'archive', 'junk', 'trash'];

// ---- Divers -------------------------------------------------------------------------
export function fileToAttachment(file: Blob & { name?: string }, name?: string): Promise<LocalAttachment> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve({
      id: crypto.randomUUID(),
      filename: name || file.name || 'fichier',
      contentType: file.type || 'application/octet-stream',
      size: file.size,
      content: String(reader.result).split(',')[1] || '',
    });
    reader.onerror = () => reject(reader.error);
    reader.readAsDataURL(file);
  });
}

export const escapeHtml = (s: string) =>
  s.replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]!);

/** Texte brut vers HTML lisible, avec liens cliquables. */
export function textToHtml(text: string): string {
  return escapeHtml(text).replace(/(https?:\/\/[^\s<]+)/g, '<a href="$1">$1</a>');
}

/** Ajoute un préfixe Re:/Tr: sans le doubler. */
export function prefixSubject(prefix: 'Re:' | 'Tr:', subject: string): string {
  const re = prefix === 'Re:' ? /^(re|réf|ref)\s*:/i : /^(tr|fwd?)\s*:/i;
  // Transfert : « Tr: » en français, « Fwd: » en anglais.
  const shown = prefix === 'Tr:' && getLang() === 'en' ? 'Fwd:' : prefix;
  return re.test(subject.trim()) ? subject : `${shown} ${subject}`;
}

/** Le thème affiché est-il sombre (réglage, ou système) ? */
export function isDarkTheme(): boolean {
  const forced = document.documentElement.dataset.theme;
  return forced ? forced === 'dark' : matchMedia('(prefers-color-scheme: dark)').matches;
}

export const cx = (...c: (string | false | null | undefined)[]) => c.filter(Boolean).join(' ');

/** Recherche tolérante : sans accents ni majuscules. */
export const normalize = (s: string) => s.normalize('NFD').replace(/\p{Diacritic}/gu, '').toLowerCase();

/** Couleurs d'accent proposées dans les réglages. */
export const ACCENTS: { name: string; value: string }[] = [
  { name: 'Indigo', value: '#5b5bd6' },
  { name: 'Bleu', value: '#2f6fed' },
  { name: 'Violet', value: '#8e4ec6' },
  { name: 'Rose', value: '#d6409f' },
  { name: 'Rouge', value: '#e5484d' },
  { name: 'Orange', value: '#f76b15' },
  { name: 'Vert', value: '#30a46c' },
  { name: 'Sarcelle', value: '#12a594' },
  { name: 'Graphite', value: '#4a5568' },
];
