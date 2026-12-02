import { useEffect, useRef, useState } from 'react';
import { Check, Plus, Trash2, X } from 'lucide-react';
import type { AccountInfo, AssistConfig, Folder, Rule, Settings, SpecialFolders } from '../types';
import { RESERVED_KEYS, SHORTCUT_ACTIONS, shortcutKeys } from '../lib/shortcuts';
import { ACCENTS, cx, folderLabel } from '../lib/format';
import { RichEditor } from './RichEditor';
import { IconButton, Kbd } from './ui';
import { t, tn } from '../i18n';
import { api } from '../api';

interface Props {
  user: string;
  native: boolean;
  accounts: AccountInfo[];
  accountId: string | null;
  version?: string;
  /** Une clé est déjà enregistrée pour le service en ligne de l'assistant. */
  assistKey?: boolean;
  /** Ouvre la fenêtre sur une nouvelle règle déjà remplie avec cet expéditeur. */
  ruleFrom?: string | null;
  onAddAccount: () => void;
  onRemoveAccount: (id: string) => void;
  settings: Settings;
  folders: Folder[];
  special: SpecialFolders;
  onSave: (s: Partial<Settings>) => Promise<void>;
  onClose: () => void;
}

export function SettingsDialog({ user, native, accounts, accountId, version, assistKey, ruleFrom, onAddAccount, onRemoveAccount, settings, folders, special, onSave, onClose }: Props) {
  const ref = useRef<HTMLDialogElement>(null);
  const [form, setForm] = useState<Settings>(() => (ruleFrom
    ? { ...settings, rules: [...(settings.rules ?? []), { id: crypto.randomUUID(), enabled: true, from: ruleFrom.toLowerCase(), to: '', subject: '', action: 'move', folder: '', account: accountId ?? '' }] }
    : settings));
  const rulesRef = useRef<HTMLElement>(null);
  useEffect(() => { if (ruleFrom) rulesRef.current?.scrollIntoView({ block: 'start' }); }, [ruleFrom]);
  const [saving, setSaving] = useState(false);
  useEffect(() => { ref.current?.showModal(); }, []);

  const set = <K extends keyof Settings>(k: K, v: Settings[K]) => setForm((f) => ({ ...f, [k]: v }));
  /** Résultat affiché sous les règles et dans « À propos » (les notifications passent sous la fenêtre). */
  const [rulesNote, setRulesNote] = useState('');
  const [updateNote, setUpdateNote] = useState('');
  const [working, setWorking] = useState(false);
  const applyRules = async () => {
    setWorking(true);
    setRulesNote('');
    try {
      await onSave({ rules }); // les règles telles qu'affichées, même pas encore enregistrées
      const { count } = await api.runRules(true);
      if (!count) { setRulesNote(t('Aucun message de la boîte de réception ne correspond.')); return; }
      if (!window.confirm(tn(count, '{n} message de la boîte de réception est concerné. Appliquer les règles ?', '{n} messages de la boîte de réception sont concernés. Appliquer les règles ?'))) return;
      const done = await api.runRules(false);
      setRulesNote(tn(done.count, '{n} message traité.', '{n} messages traités.'));
    } catch (e) {
      setRulesNote((e as Error).message);
    } finally {
      setWorking(false);
    }
  };
  const checkUpdate = async () => {
    setWorking(true);
    setUpdateNote(t('Recherche…'));
    try {
      const res = await api.checkUpdate();
      setUpdateNote(res.version ? t('La version {version} est disponible : ferme cette fenêtre pour l\'installer.', { version: res.version }) : t('SidMail est à jour.'));
    } catch (e) {
      setUpdateNote((e as Error).message);
    } finally {
      setWorking(false);
    }
  };
  const assist: AssistConfig = form.assist ?? { mode: 'off', localUrl: 'http://localhost:11434/v1', localModel: 'llama3.2', onlineUrl: '', onlineModel: '' };
  const setAssist = (patch: Partial<AssistConfig>) => set('assist', { ...assist, ...patch });
  /** Clé saisie pour le service en ligne : rangée dans le coffre du système, jamais dans les réglages. */
  const [keyDraft, setKeyDraft] = useState('');
  const [hasKey, setHasKey] = useState(!!assistKey);
  const [assistNote, setAssistNote] = useState('');
  const saveKey = async () => {
    if (!keyDraft.trim()) return;
    setHasKey((await api.assistKey(keyDraft)).assistKey);
    setKeyDraft('');
  };
  const removeKey = async () => {
    try { setHasKey((await api.assistKey('')).assistKey); setAssistNote(t('Clé supprimée.')); } catch (e) { setAssistNote((e as Error).message); }
  };
  const testAssist = async () => {
    setWorking(true);
    setAssistNote(t('Essai en cours…'));
    try {
      await onSave({ assist });
      await saveKey();
      await api.assistTest();
      setAssistNote(t('Le modèle répond : tout est prêt.'));
    } catch (e) {
      setAssistNote((e as Error).message);
    } finally {
      setWorking(false);
    }
  };
  /** Sauvegarde : les réglages (règles, signatures, réponses types…) dans un fichier, sans mot de passe ni clé. */
  const importInput = useRef<HTMLInputElement>(null);
  const [backupNote, setBackupNote] = useState('');
  const exportSettings = () => {
    const url = URL.createObjectURL(new Blob([JSON.stringify(form, null, 2)], { type: 'application/json' }));
    const a = document.createElement('a');
    a.href = url;
    a.download = 'sidmail-reglages.json';
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 2000);
  };
  const importSettings = async (file: File) => {
    try {
      const data = JSON.parse(await file.text());
      if (!data || typeof data !== 'object' || Array.isArray(data) || !('theme' in data)) throw new Error(t("Ce fichier n'est pas une sauvegarde de réglages SidMail."));
      if (!window.confirm(t('Remplacer tes réglages actuels par ceux de ce fichier ?'))) return;
      await onSave(data);
      onClose();
    } catch (e) {
      setBackupNote((e as Error).message);
    }
  };
  /** Compte dont on modifie la signature ('' : signature par défaut). */
  const [sigFor, setSigFor] = useState('');
  const rules = form.rules ?? [];
  // Une règle « déplacer » vise un dossier précis : elle est liée au compte affiché.
  const patchRule = (i: number, patch: Partial<Rule>) => set('rules', rules.map((r, j) => {
    if (j !== i) return r;
    const next = { ...r, ...patch };
    return { ...next, account: next.action === 'move' ? (patch.action || patch.folder !== undefined ? accountId ?? '' : next.account) : '' };
  }));

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setSaving(true);
    if (!native && form.notifications && 'Notification' in window && Notification.permission === 'default') await Notification.requestPermission();
    try {
      // Une clé qui ne s'enregistre pas ne doit pas faire perdre le reste des réglages.
      try { await saveKey(); } catch (err) { setAssistNote((err as Error).message); await onSave(form); return; }
      await onSave(form);
      onClose();
    } finally { setSaving(false); }
  };

  return (
    <dialog ref={ref} className="modal modal-wide" onCancel={(e) => { e.preventDefault(); onClose(); }}>
      <form onSubmit={submit}>
        <div className="modal-head">
          <h2 className="modal-title">{t('Réglages')}</h2>
          <IconButton icon={X} label={t('Fermer')} onClick={onClose} />
        </div>

        <section className="settings-section">
          <h3>{t('Comptes')}</h3>
          <ul className="accounts-list">
            {accounts.map((a) => (
              <li key={a.id}>
                <span className="account-line">
                  <strong>{a.user}</strong>
                  {a.user === user && <span className="muted small">{t(' · affiché')}</span>}
                </span>
                <button type="button" className="link-btn danger-link" onClick={async () => {
                  if (window.confirm(t('Retirer le compte {user} de SidMail ? Les messages restent sur le serveur.', { user: a.user }))) onRemoveAccount(a.id);
                }}>{t('Retirer')}</button>
              </li>
            ))}
          </ul>
          <button type="button" className="btn" onClick={onAddAccount}><Plus size={15} /> {t('Ajouter un compte')}</button>
          <label className="setting setting-top">
            <span>{t('Nom affiché par défaut sur tes envois')}</span>
            <input className="input" value={form.displayName} onChange={(e) => set('displayName', e.target.value)} />
          </label>
        </section>

        <section className="settings-section">
          <h3>{t('Signature')}</h3>
          <p className="muted">{t('Ajoutée automatiquement à tes nouveaux messages et réponses.')}</p>
          {accounts.length > 1 && (
            <label className="setting">
              <span>{t('Signature de')}</span>
              <select className="input" value={sigFor} onChange={(e) => setSigFor(e.target.value)}>
                <option value="">{t('Tous les comptes (par défaut)')}</option>
                {accounts.map((a) => <option key={a.id} value={a.id}>{a.user}</option>)}
              </select>
            </label>
          )}
          <RichEditor
            key={sigFor}
            content={sigFor ? form.signatures?.[sigFor] ?? '' : form.signature}
            onChange={(html) => (sigFor ? set('signatures', { ...form.signatures, [sigFor]: html }) : set('signature', html))}
            placeholder={sigFor ? t('Vide : la signature par défaut est utilisée') : t('Ta signature')}
            compact
          />
        </section>

        <section className="settings-section">
          <h3>{t('Apparence')}</h3>
          <div className="setting">
            <span>{t('Langue')}</span>
            <div className="segmented">
              {([['system', t('Système')], ['fr', 'Français'], ['en', 'English']] as const).map(([v, l]) => (
                <button key={v} type="button" className={cx((form.language ?? 'system') === v && 'active')} onClick={() => set('language', v)}>{l}</button>
              ))}
            </div>
          </div>
          <div className="setting">
            <span>{t('Thème')}</span>
            <div className="segmented">
              {([['system', t('Système')], ['light', t('Clair')], ['sepia', t('Sépia')], ['dark', t('Sombre')], ['black', t('Noir profond')]] as const).map(([v, l]) => (
                <button key={v} type="button" className={cx(form.theme === v && 'active')} onClick={() => set('theme', v)}>{l}</button>
              ))}
            </div>
          </div>
          <div className="setting">
            <span>{t("Couleur d'accent")}</span>
            <div className="swatches">
              {ACCENTS.map((a) => (
                <button key={a.value} type="button" className="swatch" title={t(a.name)} aria-label={t(a.name)}
                  style={{ background: a.value }} onClick={() => set('accent', a.value)}>
                  {form.accent === a.value && <Check size={14} strokeWidth={3} />}
                </button>
              ))}
            </div>
          </div>
          <div className="setting">
            <span>{t('Taille du texte')}</span>
            <div className="segmented">
              {([['normal', t('Normale')], ['large', t('Grande')], ['larger', t('Très grande')]] as const).map(([v, l]) => (
                <button key={v} type="button" className={cx((form.textSize ?? 'normal') === v && 'active')} onClick={() => set('textSize', v)}>{l}</button>
              ))}
            </div>
          </div>
          <div className="setting">
            <span>{t('Panneau de lecture')}</span>
            <div className="segmented">
              {([['right', t('À droite')], ['bottom', t('En bas')]] as const).map(([v, l]) => (
                <button key={v} type="button" className={cx((form.readingPane ?? 'right') === v && 'active')} onClick={() => set('readingPane', v)}>{l}</button>
              ))}
            </div>
          </div>
          <div className="setting">
            <span>{t('Densité de la liste')}</span>
            <div className="segmented">
              {([['comfortable', t('Confortable')], ['compact', t('Compacte')]] as const).map(([v, l]) => (
                <button key={v} type="button" className={cx(form.density === v && 'active')} onClick={() => set('density', v)}>{l}</button>
              ))}
            </div>
          </div>
        </section>

        <section className="settings-section">
          <h3>{t('Lecture et envoi')}</h3>
          <label className="setting setting-inline">
            <input type="checkbox" checked={form.darkMails !== false} onChange={(e) => set('darkMails', e.target.checked)} />
            <span>{t('Assombrir le contenu des mails en thème sombre')}</span>
          </label>
          <label className="setting setting-inline">
            <input type="checkbox" checked={form.conversations} onChange={(e) => set('conversations', e.target.checked)} />
            <span>{t('Regrouper les messages par conversation')}</span>
          </label>
          <label className="setting setting-inline">
            <input type="checkbox" checked={form.notifications} onChange={(e) => set('notifications', e.target.checked)} />
            <span>{t('Notifications de bureau pour les nouveaux messages')}</span>
          </label>
          <div className="setting-inline quiet-hours">
            <input type="checkbox" id="quiet" checked={!!form.quietHours} onChange={(e) => set('quietHours', e.target.checked)} />
            <label htmlFor="quiet">{t('Heures calmes : aucune notification entre')}</label>
            <input type="time" className="input" aria-label={t('Début des heures calmes')} value={form.quietFrom ?? '22:00'} disabled={!form.quietHours} onChange={(e) => set('quietFrom', e.target.value)} />
            <span>{t('et')}</span>
            <input type="time" className="input" aria-label={t('Fin des heures calmes')} value={form.quietTo ?? '07:00'} disabled={!form.quietHours} onChange={(e) => set('quietTo', e.target.value)} />
          </div>
          <label className="setting setting-inline">
            <input type="checkbox" checked={!!form.archiveAfterReply} onChange={(e) => set('archiveAfterReply', e.target.checked)} />
            <span>{t('Archiver un message après y avoir répondu')}</span>
          </label>
          {native && (
            <label className="setting setting-inline">
              <input type="checkbox" checked={form.launchAtStartup ?? true} onChange={(e) => set('launchAtStartup', e.target.checked)} />
              <span>{t('Lancer SidMail au démarrage de Windows (nécessaire pour les rappels et envois programmés)')}</span>
            </label>
          )}
          <label className="setting">
            <span>{t('Délai pour annuler un envoi')}</span>
            <select className="input" value={form.undoSendSeconds} onChange={(e) => set('undoSendSeconds', Number(e.target.value))}>
              {[0, 5, 10, 20, 30].map((n) => <option key={n} value={n}>{n ? t('{n} secondes', { n }) : t('Désactivé (envoi immédiat)')}</option>)}
            </select>
          </label>
        </section>

        <section className="settings-section" ref={rulesRef}>
          <h3>{t('Règles automatiques')}</h3>
          <p className="muted">{t("Appliquées aux nouveaux messages de la boîte de réception, tant que SidMail est lancé. La première règle qui correspond l'emporte.")}</p>
          {rules.map((r, i) => (
            <div key={r.id} className={cx('rule-edit', !r.enabled && 'off')}>
              <input type="checkbox" checked={r.enabled} aria-label={t('Règle active')} title={t('Règle active')} onChange={(e) => patchRule(i, { enabled: e.target.checked })} />
              <input className="input" placeholder={t('Expéditeur contient…')} value={r.from} onChange={(e) => patchRule(i, { from: e.target.value })} />
              <input className="input" placeholder={t('Objet contient…')} value={r.subject} onChange={(e) => patchRule(i, { subject: e.target.value })} />
              <select className="input" value={r.action} aria-label={t('Action')} onChange={(e) => patchRule(i, { action: e.target.value as Rule['action'] })}>
                <option value="move">{t('Déplacer vers…')}</option>
                <option value="trash">{t('Mettre à la corbeille')}</option>
                <option value="read">{t('Marquer comme lu')}</option>
                <option value="star">{t('Suivre')}</option>
              </select>
              {r.action === 'move' && (
                <select className="input" value={r.folder} aria-label={t('Dossier')} onChange={(e) => patchRule(i, { folder: e.target.value })}>
                  <option value="">{t('Choisir un dossier')}</option>
                  {r.folder && !folders.some((f) => f.path === r.folder) && <option value={r.folder}>{r.folder}</option>}
                  {folders.filter((f) => f.selectable && f.path !== 'INBOX').map((f) => <option key={f.path} value={f.path}>{f.parent ? `${f.parent} / ` : ''}{folderLabel(f, special)}</option>)}
                </select>
              )}
              <IconButton icon={Trash2} label={t('Supprimer cette règle')} onClick={() => set('rules', rules.filter((_, j) => j !== i))} />
            </div>
          ))}
          <button type="button" className="btn" onClick={() => set('rules', [...rules, { id: crypto.randomUUID(), enabled: true, from: '', to: '', subject: '', action: 'move', folder: '', account: accountId ?? '' }])}>
            <Plus size={15} /> {t('Ajouter une règle')}
          </button>
          {rules.length > 0 && (
            <button type="button" className="btn rule-run" disabled={working} onClick={applyRules}>{t('Appliquer aux messages déjà reçus…')}</button>
          )}
          {rulesNote && <p className="muted small rule-note" role="status">{rulesNote}</p>}
        </section>

        <section className="settings-section">
          <h3>{t('Réponses types')}</h3>
          <p className="muted">{t('Insérées depuis le bouton « Réponses types » de la fenêtre de rédaction.')} {t('Écris {prénom} ou {nom} : ils sont remplacés par ceux du destinataire.')}</p>
          {form.templates.map((tpl, i) => (
            <div key={tpl.id} className="template-edit">
              <div className="template-head">
                <input className="input" value={tpl.name} aria-label={t('Nom du modèle')}
                  onChange={(e) => set('templates', form.templates.map((x, j) => (j === i ? { ...x, name: e.target.value } : x)))} />
                <IconButton icon={Trash2} label={t('Supprimer ce modèle')} onClick={() => set('templates', form.templates.filter((_, j) => j !== i))} />
              </div>
              <RichEditor content={tpl.html} compact placeholder={t('Texte du modèle')}
                onChange={(html) => setForm((f) => ({ ...f, templates: f.templates.map((x) => (x.id === tpl.id ? { ...x, html } : x)) }))} />
            </div>
          ))}
          <button type="button" className="btn" onClick={() => set('templates', [...form.templates, { id: crypto.randomUUID(), name: t('Nouveau modèle'), html: '' }])}>
            <Plus size={15} /> {t('Ajouter une réponse type')}
          </button>
        </section>

        <section className="settings-section">
          <h3>{t('Dossiers affichés')}</h3>
          <div className="folder-checks">
            {folders.filter((f) => f.path !== 'INBOX').map((f) => (
              <label key={f.path} className="setting-inline">
                <input
                  type="checkbox"
                  checked={!form.hiddenFolders.includes(f.path)}
                  onChange={(e) => set('hiddenFolders', e.target.checked ? form.hiddenFolders.filter((p) => p !== f.path) : [...form.hiddenFolders, f.path])}
                />
                <span>{f.parent ? `${f.parent} / ` : ''}{folderLabel(f, special)}</span>
              </label>
            ))}
          </div>
        </section>

        {Object.keys(form.senderCategories ?? {}).length > 0 && (
          <section className="settings-section">
            <h3>{t('Classement des expéditeurs')}</h3>
            <p className="muted">{t('Expéditeurs que tu as classés toi-même dans un onglet de la boîte de réception.')}</p>
            <ul className="trusted">
              {Object.entries(form.senderCategories ?? {}).map(([address, cat]) => (
                <li key={address}>
                  <span>{address} <span className="muted">· {t({ person: 'Personnes', newsletter: 'Newsletters', notification: 'Notifications' }[cat])}</span></span>
                  <IconButton icon={X} label={t('Retirer')} size={14} onClick={() => { const next = { ...form.senderCategories }; delete next[address]; set('senderCategories', next); }} />
                </li>
              ))}
            </ul>
          </section>
        )}

        {(form.vips ?? []).length > 0 && (
          <section className="settings-section">
            <h3>{t('Expéditeurs prioritaires')}</h3>
            <p className="muted">{t('Signalés dans la liste et notifiés même pendant les heures calmes.')}</p>
            <ul className="trusted">
              {(form.vips ?? []).map((a) => (
                <li key={a}>
                  <span>{a}</span>
                  <IconButton icon={X} label={t('Retirer')} size={14} onClick={() => set('vips', (form.vips ?? []).filter((x) => x !== a))} />
                </li>
              ))}
            </ul>
          </section>
        )}

        {(form.mutedThreads ?? []).length > 0 && (
          <section className="settings-section">
            <h3>{t('Conversations ignorées')}</h3>
            <p className="muted">{t('Leurs nouveaux messages sont archivés sans notification.')}</p>
            <ul className="trusted">
              {(form.mutedThreads ?? []).map((m) => (
                <li key={m.key}>
                  <span>{m.subject || t('(sans objet)')}</span>
                  <IconButton icon={X} label={t('Retirer')} size={14} onClick={() => set('mutedThreads', (form.mutedThreads ?? []).filter((x) => x.key !== m.key))} />
                </li>
              ))}
            </ul>
          </section>
        )}

        {form.trustedSenders.length > 0 && (
          <section className="settings-section">
            <h3>{t('Expéditeurs de confiance')}</h3>
            <p className="muted">{t("Leurs images distantes s'affichent automatiquement.")}</p>
            <ul className="trusted">
              {form.trustedSenders.map((s) => (
                <li key={s}>
                  <span>{s}</span>
                  <IconButton icon={X} label={t('Retirer')} size={14} onClick={() => set('trustedSenders', form.trustedSenders.filter((x) => x !== s))} />
                </li>
              ))}
            </ul>
          </section>
        )}

        <section className="settings-section">
          <h3>{t('Assistant')}</h3>
          <p className="muted">{t("Résume une conversation, propose une réponse, comprend une recherche en langage naturel. Facultatif et désactivé par défaut : il a besoin d'un modèle de langage.")}</p>
          <div className="setting">
            <span>{t('Modèle utilisé')}</span>
            <div className="segmented">
              {([['off', t('Désactivé')], ['local', t('Sur ce PC')], ['online', t('Service en ligne')]] as const).map(([v, l]) => (
                <button key={v} type="button" className={cx(assist.mode === v && 'active')} onClick={() => setAssist({ mode: v })}>{l}</button>
              ))}
            </div>
          </div>
          {assist.mode === 'local' && (
            <>
              <p className="muted">{t("Aucun message ne quitte ce PC. Il faut un logiciel de modèles local compatible « chat completions », par exemple Ollama, et un modèle déjà téléchargé.")}</p>
              <div className="assist-fields">
                <label className="setting"><span>{t('Adresse')}</span><input className="input" value={assist.localUrl} onChange={(e) => setAssist({ localUrl: e.target.value })} /></label>
                <label className="setting"><span>{t('Modèle')}</span><input className="input" value={assist.localModel} onChange={(e) => setAssist({ localModel: e.target.value })} /></label>
              </div>
            </>
          )}
          {assist.mode === 'online' && (
            <>
              <p className="notice assist-warning">{t("Attention : le texte des conversations que tu fais résumer, ou auxquelles tu demandes une réponse, est envoyé au service indiqué ci-dessous. Rien n'est envoyé tant que tu ne cliques pas sur un bouton de l'assistant.")}</p>
              <div className="assist-fields">
                <label className="setting"><span>{t('Adresse du service (https)')}</span><input className="input" placeholder="https://…/v1" value={assist.onlineUrl} onChange={(e) => setAssist({ onlineUrl: e.target.value })} /></label>
                <label className="setting"><span>{t('Modèle')}</span><input className="input" value={assist.onlineModel} onChange={(e) => setAssist({ onlineModel: e.target.value })} /></label>
              </div>
              <label className="setting">
                <span>{t('Clé du service')}</span>
                <input className="input" type="password" autoComplete="off" placeholder={hasKey ? t('Clé enregistrée (laisser vide pour la garder)') : t('Ta clé personnelle')} value={keyDraft} onChange={(e) => setKeyDraft(e.target.value)} />
              </label>
            </>
          )}
          {assist.mode !== 'off' && (
            <div className="about-line">
              <button type="button" className="btn" disabled={working} onClick={testAssist}>{t('Essayer')}</button>
              {assist.mode === 'online' && hasKey && <button type="button" className="link-btn danger-link" onClick={removeKey}>{t('Supprimer la clé enregistrée')}</button>}
              {assistNote && <span className="muted small" role="status">{assistNote}</span>}
            </div>
          )}
        </section>

        {native && (
          <section className="settings-section">
            <h3>{t('À propos')}</h3>
            <div className="about-line">
              <span>SidMail {version}</span>
              <button type="button" className="btn" disabled={working} onClick={checkUpdate}>{t('Rechercher une mise à jour')}</button>
              <a className="link-btn" href="https://github.com/zubulmuk92/SidMail" target="_blank" rel="noreferrer">GitHub</a>
            </div>
            {updateNote && <p className="muted small" role="status">{updateNote}</p>}
            <div className="about-line backup-line">
              <span>{t('Sauvegarde des réglages')}</span>
              <button type="button" className="btn" onClick={exportSettings}>{t('Exporter')}</button>
              <button type="button" className="btn" onClick={() => importInput.current?.click()}>{t('Importer…')}</button>
              <input ref={importInput} type="file" accept="application/json,.json" hidden onChange={(e) => { const f = e.target.files?.[0]; e.target.value = ''; if (f) importSettings(f); }} />
            </div>
            <p className="muted small">{backupNote || t("Règles, signatures, réponses types, apparence. Ni mot de passe ni clé n'y figurent.")}</p>
          </section>
        )}

        <div className="modal-actions">
          <button type="button" className="btn" onClick={onClose}>{t('Annuler')}</button>
          <button type="submit" className="btn btn-primary" disabled={saving}>{t('Enregistrer')}</button>
        </div>
      </form>
    </dialog>
  );
}

