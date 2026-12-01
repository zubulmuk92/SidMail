import { useEffect, useRef } from 'react';

type Handlers = Record<string, (e: KeyboardEvent) => void>;

const isTyping = (t: EventTarget | null) => {
  const el = t as HTMLElement | null;
  return !!el && (el.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(el.tagName));
};

/**
 * Raccourcis clavier globaux, désactivés pendant la saisie et quand une fenêtre modale est ouverte.
 * Clés : "j", "Delete", "ctrl+a", et les séquences "g i".
 */
export function useShortcuts(handlers: Handlers) {
  const ref = useRef(handlers);
  ref.current = handlers;

  useEffect(() => {
    let prefix: string | null = null;
    let prefixTimer: ReturnType<typeof setTimeout>;

    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented || isTyping(e.target) || document.querySelector('dialog[open], .composer:focus-within')) return;
      if (e.altKey) return;
      const key = (e.ctrlKey || e.metaKey ? 'ctrl+' : '') + (e.key.length === 1 ? e.key.toLowerCase() : e.key);
      if ((e.ctrlKey || e.metaKey) && !ref.current[key]) return;

      const combo = prefix ? `${prefix} ${key}` : key;
      prefix = null;
      clearTimeout(prefixTimer);
      if (ref.current[combo]) {
        e.preventDefault();
        ref.current[combo](e);
        return;
      }
      if (Object.keys(ref.current).some((k) => k.startsWith(`${key} `))) {
        prefix = key;
        prefixTimer = setTimeout(() => { prefix = null; }, 1200);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);
}
