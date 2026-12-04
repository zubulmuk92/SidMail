import { Fragment, useMemo, useState } from 'react';
import {
  AlarmClock, Archive, Bookmark, CalendarClock, CheckCheck, X, Layers, Mails, PanelLeftClose, PanelLeftOpen, Plus, Search, ChevronRight, EyeOff, FileText, Folder as FolderIcon, FolderPlus, Inbox, MoreHorizontal,
  OctagonAlert, Pencil, PenSquare, Send, Settings as SettingsIcon, Trash, Trash2, type LucideIcon,
} from 'lucide-react';
import { ALL_MAIL, api } from '../api';
import { OUTBOX } from '../hooks/useMailbox';
import { cx, folderKind, folderLabel, SYSTEM_ORDER, type FolderKind } from '../lib/format';
import type { AccountInfo, Folder, Settings, SpecialFolders } from '../types';
import { useFeedback } from './feedback';
import { Avatar, Menu, type MenuItem } from './ui';
import { t, tn } from '../i18n';

const ICONS: Record<FolderKind, LucideIcon> = {
  inbox: Inbox, snoozed: AlarmClock, drafts: FileText, sent: Send, archive: Archive, junk: OctagonAlert, trash: Trash2, custom: FolderIcon,
};

interface Props {
  user: string;
  folders: Folder[];
  current: string;
  special: SpecialFolders;
  settings: Settings;
  onOpen: (path: string) => void;
  onCompose: () => void;
  onOpenSettings: () => void;
  onSettingsChange: (s: Partial<Settings>) => void;
  onDropMessages: (folder: Folder, uids: number[]) => void;
  onFoldersChanged: () => void;
  outboxCount: number;
  followupCount?: number;
  onPalette: () => void;
  accounts: AccountInfo[];
  accountId: string | null;
  onSwitchAccount: (id: string) => void;
  onAddAccount: () => void;
  /** Identifiant du dossier virtuel « Toutes les boîtes ». */
  unified: string;
  collapsed: boolean;
  onOpenSearch: (query: string) => void;
  onToggleCollapsed: () => void;
}

const COLLAPSE_KEY = 'sidmail.collapsed';
function readCollapsed(): Set<string> {
  try { return new Set(JSON.parse(localStorage.getItem(COLLAPSE_KEY) || '[]')); } catch { return new Set(); }
}

