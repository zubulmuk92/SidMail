import { useEffect, useMemo, useRef, useState } from 'react';
import { Ban, MailX, Search, Trash2, X } from 'lucide-react';
import { api } from '../api';
import { fileSize, normalize } from '../lib/format';
import type { Address, SenderStat } from '../types';
import { Avatar, IconButton, Spinner } from './ui';
import { locale, t, tn } from '../i18n';

interface Props {
  onClose: () => void;
  /** Affiche les messages de cet expéditeur. */
  onShow: (address: string) => void;
  onBlock: (address: string) => void;
  onMailto: (to: Address, subject?: string) => void;
  /** La boîte de réception a changé : la liste derrière la fenêtre doit se rafraîchir. */
  onChanged: () => void;
}

/** Grand ménage : les expéditeurs de la boîte de réception classés par volume, à traiter en un clic. */
export function CleanupDialog({ onClose, onShow, onBlock, onMailto, onChanged }: Props) {
  const ref = useRef<HTMLDialogElement>(null);
  const [senders, setSenders] = useState<SenderStat[] | null>(null);
  const [error, setError] = useState('');
  const [filter, setFilter] = useState('');
  const [busy, setBusy] = useState<string | null>(null);
  const [note, setNote] = useState('');
  useEffect(() => { ref.current?.showModal(); }, []);
  useEffect(() => { api.senders().then(setSenders).catch((e) => setError(e.message)); }, []);

  const shown = useMemo(() => {
    const needle = normalize(filter.trim());
    return (senders ?? []).filter((s) => !needle || normalize(`${s.name} ${s.address}`).includes(needle));
  }, [senders, filter]);
  const total = (senders ?? []).reduce((n, s) => n + s.count, 0);

  const trash = async (s: SenderStat) => {
    if (!window.confirm(tn(s.count, 'Mettre à la corbeille {n} message de {who} ?', 'Mettre à la corbeille les {n} messages de {who} ?', { who: s.name || s.address }))) return;
    setBusy(s.address);
    try {
      const { count } = await api.trashSender(s.address);
      setSenders((list) => (list ?? []).filter((x) => x.address !== s.address));
      setNote(tn(count, '{n} message mis à la corbeille.', '{n} messages mis à la corbeille.'));
      onChanged();
    } catch (e) {
      setNote((e as Error).message);
    } finally {
      setBusy(null);
    }
  };

  const unsubscribe = (s: SenderStat) => {
    if (!s.unsubscribe) return;
    if (s.unsubscribe.startsWith('mailto:')) {
      const [address, query] = s.unsubscribe.slice(7).split('?');
      onMailto({ name: '', address: decodeURIComponent(address) }, new URLSearchParams(query || '').get('subject') || 'unsubscribe');
      onClose();
    } else {
      window.open(s.unsubscribe, '_blank', 'noopener');
    }
  };

  return (
    <dialog ref={ref} className="modal modal-wide cleanup" onCancel={(e) => { e.preventDefault(); onClose(); }} onClick={(e) => e.target === ref.current && onClose()}>
      <div className="modal-head">
        <h2 className="modal-title">{t('Grand ménage')}</h2>
        <IconButton icon={X} label={t('Fermer')} onClick={onClose} />
      </div>
      <p className="muted small">
        {senders
          ? t('{n} messages dans la boîte de réception, de {senders} expéditeurs. Les plus encombrants en premier.', { n: total.toLocaleString(locale()), senders: senders.length })
          : t('Analyse de la boîte de réception…')}
      </p>
      {error && <p className="error-text small">{error}</p>}
      {!senders && !error && <div className="cleanup-wait"><Spinner size={22} /></div>}
      {senders && (
        <>
          <input className="input" placeholder={t('Filtrer les expéditeurs…')} value={filter} onChange={(e) => setFilter(e.target.value)} />
          {note && <p className="muted small" role="status">{note}</p>}
          <ul className="cleanup-list">
            {shown.map((s) => (
              <li key={s.address} className="cleanup-row">
                <Avatar address={{ name: s.name, address: s.address }} size={32} />
                <div className="cleanup-who">
                  <strong>{s.name || s.address}</strong>
                  <span className="muted small">{s.name ? `${s.address} · ` : ''}{fileSize(s.size)}</span>
                </div>
                <span className="cleanup-count" title={tn(s.count, '{n} message', '{n} messages')}>{s.count.toLocaleString(locale())}</span>
                <div className="cleanup-actions">
                  <IconButton icon={Search} label={t('Voir ses messages')} size={16} onClick={() => { onShow(s.address); onClose(); }} />
                  {s.unsubscribe && <IconButton icon={MailX} label={t('Se désabonner')} size={16} onClick={() => unsubscribe(s)} />}
                  <IconButton icon={Ban} label={t('Bloquer cet expéditeur')} size={16} onClick={() => onBlock(s.address)} />
                  {busy === s.address
                    ? <span className="icon-btn"><Spinner size={15} /></span>
                    : <IconButton icon={Trash2} label={t('Tout mettre à la corbeille')} size={16} onClick={() => trash(s)} />}
                </div>
              </li>
            ))}
          </ul>
          {!shown.length && <p className="muted small">{t('Aucun expéditeur ne correspond.')}</p>}
        </>
      )}
    </dialog>
  );
}
