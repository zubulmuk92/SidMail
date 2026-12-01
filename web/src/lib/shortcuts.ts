/** Raccourcis à une touche, modifiables dans la fenêtre « Raccourcis clavier ». */
export const SHORTCUT_ACTIONS = [
  { id: 'compose', key: 'c', label: 'Nouveau message' },
  { id: 'search', key: '/', label: 'Rechercher' },
  { id: 'next', key: 'j', label: 'Message suivant' },
  { id: 'prev', key: 'k', label: 'Message précédent' },
  { id: 'reply', key: 'r', label: 'Répondre' },
  { id: 'replyAll', key: 'a', label: 'Répondre à tous' },
  { id: 'forward', key: 'f', label: 'Transférer' },
  { id: 'archive', key: 'e', label: 'Archiver' },
  { id: 'delete', key: '#', label: 'Supprimer' },
  { id: 'star', key: 's', label: 'Suivre / ne plus suivre' },
  { id: 'unread', key: 'u', label: 'Marquer comme non lu' },
  { id: 'read', key: 'i', label: 'Marquer comme lu' },
  { id: 'snooze', key: 'h', label: 'Me le rappeler plus tard' },
  { id: 'select', key: 'x', label: 'Sélectionner le message ouvert' },
] as const;

export type ShortcutId = (typeof SHORTCUT_ACTIONS)[number]['id'];

/** Touches réservées aux raccourcis fixes. */
export const RESERVED_KEYS = ['?', '[', 'g'];

/** Touche de chaque action, réglages de l'utilisateur compris. */
export function shortcutKeys(custom: Record<string, string> | undefined): Record<ShortcutId, string> {
  return Object.fromEntries(SHORTCUT_ACTIONS.map((a) => [a.id, custom?.[a.id] || a.key])) as Record<ShortcutId, string>;
}
