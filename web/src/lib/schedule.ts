import { locale, t } from '../i18n';

export interface DatePreset {
  label: string;
  at: number;
}

const at = (base: Date, days: number, hour: number) => {
  const d = new Date(base);
  d.setDate(d.getDate() + days);
  d.setHours(hour, 0, 0, 0);
  return d.getTime();
};

/** Créneaux pour "Me le rappeler plus tard". */
export function snoozePresets(now = new Date()): DatePreset[] {
  const list: DatePreset[] = [];
  if (now.getHours() < 18) {
    const later = new Date(now);
    later.setHours(now.getHours() + 3, 0, 0, 0);
    list.push({ label: t("Plus tard aujourd'hui"), at: later.getTime() });
  }
  list.push({ label: t('Demain matin'), at: at(now, 1, 8) });
  const day = now.getDay(); // 0 dimanche, 6 samedi
  if (day >= 1 && day <= 4) list.push({ label: t('Ce week-end'), at: at(now, 6 - day, 9) });
  list.push({ label: t('La semaine prochaine'), at: at(now, ((8 - day) % 7) || 7, 8) });
  return list;
}

/** Créneaux pour l'envoi programmé. */
export function sendPresets(now = new Date()): DatePreset[] {
  const day = now.getDay();
  return [
    { label: t('Demain matin'), at: at(now, 1, 8) },
    { label: t('Demain après-midi'), at: at(now, 1, 14) },
    { label: t('Lundi matin'), at: at(now, ((8 - day) % 7) || 7, 8) },
  ];
}

/** "aujourd'hui 14:00", "demain 08:00", "lun. 1 déc. 08:00". */
export function formatWhen(ts: number): string {
  const d = new Date(ts);
  const time = d.toLocaleTimeString(locale(), { hour: '2-digit', minute: '2-digit' });
  const today = new Date();
  const startOf = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const diff = Math.round((startOf(d) - startOf(today)) / 86_400_000);
  if (diff === 0) return t("aujourd'hui {time}", { time });
  if (diff === 1) return t('demain {time}', { time });
  return `${d.toLocaleDateString(locale(), { weekday: 'short', day: 'numeric', month: 'short' })} ${time}`;
}

/** Valeur pour <input type="datetime-local"> (heure locale). */
export function toLocalInput(ts: number): string {
  const d = new Date(ts - new Date(ts).getTimezoneOffset() * 60_000);
  return d.toISOString().slice(0, 16);
}