export function Sidebar(props: Props) {
  const { folders, current, special, settings, onOpen, onCompose, onOpenSettings } = props;
  const { prompt, confirm, toast } = useFeedback();
  const [collapsed, setCollapsed] = useState(readCollapsed);
  const [dropTarget, setDropTarget] = useState<string | null>(null);

  const toggle = (path: string) => setCollapsed((c) => {
    const n = new Set(c);
    if (n.has(path)) n.delete(path); else n.add(path);
    try { localStorage.setItem(COLLAPSE_KEY, JSON.stringify([...n])); } catch { /* préférence non conservée */ }
    return n;
  });

  const { system, custom, children } = useMemo(() => {
    const shown = folders.filter((f) => !settings.hiddenFolders.includes(f.path));
    const paths = new Set(shown.map((f) => f.path));
    const kids = new Map<string, Folder[]>();
    const roots: Folder[] = [];
    for (const f of shown) {
      if (f.parent && paths.has(f.parent)) {
        if (!kids.has(f.parent)) kids.set(f.parent, []);
        kids.get(f.parent)!.push(f);
      } else {
        roots.push(f);
      }
    }
    kids.forEach((list) => list.sort((a, b) => a.name.localeCompare(b.name, 'fr')));
    const sys = roots.filter((f) => folderKind(f.path, special) !== 'custom')
      .sort((a, b) => SYSTEM_ORDER.indexOf(folderKind(a.path, special)) - SYSTEM_ORDER.indexOf(folderKind(b.path, special)));
    const cus = roots.filter((f) => folderKind(f.path, special) === 'custom').sort((a, b) => a.name.localeCompare(b.name, 'fr'));
    return { system: sys, custom: cus, children: kids };
  }, [folders, settings.hiddenFolders, special]);

  const run = async (fn: () => Promise<unknown>, success: string) => {
    try { await fn(); toast(success); props.onFoldersChanged(); } catch (e) { toast((e as Error).message, { tone: 'error' }); }
  };

  const createFolder = async (parent?: Folder) => {
    const name = await prompt({ title: parent ? t('Nouveau sous-dossier dans « {folder} »', { folder: folderLabel(parent, special) }) : t('Nouveau dossier'), placeholder: t('Nom du dossier'), confirmLabel: t('Créer') });
    if (!name) return;
    const path = parent ? `${parent.path}${parent.delimiter || '/'}${name}` : name;
    run(() => api.createFolder(path), t('Dossier « {name} » créé', { name }));
  };

  const menuFor = (f: Folder): (MenuItem | 'sep')[] => {
    const kind = folderKind(f.path, special);
    const items: (MenuItem | 'sep')[] = [{ label: t('Nouveau sous-dossier'), icon: FolderPlus, onSelect: () => createFolder(f) }];
    if (kind === 'custom') {
      items.push({
        label: t('Renommer'), icon: Pencil, onSelect: async () => {
          const name = await prompt({ title: t('Renommer le dossier'), initial: f.name, confirmLabel: t('Renommer') });
          if (!name || name === f.name) return;
          const newPath = f.parent ? `${f.parent}${f.delimiter || '/'}${name}` : name;
          run(() => api.renameFolder(f.path, newPath), t('Dossier renommé'));
          if (current === f.path) onOpen(newPath);
        },
      });
    }
    if (f.unseen > 0) {
      items.push({ label: t('Tout marquer comme lu'), icon: CheckCheck, onSelect: () => run(() => api.markFolderRead(f.path), t('Dossier marqué comme lu')) });
    }
    if (kind !== 'inbox') {
      items.push({ label: t('Masquer'), icon: EyeOff, onSelect: () => props.onSettingsChange({ hiddenFolders: [...settings.hiddenFolders, f.path] }) });
    }
    if (kind === 'trash' || kind === 'junk') {
      items.push('sep', {
        label: kind === 'trash' ? t('Vider la corbeille') : t('Vider le spam'), icon: Trash, danger: true, onSelect: async () => {
          if (await confirm({ title: kind === 'trash' ? t('Vider la corbeille ?') : t('Vider le spam ?'), message: t('Les {n} messages seront supprimés définitivement.', { n: f.total }), confirmLabel: t('Vider'), danger: true })) {
            run(() => api.emptyFolder(f.path), t('Dossier vidé'));
          }
        },
      });
    }
    if (kind === 'custom') {
      items.push('sep', {
        label: t('Supprimer'), icon: Trash2, danger: true, onSelect: async () => {
          if (await confirm({ title: t('Supprimer « {name} » ?', { name: f.name }), message: t('Le dossier et ses messages seront supprimés définitivement.'), confirmLabel: t('Supprimer'), danger: true })) {
            run(() => api.deleteFolder(f.path), t('Dossier supprimé'));
            if (current === f.path) onOpen('INBOX');
          }
        },
      });
    }
    return items;
  };

  const renderFolder = (f: Folder, depth: number) => {
    const kind = folderKind(f.path, special);
    const Icon = ICONS[kind];
    const kids = children.get(f.path) || [];
    const isCollapsed = collapsed.has(f.path);
    const count = kind === 'drafts' || kind === 'snoozed' ? f.total : kind === 'sent' || kind === 'trash' ? 0 : f.unseen;
    return (
      <li key={f.path}>
        <div
          className={cx('folder', current === f.path && 'active', dropTarget === f.path && 'drop', !f.selectable && 'disabled')}
          style={{ paddingLeft: 10 + depth * 14 }}
          onClick={() => f.selectable && onOpen(f.path)}
          onDragOver={(e) => { if (f.selectable && f.path !== current && e.dataTransfer.types.includes('application/x-sidmail')) { e.preventDefault(); setDropTarget(f.path); } }}
          onDragLeave={() => setDropTarget(null)}
          onDrop={(e) => {
            setDropTarget(null);
            const uids = JSON.parse(e.dataTransfer.getData('application/x-sidmail') || '[]');
            if (uids.length) props.onDropMessages(f, uids);
          }}
        >
          {kids.length ? (
            <button type="button" className={cx('twisty', !isCollapsed && 'open')} aria-label={isCollapsed ? t('Déplier') : t('Replier')} onClick={(e) => { e.stopPropagation(); toggle(f.path); }}>
              <ChevronRight size={14} />
            </button>
          ) : <span className="twisty-space" />}
          <Icon size={17} strokeWidth={1.8} className="folder-icon" />
          <span className="folder-name">{folderLabel(f, special)}</span>
          {count > 0 && <span className={cx('badge', (kind === 'drafts' || kind === 'snoozed') && 'badge-muted')}>{count > 999 ? '999+' : count}</span>}
          <div className="folder-menu" onClick={(e) => e.stopPropagation()}>
            <Menu
              trigger={(open) => <button type="button" className="icon-btn icon-btn-sm" aria-label={t('Options du dossier')} onClick={open}><MoreHorizontal size={15} /></button>}
              items={menuFor(f)}
              align="left"
            />
          </div>
        </div>
        {kids.length > 0 && !isCollapsed && <ul>{kids.map((k) => renderFolder(k, depth + 1))}</ul>}
      </li>
    );
  };

  return (
    <nav className="sidebar">
      <div className="brand">
        <img className="brand-logo" src="/logo.png" alt="" />
        <span className="brand-name">SidMail</span>
        <button type="button" className="icon-btn icon-btn-sm collapse-btn" title={props.collapsed ? t('Déplier la barre latérale') : t('Replier la barre latérale')} aria-label={props.collapsed ? t('Déplier la barre latérale') : t('Replier la barre latérale')} onClick={props.onToggleCollapsed}>
          {props.collapsed ? <PanelLeftOpen size={16} /> : <PanelLeftClose size={16} />}
        </button>
      </div>
      <button type="button" className="btn btn-primary compose-btn" onClick={onCompose}>
        <PenSquare size={17} /> {t('Nouveau message')} <kbd className="kbd kbd-on-accent">C</kbd>
      </button>
      <button type="button" className="palette-btn" onClick={props.onPalette}>
        <Search size={15} /> <span>{t('Rechercher, aller à…')}</span> <kbd className="kbd">Ctrl K</kbd>
      </button>
      <div className="folders">
        <ul>
          {props.accounts.length > 1 && (
            <li>
              <div className={cx('folder', current === props.unified && 'active')} style={{ paddingLeft: 10 }} onClick={() => onOpen(props.unified)}>
                <span className="twisty-space" />
                <Layers size={17} strokeWidth={1.8} className="folder-icon" />
                <span className="folder-name">{t('Toutes les boîtes')}</span>
                {props.accounts.reduce((n, a) => n + (a.unseen ?? 0), 0) > 0 && (
                  <span className="badge">{props.accounts.reduce((n, a) => n + (a.unseen ?? 0), 0)}</span>
                )}
              </div>
            </li>
          )}
          {system.map((f) => (
            <Fragment key={f.path}>
              {renderFolder(f, 0)}
              {f.path === 'INBOX' && (
                <li>
                  <div className={cx('folder', current === ALL_MAIL && 'active')} style={{ paddingLeft: 10 }} onClick={() => onOpen(ALL_MAIL)}>
                    <span className="twisty-space" />
                    <Mails size={17} strokeWidth={1.8} className="folder-icon" />
                    <span className="folder-name">{t('Tous les mails')}</span>
                  </div>
                </li>
              )}
            </Fragment>
          ))}
          {props.outboxCount > 0 && (
            <li>
              <div className={cx('folder', current === OUTBOX && 'active')} style={{ paddingLeft: 10 }} onClick={() => onOpen(OUTBOX)}>
                <span className="twisty-space" />
                <CalendarClock size={17} strokeWidth={1.8} className="folder-icon" />
                <span className="folder-name">{props.followupCount ? t('Programmés et relances') : t('Programmés')}</span>
                <span className="badge badge-muted">{props.outboxCount}</span>
              </div>
            </li>
          )}
        </ul>
        <div className="folders-head">
          <span>{t('Dossiers')}</span>
          <button type="button" className="icon-btn icon-btn-sm" title={t('Nouveau dossier')} onClick={() => createFolder()}><FolderPlus size={15} /></button>
        </div>
        <ul>{custom.map((f) => renderFolder(f, 0))}</ul>
        {(settings.savedSearches?.length ?? 0) > 0 && (
          <div className="saved-searches">
            <div className="folders-head"><span>{t('Recherches')}</span></div>
            <ul>
              {settings.savedSearches!.map((s) => (
                <li key={s.name + s.query}>
                  <div className="folder" style={{ paddingLeft: 10 }} title={s.query} onClick={() => props.onOpenSearch(s.query)}>
                    <span className="twisty-space" />
                    <Bookmark size={16} strokeWidth={1.8} className="folder-icon" />
                    <span className="folder-name">{s.name}</span>
                    <button type="button" className="icon-btn icon-btn-sm folder-menu" aria-label={t('Retirer')} title={t('Retirer')}
                      onClick={(e) => { e.stopPropagation(); props.onSettingsChange({ savedSearches: settings.savedSearches!.filter((x) => x !== s) }); }}>
                      <X size={14} />
                    </button>
                  </div>
                </li>
              ))}
            </ul>
          </div>
        )}
        {settings.hiddenFolders.length > 0 && (
          <button type="button" className="link-btn hidden-link" onClick={onOpenSettings}>
            {tn(settings.hiddenFolders.length, '{n} dossier masqué', '{n} dossiers masqués')}
          </button>
        )}
      </div>
      <div className="sidebar-foot">
        <Menu
          up
          align="left"
          trigger={(open) => {
            const others = props.accounts.filter((a) => a.id !== props.accountId).reduce((n, a) => n + (a.unseen ?? 0), 0);
            return (
              <button type="button" className="account-btn" onClick={open} title={t('Changer de compte')}>
                <Avatar address={{ name: '', address: props.user }} size={24} />
                <span className="account">{props.user}</span>
                {others > 0 && <span className="badge" title={t('Non lus dans les autres comptes')}>{others}</span>}
              </button>
            );
          }}
          header={<div className="menu-label">{t('Comptes')}</div>}
          items={[
            ...props.accounts.map((a) => ({
              label: `${a.id === props.accountId ? '✓ ' : ''}${a.user}${a.unseen ? `  (${a.unseen})` : ''}`,
              onSelect: () => a.id !== props.accountId && props.onSwitchAccount(a.id),
            })),
            'sep' as const,
            { label: t('Ajouter un compte…'), icon: Plus, onSelect: props.onAddAccount },
          ]}
        />
        <button type="button" className="icon-btn" title={t('Réglages')} onClick={onOpenSettings}><SettingsIcon size={18} strokeWidth={1.8} /></button>
      </div>
    </nav>
  );
}
