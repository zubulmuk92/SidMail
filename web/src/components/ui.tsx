import { useEffect, useRef, useState, type ReactNode } from 'react';
import type { LucideIcon } from 'lucide-react';
import type { Address } from '../types';
import { avatarHue, cx, initials } from '../lib/format';
import { t } from '../i18n';

export function Avatar({ address, size = 36 }: { address: Address | null | undefined; size?: number }) {
  const hue = avatarHue(address?.address || '?');
  return (
    <span
      className="avatar"
      style={{ width: size, height: size, fontSize: size * 0.38, background: `hsl(${hue} 55% 46%)` }}
      aria-hidden
    >
      {initials(address)}
    </span>
  );
}

interface IconButtonProps {
  icon: LucideIcon;
  label: string;
  onClick?: (e: React.MouseEvent) => void;
  active?: boolean;
  disabled?: boolean;
  size?: number;
  className?: string;
}

export function IconButton({ icon: Icon, label, onClick, active, disabled, size = 18, className }: IconButtonProps) {
  return (
    <button
      type="button"
      className={cx('icon-btn', active && 'active', className)}
      title={label}
      aria-label={label}
      aria-pressed={active}
      onClick={onClick}
      disabled={disabled}
    >
      <Icon size={size} strokeWidth={1.8} />
    </button>
  );
}

export interface MenuItem {
  label: string;
  icon?: LucideIcon;
  onSelect: () => void;
  danger?: boolean;
  disabled?: boolean;
}

/** Menu déroulant : un déclencheur et une liste d'actions. */
export function Menu({ trigger, items, align = 'right', header, up }: {
  trigger: (open: () => void) => ReactNode;
  items: (MenuItem | 'sep')[];
  align?: 'left' | 'right';
  header?: ReactNode;
  /** Ouvre le menu au-dessus du déclencheur (pour les barres en bas d'écran). */
  up?: boolean;
}) {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const close = (e: Event) => { if (!ref.current?.contains(e.target as Node)) setOpen(false); };
    const esc = (e: KeyboardEvent) => { if (e.key === 'Escape') setOpen(false); };
    document.addEventListener('mousedown', close);
    document.addEventListener('keydown', esc);
    return () => { document.removeEventListener('mousedown', close); document.removeEventListener('keydown', esc); };
  }, [open]);
  return (
    <div className="menu-wrap" ref={ref}>
      {trigger(() => setOpen((o) => !o))}
      {open && (
        <div className={cx('menu', align === 'left' && 'menu-left', up && 'menu-up')} role="menu">
          {header}
          {items.map((item, i) => item === 'sep'
            ? <div key={i} className="menu-sep" />
            : (
              <button
                key={i}
                type="button"
                role="menuitem"
                className={cx('menu-item', item.danger && 'danger')}
                disabled={item.disabled}
                onClick={() => { setOpen(false); item.onSelect(); }}
              >
                {item.icon && <item.icon size={16} strokeWidth={1.8} />}
                <span>{item.label}</span>
              </button>
            ))}
        </div>
      )}
    </div>
  );
}

export const Kbd = ({ children }: { children: ReactNode }) => <kbd className="kbd">{children}</kbd>;

export function Spinner({ size = 18 }: { size?: number }) {
  return <span className="spinner" style={{ width: size, height: size }} aria-label={t('Chargement')} />;
}

/** Fenêtre modale simple (contenu libre). */
export function ModalShell({ children, onClose }: { children: ReactNode; onClose: () => void }) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => { ref.current?.showModal(); }, []);
  return (
    <dialog ref={ref} className="modal modal-wide" onCancel={(e) => { e.preventDefault(); onClose(); }}>
      {children}
    </dialog>
  );
}
