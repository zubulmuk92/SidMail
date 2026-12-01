import { createContext, useCallback, useContext, useEffect, useRef, useState, type ReactNode } from 'react';
import { CalendarClock, X } from 'lucide-react';
import { formatWhen, toLocalInput, type DatePreset } from '../lib/schedule';
import { t } from '../i18n';

// ---- Toasts ----------------------------------------------------------------------
interface Toast {
  id: number;
  message: string;
  action?: { label: string; onClick: () => void };
  tone?: 'error';
}
type ShowToast = (message: string, opts?: { action?: Toast['action']; tone?: 'error'; duration?: number }) => void;

// ---- Boîtes de dialogue ----------------------------------------------------------
interface DialogRequest {
  title: string;
  message?: string;
  confirmLabel?: string;
  danger?: boolean;
  input?: { initial?: string; placeholder?: string };
  resolve: (value: string | boolean | null) => void;
}

interface DateRequest {
  title: string;
  presets: DatePreset[];
  confirmLabel: string;
  resolve: (value: number | null) => void;
}

interface FeedbackApi {
  toast: ShowToast;
  /** Choix d'une date : créneaux rapides ou date et heure libres. */
  pickDate: (opts: Omit<DateRequest, 'resolve'>) => Promise<number | null>;
  confirm: (opts: Omit<DialogRequest, 'resolve' | 'input'>) => Promise<boolean>;
  prompt: (opts: Omit<DialogRequest, 'resolve' | 'input'> & { initial?: string; placeholder?: string }) => Promise<string | null>;
}

const FeedbackContext = createContext<FeedbackApi>(null!);
export const useFeedback = () => useContext(FeedbackContext);

export function FeedbackProvider({ children }: { children: ReactNode }) {
  const [toasts, setToasts] = useState<Toast[]>([]);
  const [dialog, setDialog] = useState<DialogRequest | null>(null);
  const [dateDialog, setDateDialog] = useState<DateRequest | null>(null);
  const nextId = useRef(1);

  const dismiss = useCallback((id: number) => setToasts((t) => t.filter((x) => x.id !== id)), []);

  const toast = useCallback<ShowToast>((message, opts = {}) => {
    const id = nextId.current++;
    setToasts((t) => [...t.slice(-3), { id, message, action: opts.action, tone: opts.tone }]);
    setTimeout(() => dismiss(id), opts.duration ?? (opts.action ? 5000 : 3500));
  }, [dismiss]);

  const confirm = useCallback<FeedbackApi['confirm']>((opts) =>
    new Promise((resolve) => setDialog({ ...opts, resolve: (v) => resolve(v === true) })), []);

  const prompt = useCallback<FeedbackApi['prompt']>(({ initial, placeholder, ...opts }) =>
    new Promise((resolve) => setDialog({ ...opts, input: { initial, placeholder }, resolve: (v) => resolve(typeof v === 'string' ? v : null) })), []);

  const pickDate = useCallback<FeedbackApi['pickDate']>((opts) =>
    new Promise((resolve) => setDateDialog({ ...opts, resolve })), []);

  return (
    <FeedbackContext.Provider value={{ toast, confirm, prompt, pickDate }}>
      {children}
      <div className="toasts" aria-live="polite">
        {toasts.map((item) => (
          <div key={item.id} className={`toast ${item.tone === 'error' ? 'toast-error' : ''}`}>
            <span>{item.message}</span>
            {item.action && (
              <button type="button" className="toast-action" onClick={() => { item.action!.onClick(); dismiss(item.id); }}>
                {item.action.label}
              </button>
            )}
            <button type="button" className="toast-close" aria-label={t('Fermer')} onClick={() => dismiss(item.id)}><X size={14} /></button>
          </div>
        ))}
      </div>
      {dialog && <DialogView request={dialog} onDone={(v) => { dialog.resolve(v); setDialog(null); }} />}
      {dateDialog && <DateView request={dateDialog} onDone={(v) => { dateDialog.resolve(v); setDateDialog(null); }} />}
    </FeedbackContext.Provider>
  );
}

function DialogView({ request, onDone }: { request: DialogRequest; onDone: (v: string | boolean | null) => void }) {
  const ref = useRef<HTMLDialogElement>(null);
  const [value, setValue] = useState(request.input?.initial ?? '');
  useEffect(() => { ref.current?.showModal(); }, []);
  return (
    <dialog ref={ref} className="modal modal-small" onCancel={(e) => { e.preventDefault(); onDone(null); }}>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          onDone(request.input ? (value.trim() || null) : true);
        }}
      >
        <h2 className="modal-title">{request.title}</h2>
        {request.message && <p className="modal-text">{request.message}</p>}
        {request.input && (
          <input className="input" autoFocus value={value} placeholder={request.input.placeholder} onChange={(e) => setValue(e.target.value)} />
        )}
        <div className="modal-actions">
          <button type="button" className="btn" onClick={() => onDone(null)}>{t('Annuler')}</button>
          <button type="submit" className={`btn ${request.danger ? 'btn-danger' : 'btn-primary'}`} autoFocus={!request.input}>
            {request.confirmLabel || t('Valider')}
          </button>
        </div>
      </form>
    </dialog>
  );
}

function DateView({ request, onDone }: { request: DateRequest; onDone: (v: number | null) => void }) {
  const ref = useRef<HTMLDialogElement>(null);
  const [custom, setCustom] = useState(() => toLocalInput(request.presets[0]?.at ?? Date.now() + 3_600_000));
  useEffect(() => { ref.current?.showModal(); }, []);
  const customTs = new Date(custom).getTime();
  const valid = customTs > Date.now();
  return (
    <dialog ref={ref} className="modal modal-small" onCancel={(e) => { e.preventDefault(); onDone(null); }}
      onClick={(e) => e.target === ref.current && onDone(null)}>
      <h2 className="modal-title">{request.title}</h2>
      <div className="presets">
        {request.presets.map((p) => (
          <button key={p.label} type="button" className="preset" onClick={() => onDone(p.at)}>
            <span>{p.label}</span>
            <span className="muted">{formatWhen(p.at)}</span>
          </button>
        ))}
      </div>
      <form
        className="custom-date"
        onSubmit={(e) => { e.preventDefault(); if (valid) onDone(customTs); }}
      >
        <label className="setting">
          <span><CalendarClock size={14} /> {t('Date et heure')}</span>
          <input className="input" type="datetime-local" value={custom} min={toLocalInput(Date.now())} onChange={(e) => setCustom(e.target.value)} />
        </label>
        <div className="modal-actions">
          <button type="button" className="btn" onClick={() => onDone(null)}>{t('Annuler')}</button>
          <button type="submit" className="btn btn-primary" disabled={!valid}>{request.confirmLabel}</button>
        </div>
      </form>
    </dialog>
  );
}
