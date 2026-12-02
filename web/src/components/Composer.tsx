import { useCallback, useEffect, useRef, useState } from 'react';
import { BellRing, CalendarClock, ChevronDown, FileText, Sparkles, Maximize2, Minimize2, Minus, Paperclip, Save, Send, Trash2, X } from 'lucide-react';
import type { Editor } from '@tiptap/react';
import { api } from '../api';
import { cx, fileSize, fileToAttachment } from '../lib/format';
import { sendPresets } from '../lib/schedule';
import { signatureHtml } from '../lib/compose';
import type { AccountInfo, Draft, OutboxJob, Settings, Template } from '../types';
import { useFeedback } from './feedback';
import { isValidAddress, RecipientField } from './RecipientField';
import { insertImage, RichEditor } from './RichEditor';
import { IconButton, Menu, Spinner } from './ui';
import { locale, t } from '../i18n';

const AUTOSAVE_DELAY = 2500;
const SIZE_WARNING = 25 * 1024 * 1024;

type Status = { kind: 'idle' } | { kind: 'saving' } | { kind: 'saved'; at: Date } | { kind: 'sending' } | { kind: 'error'; message: string };

interface Props {
  initial: Draft;
  settings: Settings;
  onClose: () => void;
  /** job : message mis en file (annulable jusqu'à son heure d'envoi) ; scheduled : programmé par l'utilisateur. */
  onSent: (job: OutboxJob | null, scheduled: boolean, sent: Draft) => void;
  onDraftSaved: () => void;
  onSaveTemplate: (t: Template) => void;
  accounts: AccountInfo[];
  defaultAccount: string | null;
  /** Assistant activé : reformulation du texte sélectionné. */
  assist: boolean;
}

