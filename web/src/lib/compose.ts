import { api } from '../api';
import type { Address, Draft, LocalAttachment, Message, Settings } from '../types';
import { escapeHtml, fileToAttachment, fullAddress, longDate, prefixSubject, textToHtml } from './format';
import type { ReplyMode } from '../components/Reader';
import { t } from '../i18n';

/** Signature du compte expéditeur si elle existe, sinon la signature par défaut. */
/** Texte de la signature seule (sans le séparateur). */
export const signatureHtml = (s: Settings, account?: string | null) => (account && s.signatures?.[account]) || s.signature;

const signature = (s: Settings, account?: string | null) => {
  const html = signatureHtml(s, account);
  return html ? `<p></p><p>-- </p>${html}` : '';
};

export function newDraft(settings: Settings, to: Address[] = [], subject = '', account?: string | null): Draft {
  return { to, cc: [], bcc: [], subject, html: `<p></p>${signature(settings, account)}`, attachments: [] };
}

/** Corps d'origine prêt à être cité (HTML nettoyé ou texte converti en paragraphes). */
function originalBody(m: Message): string {
  if (m.html) {
    // Les images insérées dans le texte restent visibles dans la réponse ou le brouillon repris.
    let html = new DOMParser().parseFromString(m.html, 'text/html').body.innerHTML;
    for (const [cid, data] of Object.entries(m.inline)) html = html.split(`cid:${cid}`).join(data);
    return html;
  }
  return textToHtml(m.text).split(/\n{2,}/).map((p) => `<p>${p.replace(/\n/g, '<br>')}</p>`).join('');
}

async function downloadAttachments(m: Message): Promise<LocalAttachment[]> {
  return Promise.all(m.attachments.map(async (a) => {
    const res = await fetch(api.attachmentUrl(m.folder, m.uid, a.index, false, m.account));
    if (!res.ok) throw new Error(t('Pièce jointe « {name} » indisponible', { name: a.filename }));
    return fileToAttachment(await res.blob(), a.filename);
  }));
}

const sameAddress = (a: Address, b: string) => a.address.toLowerCase() === b.toLowerCase();

export async function replyDraft(m: Message, mode: ReplyMode, settings: Settings, user: string, account?: string | null): Promise<Draft> {
  const sig = signature(settings, account);
  const quoteHeader = t('Le {date}, {from} a écrit :', { date: escapeHtml(longDate(m.date)), from: escapeHtml(m.from ? fullAddress(m.from) : t('expéditeur inconnu')) });

  if (mode === 'forward') {
    const header = [
      t('---------- Message transféré ----------'),
      t('De : {v}', { v: m.from ? fullAddress(m.from) : '' }),
      t('Date : {v}', { v: longDate(m.date) }),
      t('Objet : {v}', { v: m.subject }),
      t('À : {v}', { v: m.to.map(fullAddress).join(', ') }),
      ...(m.cc.length ? [t('Cc : {v}', { v: m.cc.map(fullAddress).join(', ') })] : []),
    ].map(escapeHtml).join('<br>');
    return {
      to: [], cc: [], bcc: [],
      subject: prefixSubject('Tr:', m.subject),
      html: `<p></p>${sig}<p></p><p>${header}</p>${originalBody(m)}`,
      attachments: await downloadAttachments(m),
    };
  }

  // Réponse depuis "Envoyés" : on répond aux destinataires d'origine, pas à soi-même.
  const fromMe = !!m.from && sameAddress(m.from, user);
  const primary = fromMe ? m.to : [m.replyTo || m.from].filter((a): a is Address => !!a);
  const taken = new Set([user.toLowerCase(), ...primary.map((a) => a.address.toLowerCase())]);
  const cc = mode === 'replyAll'
    ? [...m.to, ...m.cc].filter((a) => {
      const key = a.address.toLowerCase();
      if (taken.has(key)) return false;
      taken.add(key);
      return true;
    })
    : [];

  return {
    to: primary, cc, bcc: [],
    subject: prefixSubject('Re:', m.subject),
    html: `<p></p>${sig}<p></p><p>${quoteHeader}</p><blockquote>${originalBody(m)}</blockquote>`,
    attachments: [],
    inReplyTo: m.messageId,
    references: [...m.references, m.messageId].filter((x): x is string => !!x),
    replyTo: { folder: m.folder, uid: m.uid },
  };
}

/** Reprend un brouillon existant pour continuer à l'écrire. */
export async function draftFromMessage(m: Message): Promise<Draft> {
  return {
    to: m.to, cc: m.cc, bcc: m.bcc,
    subject: m.subject === t('(sans objet)') ? '' : m.subject,
    html: originalBody(m),
    attachments: await downloadAttachments(m),
    draftUid: m.uid,
    // Garde le lien avec la conversation d'origine.
    inReplyTo: m.inReplyTo,
    references: m.references,
  };
}
