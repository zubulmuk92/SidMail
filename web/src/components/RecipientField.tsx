import { useEffect, useRef, useState } from 'react';
import { X } from 'lucide-react';
import { api } from '../api';
import { cx, displayName, fullAddress } from '../lib/format';
import type { Address } from '../types';
import { Avatar } from './ui';
import { t } from '../i18n';

const EMAIL = /^[^\s@<>]+@[^\s@<>]+\.[^\s@<>]+$/;
export const isValidAddress = (a: Address) => EMAIL.test(a.address);

/** "Nom <a@b.fr>, c@d.fr; ..." vers une liste d'adresses. */
export function parseAddresses(input: string): Address[] {
  return input.split(/[,;\n]+/).map((part) => part.trim()).filter(Boolean).map((part) => {
    const m = part.match(/^\s*"?([^"<]*?)"?\s*<([^>]+)>\s*$/);
    return m ? { name: m[1].trim(), address: m[2].trim() } : { name: '', address: part.replace(/^mailto:/i, '') };
  });
}

interface Props {
  label: string;
  value: Address[];
  onChange: (v: Address[]) => void;
  autoFocus?: boolean;
  trailing?: React.ReactNode;
}

export function RecipientField({ label, value, onChange, autoFocus, trailing }: Props) {
  const [text, setText] = useState('');
  const [suggestions, setSuggestions] = useState<Address[]>([]);
  const [active, setActive] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    const q = text.trim();
    if (q.length < 2) { setSuggestions([]); return; }
    let cancelled = false;
    const t = setTimeout(() => {
      api.contacts(q).then((list) => {
        if (cancelled) return;
        const taken = new Set(value.map((a) => a.address.toLowerCase()));
        setSuggestions(list.filter((a) => !taken.has(a.address.toLowerCase())));
        setActive(0);
      }).catch(() => {});
    }, 120);
    return () => { cancelled = true; clearTimeout(t); };
  }, [text, value]);

  const add = (list: Address[]) => {
    const taken = new Set(value.map((a) => a.address.toLowerCase()));
    const fresh = list.filter((a) => a.address && !taken.has(a.address.toLowerCase()));
    if (fresh.length) onChange([...value, ...fresh]);
    setText('');
    setSuggestions([]);
  };

  const commitText = () => { if (text.trim()) add(parseAddresses(text)); };

  const onKeyDown = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (suggestions.length && (e.key === 'ArrowDown' || e.key === 'ArrowUp')) {
      e.preventDefault();
      setActive((i) => (i + (e.key === 'ArrowDown' ? 1 : -1) + suggestions.length) % suggestions.length);
    } else if ((e.key === 'Enter' || e.key === 'Tab') && suggestions.length) {
      e.preventDefault();
      add([suggestions[active]]);
    } else if (e.key === 'Enter' || e.key === ',' || e.key === ';') {
      if (text.trim()) { e.preventDefault(); commitText(); }
    } else if (e.key === 'Backspace' && !text && value.length) {
      onChange(value.slice(0, -1));
    } else if (e.key === 'Escape' && suggestions.length) {
      e.stopPropagation();
      setSuggestions([]);
    }
  };

  return (
    <div className="field recipients" onClick={() => inputRef.current?.focus()}>
      <span className="field-label">{label}</span>
      <div className="chips-input">
        {value.map((a, i) => (
          <span key={a.address + i} className={cx('rchip', !isValidAddress(a) && 'invalid')} title={fullAddress(a)}>
            {displayName(a)}
            <button type="button" aria-label={t('Retirer {name}', { name: a.address })} onClick={(e) => { e.stopPropagation(); onChange(value.filter((_, j) => j !== i)); }}>
              <X size={12} />
            </button>
          </span>
        ))}
        <input
          ref={inputRef}
          value={text}
          autoFocus={autoFocus}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={onKeyDown}
          onBlur={() => setTimeout(commitText, 150)}
          onPaste={(e) => {
            const pasted = e.clipboardData.getData('text');
            if (/[,;\n]/.test(pasted)) { e.preventDefault(); add(parseAddresses(pasted)); }
          }}
          aria-label={label}
        />
      </div>
      {trailing}
      {suggestions.length > 0 && (
        <ul className="suggestions" role="listbox">
          {suggestions.map((s, i) => (
            <li
              key={s.address}
              role="option"
              aria-selected={i === active}
              className={cx(i === active && 'active')}
              onMouseDown={(e) => { e.preventDefault(); add([s]); }}
              onMouseEnter={() => setActive(i)}
            >
              <Avatar address={s} size={28} />
              <span className="sugg-text">
                <span>{s.name || s.address}</span>
                {s.name && <span className="muted">{s.address}</span>}
              </span>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
