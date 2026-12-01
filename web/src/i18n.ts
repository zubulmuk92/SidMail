import { en } from './i18n/en';

/** Langue de l'interface. Le français sert de clé : une phrase absente du dictionnaire reste en français. */
export type Lang = 'fr' | 'en';
export type LangSetting = 'system' | Lang;

const detect = (): Lang => (typeof navigator !== 'undefined' && !navigator.language.toLowerCase().startsWith('fr') ? 'en' : 'fr');

let lang: Lang = detect();

export function setLang(setting: LangSetting | undefined) {
  lang = !setting || setting === 'system' ? detect() : setting;
  document.documentElement.lang = lang;
}

export const getLang = () => lang;

/** Locale pour les dates et les nombres. */
export const locale = () => (lang === 'en' ? 'en-GB' : 'fr-FR');

function fill(s: string, vars?: Record<string, string | number>) {
  return vars ? s.replace(/\{(\w+)\}/g, (m, k) => (k in vars ? String(vars[k]) : m)) : s;
}

/** Traduit une phrase française ; les {variables} sont remplacées. */
export function t(fr: string, vars?: Record<string, string | number>): string {
  return fill(lang === 'en' ? (en[fr] ?? fr) : fr, vars);
}

/** Singulier ou pluriel selon n ({n} est remplacé). */
export function tn(n: number, one: string, many: string, vars?: Record<string, string | number>): string {
  // Français : 0 et 1 au singulier ; anglais : seul 1 est au singulier.
  const plural = lang === 'en' ? n !== 1 : n > 1;
  return t(plural ? many : one, { n, ...vars });
}