export function Composer({ initial, settings, onClose, onSent, onDraftSaved, onSaveTemplate, accounts, defaultAccount, assist }: Props) {
  const { toast, confirm, pickDate, prompt } = useFeedback();
  const [draft, setDraft] = useState<Draft>({ ...initial, fromAccount: initial.fromAccount ?? defaultAccount ?? undefined });
  const [showCc, setShowCc] = useState(initial.cc.length > 0);
  const [showBcc, setShowBcc] = useState(initial.bcc.length > 0);
  const [mode, setMode] = useState<'normal' | 'expanded' | 'minimized'>('normal');
  const [status, setStatus] = useState<Status>({ kind: 'idle' });
  const [dragging, setDragging] = useState(false);
  const [dirty, setDirty] = useState(false);
  const draftUid = useRef<number | null>(initial.draftUid ?? null);
  const saving = useRef<Promise<void>>(Promise.resolve());
  const closed = useRef(false);
  const editorRef = useRef<Editor | null>(null);
  const fileInput = useRef<HTMLInputElement>(null);
  const latest = useRef(draft);
  latest.current = draft;

  const update = (patch: Partial<Draft>) => { setDraft((d) => ({ ...d, ...patch })); setDirty(true); };
  const hasContent = (d: Draft) => !!(d.to.length || d.cc.length || d.bcc.length || d.subject.trim() || d.html.replace(/<[^>]*>/g, '').trim() || d.attachments.length);

  /** Enregistre le brouillon. Les sauvegardes s'enchaînent pour ne jamais se chevaucher. */
  const saveDraft = useCallback(() => {
    saving.current = saving.current.then(async () => {
      if (closed.current) return;
      setStatus({ kind: 'saving' });
      try {
        const res = await api.saveDraft({ ...latest.current, draftUid: draftUid.current });
        draftUid.current = res.uid;
        setStatus({ kind: 'saved', at: new Date() });
        setDirty(false);
        onDraftSaved();
      } catch (e) {
        setStatus({ kind: 'error', message: (e as Error).message });
      }
    });
    return saving.current;
  }, [onDraftSaved]);

  useEffect(() => {
    if (!dirty || !hasContent(draft)) return;
    const t = setTimeout(saveDraft, AUTOSAVE_DELAY);
    return () => clearTimeout(t);
  }, [draft, dirty, saveDraft]);

  const send = async (scheduledAt?: number) => {
    const recipients = [...draft.to, ...draft.cc, ...draft.bcc];
    if (!recipients.length) { toast(t('Ajoute au moins un destinataire'), { tone: 'error' }); return; }
    const invalid = recipients.filter((a) => !isValidAddress(a));
    if (invalid.length) { toast(t('Adresse invalide : {list}', { list: invalid.map((a) => a.address).join(', ') }), { tone: 'error' }); return; }
    if (!draft.subject.trim() && !(await confirm({ title: t('Envoyer sans objet ?'), confirmLabel: t('Envoyer') }))) return;
    // Oubli de pièce jointe : on ne regarde que ce que tu as écrit, pas le message cité.
    const own = draft.html.split(/<blockquote/i)[0].replace(/<[^>]*>/g, ' ');
    const mentions = /ci-joint|ci joint|pi[èe]ces? jointes?|en pj\b|\bla pj\b|joint [àa] ce|vous trouverez joint|attached|attachment|enclosed/i.test(`${own} ${draft.subject}`);
    if (mentions && !draft.attachments.length && !(await confirm({ title: t('Pièce jointe oubliée ?'), message: t("Ton message parle d'une pièce jointe, mais aucun fichier n'est joint."), confirmLabel: t('Envoyer quand même') }))) return;

    setStatus({ kind: 'sending' });
    await saving.current;
    closed.current = true; // plus d'enregistrement automatique pendant et après l'envoi
    try {
      // Délai d'annulation : le message attend dans la file d'envoi du serveur.
      const delay = settings.undoSendSeconds * 1000;
      const sendAt = scheduledAt ?? (delay > 0 ? Date.now() + delay : undefined);
      const res = await api.send({ ...draft, draftUid: draftUid.current }, sendAt);
      onSent(res.queued ?? null, !!scheduledAt, draft);
    } catch (e) {
      closed.current = false;
      setStatus({ kind: 'error', message: (e as Error).message });
      toast(t("Échec de l'envoi : {error}", { error: (e as Error).message }), { tone: 'error', duration: 8000 });
    }
  };

  const schedule = async () => {
    const at = await pickDate({ title: t("Programmer l'envoi"), presets: sendPresets(), confirmLabel: t('Programmer') });
    if (at) send(at);
  };

  const insertTemplate = (t: Template) => {
    const editor = editorRef.current;
    if (!editor) return;
    // Variables : {prénom} et {nom} du premier destinataire (ou de son adresse si son nom est inconnu).
    const first = latest.current.to[0];
    const full = (first?.name || first?.address.split('@')[0] || '').trim();
    const [given, ...rest] = full.split(/\s+/);
    const html = t.html
      .replace(/\{(?:prénom|prenom|first name)\}/gi, given || '')
      .replace(/\{(?:nom|last name|name)\}/gi, rest.join(' ') || given || '');
    editor.chain().focus().insertContent(html).run();
  };

  /** Reformule le texte sélectionné (assistant) et le remplace sur place. */
  const [rewriting, setRewriting] = useState(false);
  const rewrite = async (style: 'fix' | 'shorter' | 'formal' | 'friendly') => {
    const editor = editorRef.current;
    if (!editor || rewriting) return;
    const { from, to } = editor.state.selection;
    const text = editor.state.doc.textBetween(from, to, '\n').trim();
    if (!text) { toast(t("Sélectionne d'abord le texte à reformuler"), { tone: 'error' }); return; }
    setRewriting(true);
    // Le texte est figé pendant l'attente : la réponse remplace exactement ce qui était sélectionné.
    editor.setEditable(false);
    try {
      const out = (await api.rewrite(text, style)).text;
      editor.setEditable(true);
      const esc = (v: string) => v.replace(/[&<>]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;' })[c]!);
      editor.chain().focus().insertContentAt({ from, to }, out.split(/\n+/).filter(Boolean).map((p) => `<p>${esc(p)}</p>`).join('')).run();
    } catch (e) {
      toast((e as Error).message, { tone: 'error', duration: 8000 });
    } finally {
      editor.setEditable(true);
      setRewriting(false);
    }
  };

  const saveAsTemplate = async () => {
    const html = latest.current.html;
    if (!html.replace(/<[^>]*>/g, '').trim()) { toast(t("Écris d'abord le texte du modèle"), { tone: 'error' }); return; }
    const name = await prompt({ title: t('Enregistrer comme réponse type'), placeholder: t('Nom du modèle'), initial: latest.current.subject, confirmLabel: t('Enregistrer') });
    if (!name) return;
    onSaveTemplate({ id: crypto.randomUUID(), name, html });
    toast(t('Modèle « {name} » enregistré', { name }));
  };

  const close = async () => {
    if (dirty && hasContent(draft)) {
      await saveDraft();
      toast(t('Brouillon enregistré'));
    }
    closed.current = true;
    onClose();
  };

  const discard = async () => {
    if (hasContent(draft) && !(await confirm({ title: t('Supprimer ce brouillon ?'), confirmLabel: t('Supprimer'), danger: true }))) return;
    closed.current = true;
    await saving.current;
    if (draftUid.current) await api.deleteDraft(draftUid.current, latest.current.fromAccount).catch(() => {});
    onDraftSaved();
    onClose();
  };

  const addFiles = async (files: FileList | File[]) => {
    const list = await Promise.all([...files].map((f) => fileToAttachment(f)));
    const next = [...latest.current.attachments, ...list];
    update({ attachments: next });
    if (next.reduce((s, a) => s + a.size, 0) > SIZE_WARNING) {
      toast(t('Pièces jointes volumineuses : beaucoup de serveurs refusent au-delà de 25 Mo.'), { tone: 'error', duration: 7000 });
    }
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') { e.preventDefault(); send(); }
    if (e.key === 'Escape' && mode === 'expanded') { e.stopPropagation(); setMode('normal'); }
  };

  const title = draft.subject.trim() || t('Nouveau message');
  const busy = status.kind === 'sending';
  const statusText = status.kind === 'saving' ? t('Enregistrement…')
    : status.kind === 'saved' ? t('Brouillon enregistré à {time}', { time: status.at.toLocaleTimeString(locale(), { hour: '2-digit', minute: '2-digit' }) })
      : status.kind === 'error' ? status.message : '';
  const totalSize = draft.attachments.reduce((s, a) => s + a.size, 0);

  return (
    <>
      {mode === 'expanded' && <div className="composer-backdrop" onClick={() => setMode('normal')} />}
      <div
        className={cx('composer', `composer-${mode}`, dragging && 'dragging')}
        role="dialog"
        aria-label={title}
        onKeyDown={onKeyDown}
        onDragOver={(e) => { if (e.dataTransfer.types.includes('Files')) { e.preventDefault(); setDragging(true); } }}
        onDragLeave={(e) => { if (!e.currentTarget.contains(e.relatedTarget as Node)) setDragging(false); }}
        onPaste={(e) => {
          // Image ou fichier collé (capture d'écran, copie depuis l'explorateur) : ajouté en pièce jointe.
          if (!e.clipboardData.files.length) return;
          e.preventDefault();
          // Dans le texte, une image collée s'insère à l'endroit du curseur ; le reste part en pièce jointe.
          const files = [...e.clipboardData.files];
          const editor = editorRef.current;
          const inText = !!editor && !!(e.target as HTMLElement).closest('.editor-content');
          const images = inText ? files.filter((f) => f.type.startsWith('image/')) : [];
          images.forEach((f) => insertImage(editor!, f).catch(() => addFiles([f])));
          const others = files.filter((f) => !images.includes(f));
          if (others.length) addFiles(others);
        }}
        onDrop={(e) => { if (e.dataTransfer.files.length) { e.preventDefault(); setDragging(false); addFiles(e.dataTransfer.files); } }}
      >
        <header className="composer-head" onClick={() => mode === 'minimized' && setMode('normal')}>
          <span className="composer-title">{title}</span>
          <div className="composer-head-actions" onClick={(e) => e.stopPropagation()}>
            <IconButton icon={Minus} label={mode === 'minimized' ? t('Restaurer') : t('Réduire')} size={16} onClick={() => setMode(mode === 'minimized' ? 'normal' : 'minimized')} />
            <IconButton icon={mode === 'expanded' ? Minimize2 : Maximize2} label={mode === 'expanded' ? t('Réduire la fenêtre') : t('Agrandir')} size={15}
              onClick={() => setMode(mode === 'expanded' ? 'normal' : 'expanded')} />
            <IconButton icon={X} label={t('Fermer (le brouillon est conservé)')} size={16} onClick={close} />
          </div>
        </header>

        {mode !== 'minimized' && (
          <>
            <div className="composer-fields">
              {accounts.length > 1 && (
                <div className="field">
                  <span className="field-label">{t('De')}</span>
                  <select
                    className="from-select"
                    value={draft.fromAccount ?? ''}
                    aria-label={t('Compte expéditeur')}
                    onChange={(e) => {
                      // Changer d'expéditeur : l'ancien brouillon appartient à l'autre compte, on en repart à zéro.
                      const old = draftUid.current;
                      const oldAccount = draft.fromAccount;
                      draftUid.current = null;
                      if (old) api.deleteDraft(old, oldAccount).catch(() => {});
                      // La signature suit le compte expéditeur (si elle n'a pas été retouchée à la main).
                      // On ne compare que le texte de la signature : l'éditeur réécrit le séparateur qui la précède.
                      const [before, after] = [signatureHtml(settings, oldAccount), signatureHtml(settings, e.target.value)];
                      const editor = editorRef.current;
                      const html = editor?.getHTML() ?? '';
                      const swapped = editor && before !== after && before && html.includes(before) ? html.replace(before, after) : null;
                      if (swapped) editor!.commands.setContent(swapped);
                      const patch = { fromAccount: e.target.value, draftUid: null, replyTo: null, ...(swapped ? { html: swapped } : {}) };
                      // Changer d'expéditeur sans avoir rien écrit ne crée pas de brouillon.
                      if (dirty) update(patch); else setDraft((d) => ({ ...d, ...patch }));
                    }}
                  >
                    {accounts.map((a) => <option key={a.id} value={a.id}>{a.name ? `${a.name} <${a.user}>` : a.user}</option>)}
                  </select>
                </div>
              )}
              <RecipientField
                label={t('À')}
                value={draft.to}
                onChange={(to) => update({ to })}
                autoFocus={!draft.to.length}
                trailing={(
                  <span className="cc-toggles">
                    {!showCc && <button type="button" className="link-btn" onClick={() => setShowCc(true)}>{t('Cc')}</button>}
                    {!showBcc && <button type="button" className="link-btn" onClick={() => setShowBcc(true)}>{t('Cci')}</button>}
                  </span>
                )}
              />
              {showCc && <RecipientField label={t('Cc')} value={draft.cc} onChange={(cc) => update({ cc })} />}
              {showBcc && <RecipientField label={t('Cci')} value={draft.bcc} onChange={(bcc) => update({ bcc })} />}
              <div className="field">
                <input
                  className="subject-input"
                  placeholder={t('Objet')}
                  value={draft.subject}
                  onChange={(e) => update({ subject: e.target.value })}
                  aria-label={t('Objet')}
                />
              </div>
            </div>

            <div className="composer-body">
              <RichEditor
                content={initial.html}
                onChange={(html) => update({ html })}
                placeholder={t('Écris ton message…')}
                autoFocus={draft.to.length > 0}
                onReady={(e) => { editorRef.current = e; }}
              />
              {draft.attachments.length > 0 && (
                <div className="composer-atts">
                  {draft.attachments.map((a) => (
                    <span key={a.id} className="att-chip">
                      <Paperclip size={13} />
                      <span className="att-name" title={a.filename}>{a.filename}</span>
                      <span className="muted">{fileSize(a.size)}</span>
                      <button type="button" aria-label={t('Retirer {name}', { name: a.filename })} onClick={() => update({ attachments: draft.attachments.filter((x) => x.id !== a.id) })}>
                        <X size={12} />
                      </button>
                    </span>
                  ))}
                  {draft.attachments.length > 1 && <span className="muted">{t('Total {size}', { size: fileSize(totalSize) })}</span>}
                </div>
              )}
              {dragging && <div className="drop-hint">{t('Dépose tes fichiers pour les joindre')}</div>}
            </div>

            <footer className="composer-foot">
              <div className="split-btn">
                <button type="button" className="btn btn-primary" onClick={() => send()} disabled={busy} title={t('Envoyer (Ctrl+Entrée)')}>
                  {busy ? <Spinner size={16} /> : <Send size={16} />} {t('Envoyer')}
                </button>
                <Menu
                  trigger={(open) => (
                    <button type="button" className="btn btn-primary split-caret" onClick={open} disabled={busy} aria-label={t("Options d'envoi")}>
                      <ChevronDown size={16} />
                    </button>
                  )}
                  items={[
                    { label: t("Programmer l'envoi…"), icon: CalendarClock, onSelect: schedule },
                    'sep' as const,
                    ...[3, 7].map((n) => ({ label: t('Me prévenir sans réponse sous {n} jours', { n }), icon: BellRing, onSelect: () => update({ followUpDays: n }) })),
                  ]}
                  align="left"
                  up
                />
              </div>
              <IconButton icon={Paperclip} label={t('Joindre des fichiers')} onClick={() => fileInput.current?.click()} />
              <Menu
                trigger={(open) => <IconButton icon={FileText} label={t('Réponses types')} onClick={open} />}
                items={[
                  ...settings.templates.map((t) => ({ label: t.name, onSelect: () => insertTemplate(t) })),
                  ...(settings.templates.length ? ['sep' as const] : []),
                  { label: t('Enregistrer comme réponse type…'), icon: Save, onSelect: saveAsTemplate },
                ]}
                align="left"
                up
              />
              {assist && (
                <Menu
                  trigger={(open) => (rewriting ? <span className="icon-btn"><Spinner size={15} /></span> : <IconButton icon={Sparkles} label={t('Reformuler le texte sélectionné')} onClick={open} />)}
                  items={[
                    { label: t('Corriger les fautes'), onSelect: () => rewrite('fix') },
                    { label: t('Plus court'), onSelect: () => rewrite('shorter') },
                    { label: t('Plus formel'), onSelect: () => rewrite('formal') },
                    { label: t('Plus chaleureux'), onSelect: () => rewrite('friendly') },
                  ]}
                  align="left"
                  up
                />
              )}
              <input ref={fileInput} type="file" multiple hidden onChange={(e) => { if (e.target.files) addFiles(e.target.files); e.target.value = ''; }} />
              {!!draft.followUpDays && (
                <button type="button" className="pill pill-follow" title={t('Ne plus me prévenir')} onClick={() => update({ followUpDays: null })}>
                  <BellRing size={13} /> {t('Relance sous {n} j', { n: draft.followUpDays })} <X size={12} />
                </button>
              )}
              <span className={cx('composer-status', status.kind === 'error' && 'error')}>{statusText}</span>
              <IconButton icon={Trash2} label={t('Supprimer le brouillon')} onClick={discard} />
            </footer>
          </>
        )}
      </div>
    </>
  );
}
