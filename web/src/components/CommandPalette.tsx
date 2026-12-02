import { useEffect, useMemo, useRef, useState } from 'react';
import {
  CalendarClock, Folder as FolderIcon, Keyboard, MessagesSquare, Moon, PenSquare, Rows3, Search, Settings as SettingsIcon, Sun,
  type LucideIcon, Eraser } from 'lucide-react';
import { api } from '../api';
import { cx, displayName, folderLabel, normalize, shortDate } from '../lib/format';
import type { Folder, MessageSummary, SearchGroup, Settings, SpecialFolders } from '../types';
import { Avatar, Spinner } from './ui';
import { t } from '../i18n';

interface Command {
  id: string;
  label: string;
  icon: LucideIcon;
  hint?: string;
  run: () => void;
}

interface Props {
  folders: Folder[];
  special: SpecialFolders;
  settings: Settings;
  outboxCount: number;
  onClose: () => void;
  onCompose: () => void;
  onOpenFolder: (path: string) => void;
  onOpenResult: (m: MessageSummary) => void;
  onSettings: () => void;
  onShortcuts: () => void;
  onCleanup: () => void;
  onSettingsChange: (patch: Partial<Settings>) => void;
}

/** Palette Ctrl+K : commandes, navigation entre dossiers et recherche dans tous les dossiers. */
export function CommandPalette(props: Props) {
  const { folders, special, settings, onClose } = props;
  const ref = useRef<HTMLDialogElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const [q, setQ] = useState('');
  const [active, setActive] = useState(0);
  const [results, setResults] = useState<SearchGroup[]>([]);
  const [searching, setSearching] = useState(false);

  useEffect(() => { ref.current?.showModal(); }, []);

  const commands = useMemo<Command[]>(() => {
    const go = (path: string) => () => props.onOpenFolder(path);
    const dark = settings.theme === 'dark' || settings.theme === 'black' || (settings.theme === 'system' && matchMedia('(prefers-color-scheme: dark)').matches);
    const list: Command[] = [
      { id: 'compose', label: t('Nouveau message'), icon: PenSquare, hint: 'C', run: props.onCompose },
      ...folders.filter((f) => f.selectable && !settings.hiddenFolders.includes(f.path)).map((f) => ({
        id: `go:${f.path}`, label: t('Aller à {folder}', { folder: folderLabel(f, special) }), icon: FolderIcon, run: go(f.path),
      })),
    ];
    if (props.outboxCount) list.push({ id: 'go:outbox', label: t('Aller à Programmés'), icon: CalendarClock, run: go('__outbox__') });
    list.push(
      { id: 'theme', label: dark ? t('Passer en thème clair') : t('Passer en thème sombre'), icon: dark ? Sun : Moon, run: () => props.onSettingsChange({ theme: dark ? 'light' : 'dark' }) },
      { id: 'threads', label: settings.conversations ? t('Désactiver la vue conversations') : t('Activer la vue conversations'), icon: MessagesSquare, run: () => props.onSettingsChange({ conversations: !settings.conversations }) },
      { id: 'density', label: settings.density === 'compact' ? t('Affichage confortable') : t('Affichage compact'), icon: Rows3, run: () => props.onSettingsChange({ density: settings.density === 'compact' ? 'comfortable' : 'compact' }) },
      { id: 'cleanup', label: t('Grand ménage'), icon: Eraser, run: props.onCleanup },
      { id: 'settings', label: t('Réglages'), icon: SettingsIcon, run: props.onSettings },
      { id: 'shortcuts', label: t('Raccourcis clavier'), icon: Keyboard, hint: '?', run: props.onShortcuts },
    );
    return list;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [folders, special, settings, props.outboxCount]);

  const needle = normalize(q.trim());
  const matched = needle ? commands.filter((c) => normalize(c.label).includes(needle)).slice(0, 6) : commands.slice(0, 8);

  // Recherche dans tous les dossiers après une courte pause.
  useEffect(() => {
    const query = q.trim();
    if (query.length < 2) { setResults([]); setSearching(false); return; }
    setSearching(true);
    let cancelled = false;
    const t = setTimeout(() => {
      api.search(query)
        .then((r) => { if (!cancelled) setResults(r); })
        .catch(() => { if (!cancelled) setResults([]); })
        .finally(() => { if (!cancelled) setSearching(false); });
    }, 350);
    return () => { cancelled = true; clearTimeout(t); };
  }, [q]);

  const flat: ({ kind: 'command'; command: Command } | { kind: 'result'; message: MessageSummary })[] = [
    ...matched.map((command) => ({ kind: 'command' as const, command })),
    ...results.flatMap((g) => g.messages.map((message) => ({ kind: 'result' as const, message }))),
  ];

  useEffect(() => { setActive(0); }, [q, results]);
  useEffect(() => {
    listRef.current?.querySelector('[data-active="true"]')?.scrollIntoView({ block: 'nearest' });
  }, [active]);

  const run = (i: number) => {
    const item = flat[i];
    if (!item) return;
    onClose();
    if (item.kind === 'command') item.command.run();
    else props.onOpenResult(item.message);
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === 'ArrowDown') { e.preventDefault(); setActive((a) => Math.min(flat.length - 1, a + 1)); }
    if (e.key === 'ArrowUp') { e.preventDefault(); setActive((a) => Math.max(0, a - 1)); }
    if (e.key === 'Enter') { e.preventDefault(); run(active); }
  };

  let index = 0;
  const folderName = (path: string) => {
    const f = folders.find((x) => x.path === path);
    return f ? folderLabel(f, special) : path;
  };

  return (
    <dialog ref={ref} className="palette" onCancel={(e) => { e.preventDefault(); onClose(); }} onClick={(e) => e.target === ref.current && onClose()}>
      <div className="palette-input">
        <Search size={18} />
        <input autoFocus value={q} onChange={(e) => setQ(e.target.value)} onKeyDown={onKeyDown}
          placeholder={t('Rechercher dans tous les dossiers, ou taper une commande…')} aria-label={t('Rechercher')} />
        {searching && <Spinner size={16} />}
      </div>
      <div className="palette-list" ref={listRef}>
        {matched.length > 0 && <div className="palette-section">{t('Actions')}</div>}
        {matched.map((c) => {
          const i = index++;
          return (
            <button key={c.id} type="button" data-active={i === active} className={cx('palette-item', i === active && 'active')}
              onMouseMove={() => setActive(i)} onClick={() => run(i)}>
              <c.icon size={16} strokeWidth={1.8} />
              <span className="palette-label">{c.label}</span>
              {c.hint && <kbd className="kbd">{c.hint}</kbd>}
            </button>
          );
        })}
        {results.map((g) => (
          <div key={g.folder}>
            <div className="palette-section">
              {folderName(g.folder)} <span className="muted">{g.total > g.messages.length ? t('{a} sur {b}', { a: g.messages.length, b: g.total }) : g.total}</span>
            </div>
            {g.messages.map((m) => {
              const i = index++;
              return (
                <button key={`${m.folder}:${m.uid}`} type="button" data-active={i === active}
                  className={cx('palette-item palette-result', i === active && 'active', !m.seen && 'unread')}
                  onMouseMove={() => setActive(i)} onClick={() => run(i)}>
                  <Avatar address={m.from} size={28} />
                  <span className="palette-result-main">
                    <span className="palette-result-top">
                      <span className="palette-from">{displayName(m.from)}</span>
                      <span className="muted">{shortDate(m.date)}</span>
                    </span>
                    <span className="palette-subject">{m.subject}</span>
                  </span>
                </button>
              );
            })}
          </div>
        ))}
        {q.trim().length >= 2 && !searching && !results.length && <div className="palette-empty">{t('Aucun message trouvé pour « {q} »', { q: q.trim() })}</div>}
      </div>
      <div className="palette-foot muted">
        <span><kbd className="kbd">↑</kbd> <kbd className="kbd">↓</kbd> {t('naviguer')}</span>
        <span><kbd className="kbd">{t('Entrée')}</kbd> {t('ouvrir')}</span>
        <span><kbd className="kbd">{t('Échap')}</kbd> {t('fermer')}</span>
      </div>
    </dialog>
  );
}