/** Raccourcis fixes (non modifiables). */
const FIXED_SHORTCUTS: [string[], string][] = [
  [['↓'], 'Message suivant'],
  [['↑'], 'Message précédent'],
  [['Suppr'], 'Supprimer'],
  [['Ctrl', 'K'], 'Rechercher partout, commandes'],
  [['Ctrl', 'A'], 'Tout sélectionner'],
  [['Échap'], 'Fermer / désélectionner'],
  [['Ctrl', 'Entrée'], 'Envoyer (dans la rédaction)'],
  [['G', 'I'], 'Aller à la boîte de réception'],
  [['?'], 'Afficher cette aide'],
];

export function ShortcutsDialog({ custom, onSave, onClose }: { custom: Record<string, string>; onSave: (s: Partial<Settings>) => void; onClose: () => void }) {
  const ref = useRef<HTMLDialogElement>(null);
  /** Action dont on attend la nouvelle touche. */
  const [editing, setEditing] = useState<string | null>(null);
  const [warn, setWarn] = useState('');
  useEffect(() => { ref.current?.showModal(); }, []);
  const keys = shortcutKeys(custom);

  const onKeyDown = (e: React.KeyboardEvent) => {
    if (!editing || e.key === 'Escape') return;
    e.preventDefault();
    if (e.key.length !== 1 || e.ctrlKey || e.metaKey || e.altKey || e.key === ' ') return;
    const key = e.key.toLowerCase();
    const taken = RESERVED_KEYS.includes(key) || SHORTCUT_ACTIONS.some((a) => a.id !== editing && keys[a.id] === key);
    if (taken) { setWarn(t('La touche {key} est déjà utilisée.', { key: key.toUpperCase() })); return; }
    onSave({ shortcuts: { ...custom, [editing]: key } });
    setEditing(null);
    setWarn('');
  };

  return (
    <dialog ref={ref} className="modal" onKeyDown={onKeyDown}
      onCancel={(e) => { e.preventDefault(); if (editing) { setEditing(null); setWarn(''); } else onClose(); }}
      onClick={(e) => e.target === ref.current && onClose()}>
      <div className="modal-head">
        <h2 className="modal-title">{t('Raccourcis clavier')}</h2>
        <IconButton icon={X} label={t('Fermer')} onClick={onClose} />
      </div>
      <p className={cx('small', warn ? 'error-text' : 'muted')}>{warn || (editing ? t('Appuie sur la nouvelle touche (Échap pour annuler).') : t('Clique sur une touche pour la changer.'))}</p>
      <dl className="shortcuts">
        {SHORTCUT_ACTIONS.map((a) => (
          <div key={a.id} className="shortcut">
            <dt>
              <button type="button" className={cx('kbd kbd-btn', editing === a.id && 'editing')} title={t('Changer cette touche')} onClick={() => { setEditing(a.id); setWarn(''); }}>
                {editing === a.id ? '…' : keys[a.id].toUpperCase()}
              </button>
            </dt>
            <dd>{t(a.label)}</dd>
          </div>
        ))}
        {FIXED_SHORTCUTS.map(([combo, label]) => (
          <div key={combo.join('+')} className="shortcut">
            <dt>{combo.map((k, i) => <Kbd key={i}>{t(k)}</Kbd>)}</dt>
            <dd>{t(label)}</dd>
          </div>
        ))}
      </dl>
      {Object.keys(custom).length > 0 && (
        <div className="modal-actions">
          <button type="button" className="btn" onClick={() => { onSave({ shortcuts: {} }); setEditing(null); setWarn(''); }}>{t('Rétablir les raccourcis par défaut')}</button>
        </div>
      )}
    </dialog>
  );
}
