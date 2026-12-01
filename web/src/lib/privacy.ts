/** Protection de la vie privée dans les mails : pixels espions et liens trompeurs. */

// Adresses typiques des pixels de suivi d'ouverture (services d'envoi en masse).
const TRACKER_URL = /\/(open|track|trk|pixel|beacon|wf\/open|o\.gif|t\.gif|spacer\.gif)\b|[?&](open|track|utm_open)=|\/e\/o\/|list-manage\.com\/track|sendgrid\.net\/wf\/open|mailtrack|google-analytics\.com|\/open\.aspx|mandrillapp\.com\/track|hubspotemail|mailgun\.org\/o\/|awstrack\.me|emltrk\.com|getnotify|bananatag|yesware|mixmax|superhuman\.com\/emails/i;

const tiny = (v: string | null) => v !== null && /^\s*[012](px)?\s*$/.test(v);

function isTracker(img: HTMLImageElement): boolean {
  const src = img.getAttribute('src') || '';
  if (!/^https?:/i.test(src)) return false;
  const style = (img.getAttribute('style') || '').toLowerCase().replace(/\s/g, '');
  const tinyByStyle = /(^|;)(width|height|max-width|max-height):[012](px)?(;|$)/.test(style);
  const hidden = /display:none|visibility:hidden|opacity:0(;|$)/.test(style);
  return tiny(img.getAttribute('width')) || tiny(img.getAttribute('height')) || tinyByStyle || hidden || TRACKER_URL.test(src);
}

/**
 * Retire les pixels espions d'un mail HTML et les compte.
 * Renvoie le contenu à insérer dans le cadre de lecture (styles de l'en-tête compris).
 */
export function stripTrackers(html: string): { html: string; trackers: number } {
  const doc = new DOMParser().parseFromString(html, 'text/html');
  let trackers = 0;
  doc.querySelectorAll('img').forEach((img) => {
    if (isTracker(img)) { img.remove(); trackers += 1; }
  });
  if (!trackers) return { html, trackers: 0 };
  const styles = [...doc.head.querySelectorAll('style')].map((s) => s.outerHTML).join('');
  return { html: styles + doc.body.innerHTML, trackers };
}

/** "mail.exemple.co.uk" -> "exemple.co.uk" (approximation suffisante pour comparer deux domaines). */
function baseDomain(host: string): string {
  const parts = host.toLowerCase().replace(/^www\./, '').split('.');
  const twoLevel = parts.length > 2 && parts[parts.length - 2].length <= 3 && parts[parts.length - 1].length === 2;
  return parts.slice(twoLevel ? -3 : -2).join('.');
}

/**
 * Lien trompeur : le texte affiché ressemble à une adresse web, mais le lien mène à un autre site.
 * Renvoie le domaine affiché si c'est le cas.
 */
export function misleadingLink(text: string, href: string): string | null {
  const shown = text.trim().match(/^(?:https?:\/\/)?((?:[a-z0-9-]+\.)+[a-z]{2,})(?:[/?#:]\S*)?$/i);
  if (!shown) return null;
  let target: string;
  try { target = new URL(href).hostname; } catch { return null; }
  return baseDomain(shown[1]) === baseDomain(target) ? null : shown[1].toLowerCase();
}
