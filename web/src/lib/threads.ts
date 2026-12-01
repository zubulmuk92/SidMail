import { t } from '../i18n';
import type { Address, MessageSummary } from '../types';

export interface ThreadRow {
  key: string;
  /** Message le plus récent du fil dans ce dossier : c'est lui qu'on ouvre. */
  latest: MessageSummary;
  /** Messages du fil présents dans la liste, du plus récent au plus ancien. */
  messages: MessageSummary[];
  uids: number[];
  unread: boolean;
  flagged: boolean;
  answered: boolean;
  hasAttachments: boolean;
}

/**
 * Regroupe les messages chargés par conversation, dans l'ordre de la liste (plus récent d'abord).
 * Sans regroupement, chaque message forme sa propre ligne.
 */
export function groupThreads(messages: MessageSummary[], enabled: boolean): ThreadRow[] {
  const rows: ThreadRow[] = [];
  const byKey = new Map<string, ThreadRow>();
  for (const m of messages) {
    const key = enabled ? m.threadKey : `${m.folder}:${m.uid}`;
    let row = byKey.get(key);
    if (!row) {
      row = { key, latest: m, messages: [], uids: [], unread: false, flagged: false, answered: false, hasAttachments: false };
      byKey.set(key, row);
      rows.push(row);
    }
    row.messages.push(m);
    row.uids.push(m.uid);
    row.unread ||= !m.seen;
    row.flagged ||= m.flagged;
    row.answered ||= m.answered;
    row.hasAttachments ||= m.hasAttachments;
  }
  return rows;
}

/** Participants d'un fil (expéditeurs, du plus ancien au plus récent), "moi" pour l'utilisateur. */
export function participants(row: ThreadRow, user: string, useRecipients: boolean): string {
  const me = user.toLowerCase();
  const people: Address[] = useRecipients
    ? row.messages.flatMap((m) => m.to)
    : [...row.messages].reverse().map((m) => m.from).filter((a): a is Address => !!a);
  const names: string[] = [];
  for (const a of people) {
    const name = a.address.toLowerCase() === me ? t('moi') : (a.name || a.address.split('@')[0]).split(/[ ,]/)[0];
    if (!names.includes(name)) names.push(name);
  }
  if (names.length <= 3) return names.join(', ');
  return `${names[0]}, ${names[1]} … ${names[names.length - 1]}`;
}
