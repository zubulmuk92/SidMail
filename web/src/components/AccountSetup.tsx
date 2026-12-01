import { useEffect, useRef, useState } from 'react';
import { ChevronDown, ExternalLink, Info, ShieldAlert } from 'lucide-react';
import { api } from '../api';
import { cx } from '../lib/format';
import type { Discovery, Security, ServerConfig } from '../types';
import { Spinner } from './ui';
import { t } from '../i18n';

interface Props {
  /** Premier compte : écran plein ; ajout : dans une fenêtre, avec un bouton Annuler. */
  onDone: (id: string) => void;
  onCancel?: () => void;
}

const EMAIL = /^[^\s@]+@[^\s@]+\.[^\s@]+$/;

/** Ajout d'un compte : détection automatique des serveurs, réglages modifiables. */
export function AccountSetup({ onDone, onCancel }: Props) {
  const [email, setEmail] = useState('');
  const [name, setName] = useState('');
  const [password, setPassword] = useState('');
  const [found, setFound] = useState<Discovery | null>(null);
  const [detecting, setDetecting] = useState(false);
  const [advanced, setAdvanced] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const lastDetected = useRef('');
  const [waitingBrowser, setWaitingBrowser] = useState(false);
  const cancelled = useRef(false);
  useEffect(() => () => { cancelled.current = true; }, []);

  /** Connexion par le navigateur : on ouvre la page du fournisseur puis on attend son retour. */
  const browserLogin = async () => {
    if (!found?.oauth) return;
    setError(null);
    try {
      const { url, state } = await api.oauthStart(found.oauth, email.trim());
      window.open(url, '_blank');
      setWaitingBrowser(true);
      const deadline = Date.now() + 10 * 60_000;
      while (!cancelled.current && Date.now() < deadline) {
        await new Promise((r) => setTimeout(r, 1500));
        const st = await api.oauthStatus(state);
        if (!st.done) continue;
        if (st.error) throw new Error(st.error);
        onDone(st.id!);
        return;
      }
      if (!cancelled.current) throw new Error(t('Délai dépassé : recommence la connexion.'));
    } catch (e) {
      setError((e as Error).message);
    } finally {
      setWaitingBrowser(false);
    }
  };

  // Détection dès que l'adresse est complète.
  useEffect(() => {
    const value = email.trim().toLowerCase();
    if (!EMAIL.test(value) || value.split('@')[1] === lastDetected.current.split('@')[1]) return;
    const t = setTimeout(async () => {
      lastDetected.current = value;
      setDetecting(true);
      setError(null);
      try {
        const d = await api.discover(value);
        setFound(d);
        if (!d.found) setAdvanced(true);
      } catch (e) {
        setError((e as Error).message);
      } finally {
        setDetecting(false);
      }
    }, 500);
    return () => clearTimeout(t);
  }, [email]);

  const updateServer = (kind: 'imap' | 'smtp', patch: Partial<ServerConfig>) =>
    setFound((f) => (f ? { ...f, [kind]: { ...f[kind], ...patch } } : f));

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!found) return;
    setBusy(true);
    setError(null);
    try {
      const res = await api.addAccount({
        email: email.trim(), password, name: name.trim(), username: found.username || email.trim(),
        imap: found.imap, smtp: found.smtp, acceptInvalidCerts: found.acceptInvalidCerts, provider: found.provider,
      });
      onDone(res.id);
    } catch (err) {
      setError((err as Error).message);
    } finally {
      setBusy(false);
    }
  };

  const oauthOnly = found?.auth === 'oAuthMicrosoft';
  const passwordLabel = found?.auth === 'appPassword' ? t("Mot de passe d'application") : t('Mot de passe');

  return (
    <form className="login" onSubmit={submit}>
      {!onCancel && <img className="splash-img" src="/logo.png" alt="SidMail" />}
      <h1>{onCancel ? t('Ajouter un compte') : t('Bienvenue dans SidMail')}</h1>
      <p className="muted">
        {t('Fonctionne avec la plupart des messageries (IMAP). Le mot de passe est conservé dans le coffre sécurisé du système.')}
      </p>

      <label className="setting"><span>{t('Adresse e-mail')}</span>
        <input className="input" type="email" autoComplete="username" required value={email}
          onChange={(e) => { setEmail(e.target.value); setFound(null); lastDetected.current = ''; }} placeholder={t('prenom.nom@exemple.fr')} autoFocus />
      </label>

      {detecting && <p className="muted small setup-status"><Spinner size={13} /> {t('Recherche des réglages…')}</p>}
      {found && (
        <div className={cx('setup-found', !found.found && 'warn')}>
          {found.found
            ? <span><strong>{found.providerName || found.imap.host}</strong> · {t(found.source.toLowerCase())}</span>
            : <span>{t('Réglages introuvables automatiquement : complète-les ci-dessous.')}</span>}
        </div>
      )}
      {found?.auth === 'appPassword' && (
        <p className="setup-hint">
          <Info size={14} />
          <span>
            {t("{provider} demande un mot de passe d'application, différent de ton mot de passe habituel.", { provider: found.providerName ?? '' })}
            {found.help && <> <a href={found.help} target="_blank" rel="noopener">{t('Le créer')} <ExternalLink size={12} /></a></>}
          </span>
        </p>
      )}
      {oauthOnly && !found?.oauth && (
        <p className="setup-hint warn">
          <ShieldAlert size={14} />
          <span>{t("{provider} n'accepte plus la connexion par mot de passe, et la connexion par le navigateur n'est pas configurée dans cette version de SidMail.", { provider: found?.providerName ?? '' })}</span>
        </p>
      )}
      {found?.oauth && (
        <>
          <button type="button" className="btn btn-oauth" onClick={browserLogin} disabled={waitingBrowser}>
            {waitingBrowser
              ? <><Spinner size={16} /> {t('Termine la connexion dans ton navigateur…')}</>
              : <>{t('Se connecter avec {provider}', { provider: found.oauth === 'microsoft' ? 'Microsoft' : 'Google' })}</>}
          </button>
          {!oauthOnly && <div className="or-sep"><span>{t("ou avec un mot de passe d'application")}</span></div>}
        </>
      )}

      {!oauthOnly && (
        <>
          <label className="setting"><span>{passwordLabel}</span>
            <input className="input" type="password" autoComplete="current-password" required value={password} onChange={(e) => setPassword(e.target.value)} />
          </label>
          <label className="setting"><span>{t('Nom affiché sur tes envois')}</span>
            <input className="input" value={name} onChange={(e) => setName(e.target.value)} placeholder={t('Prénom Nom')} />
          </label>
        </>
      )}

      {found && (
        <button type="button" className="link-btn muted setup-toggle" onClick={() => setAdvanced((a) => !a)}>
          {t('Réglages avancés')} <ChevronDown size={14} className={cx(advanced && 'flip')} />
        </button>
      )}
      {found && advanced && (
        <div className="setup-advanced">
          <label className="setting"><span>{t('Identifiant de connexion')}</span>
            <input className="input" value={found.username} onChange={(e) => setFound({ ...found, username: e.target.value })} />
          </label>
          {(['imap', 'smtp'] as const).map((kind) => (
            <fieldset key={kind} className="server-row">
              <legend>{kind === 'imap' ? t('Réception (IMAP)') : t('Envoi (SMTP)')}</legend>
              <input className="input" aria-label={t('Serveur')} value={found[kind].host} onChange={(e) => updateServer(kind, { host: e.target.value.trim() })} />
              <input className="input port" aria-label={t('Port')} inputMode="numeric" value={found[kind].port}
                onChange={(e) => updateServer(kind, { port: Number(e.target.value.replace(/\D/g, '')) || 0 })} />
              <select className="input" aria-label={t('Sécurité')} value={found[kind].security} onChange={(e) => updateServer(kind, { security: e.target.value as Security })}>
                <option value="tls">SSL/TLS</option>
                <option value="starttls">STARTTLS</option>
              </select>
            </fieldset>
          ))}
          <label className="setting-inline">
            <input type="checkbox" checked={found.acceptInvalidCerts} onChange={(e) => setFound({ ...found, acceptInvalidCerts: e.target.checked })} />
            <span>{t('Accepter un certificat non vérifié (seulement pour un pont local, comme Proton Bridge)')}</span>
          </label>
        </div>
      )}

      {error && <p className="login-error">{error}</p>}
      <div className="setup-actions">
        {onCancel && <button type="button" className="btn" onClick={onCancel}>{t('Annuler')}</button>}
        {!oauthOnly && (
          <button type="submit" className="btn btn-primary login-btn" disabled={busy || !found || detecting}>
            {busy ? <><Spinner size={16} /> {t('Vérification…')}</> : t('Se connecter')}
          </button>
        )}
      </div>
    </form>
  );
}
