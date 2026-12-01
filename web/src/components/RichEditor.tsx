import { useEffect, useRef } from 'react';
import { EditorContent, useEditor, useEditorState, type Editor } from '@tiptap/react';
import StarterKit from '@tiptap/starter-kit';
import Image from '@tiptap/extension-image';
import { Color, TextStyle } from '@tiptap/extension-text-style';
import { Placeholder } from '@tiptap/extensions';
import {
  Bold, Heading2, Heading3, ImagePlus, Italic, Link2, List, ListOrdered, Palette, Quote, RemoveFormatting, Smile, Strikethrough, Underline as UnderlineIcon,
} from 'lucide-react';
import { useFeedback } from './feedback';
import { IconButton, Menu } from './ui';
import { t } from '../i18n';

interface Props {
  content: string;
  onChange: (html: string) => void;
  placeholder?: string;
  autoFocus?: boolean;
  onReady?: (editor: Editor) => void;
  compact?: boolean;
}

const TEXT_COLORS = ['#18181b', '#6b7280', '#e5484d', '#f76b15', '#b58900', '#30a46c', '#12a594', '#2f6fed', '#5b5bd6', '#8e4ec6', '#d6409f'];
const EMOJIS = '😀 😄 😁 😂 🙂 😉 😊 😍 😘 😎 🤔 😅 😇 🥳 😴 😢 😭 😡 😱 🤯 👍 👎 👌 🙏 👏 💪 🤝 👋 ✌️ 🙌 ❤️ 🔥 ✨ 🎉 ⭐ ✅ ❌ ⚠️ ❓ ❗ 💡 📌 📎 📅 📞 ✉️ 💬 ⏰ 🚀 ☕ 🍕 🎂 🎁 🌞 🌧️ 🏠 🚗 ✈️ 💶 📈'.split(' ');

/** Largeur maximale d'une image insérée dans le texte ; au-delà elle est réduite pour alléger le message. */
const IMAGE_MAX_WIDTH = 1400;
const IMAGE_MAX_BYTES = 400 * 1024;

/** Insère une image dans le texte (réduite si elle est très grande). */
export async function insertImage(editor: Editor, file: Blob) {
  const original: string = await new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = () => reject(reader.error);
    reader.readAsDataURL(file);
  });
  const img = new window.Image();
  await new Promise((resolve, reject) => { img.onload = resolve; img.onerror = reject; img.src = original; });
  let src = original;
  if (img.naturalWidth > IMAGE_MAX_WIDTH || file.size > IMAGE_MAX_BYTES) {
    const scale = Math.min(1, IMAGE_MAX_WIDTH / img.naturalWidth);
    const canvas = document.createElement('canvas');
    canvas.width = Math.round(img.naturalWidth * scale);
    canvas.height = Math.round(img.naturalHeight * scale);
    const ctx = canvas.getContext('2d')!;
    ctx.fillStyle = '#fff'; // la transparence devient blanche en JPEG
    ctx.fillRect(0, 0, canvas.width, canvas.height);
    ctx.drawImage(img, 0, 0, canvas.width, canvas.height);
    src = canvas.toDataURL('image/jpeg', 0.86);
  }
  editor.chain().focus().setImage({ src }).run();
}

export function RichEditor({ content, onChange, placeholder, autoFocus, onReady, compact }: Props) {
  // L'éditeur normalise le contenu juste après le chargement : seules les mises à jour
  // qui suivent une action de l'utilisateur comptent comme une modification.
  const touched = useRef(false);
  const touch = () => { touched.current = true; };
  const editor = useEditor({
    extensions: [
      StarterKit.configure({ link: { openOnClick: false, autolink: true, defaultProtocol: 'https' }, heading: { levels: [2, 3] } }),
      Image.configure({ allowBase64: true, inline: true }),
      TextStyle,
      Color,
      Placeholder.configure({ placeholder: placeholder || '' }),
    ],
    content,
    autofocus: autoFocus ? 'start' : false,
    onUpdate: ({ editor: e }) => {
      if (touched.current) onChange(e.isEmpty ? '' : e.getHTML());
    },
  });

  useEffect(() => { if (editor) onReady?.(editor); }, [editor, onReady]);

  // Le focus automatique de l'éditeur peut être repris par le bouton qui a ouvert la fenêtre.
  useEffect(() => {
    if (!editor || !autoFocus) return;
    const t = setTimeout(() => { editor.commands.setTextSelection(1); editor.view.focus(); }, 30);
    return () => clearTimeout(t);
  }, [editor, autoFocus]);

  return (
    <div
      className={compact ? 'editor editor-compact' : 'editor'}
      onKeyDownCapture={touch}
      onBeforeInputCapture={touch}
      onInputCapture={touch}
      onPasteCapture={touch}
      onDropCapture={touch}
      onCutCapture={touch}
      onMouseDownCapture={touch}
      onChangeCapture={touch}
    >
      {editor && <Toolbar editor={editor} />}
      <EditorContent editor={editor} className="editor-content" />
    </div>
  );
}

function Toolbar({ editor }: { editor: Editor }) {
  const { prompt, toast } = useFeedback();
  const fileInput = useRef<HTMLInputElement>(null);
  const s = useEditorState({
    editor,
    selector: ({ editor: e }) => ({
      bold: e.isActive('bold'), italic: e.isActive('italic'), underline: e.isActive('underline'), strike: e.isActive('strike'),
      bullet: e.isActive('bulletList'), ordered: e.isActive('orderedList'), quote: e.isActive('blockquote'), link: e.isActive('link'),
      h2: e.isActive('heading', { level: 2 }), h3: e.isActive('heading', { level: 3 }),
    }),
  });
  const chain = () => editor.chain().focus();

  const editLink = async () => {
    if (s.link) { chain().unsetLink().run(); return; }
    const url = await prompt({ title: t('Insérer un lien'), placeholder: 'https://…', confirmLabel: t('Insérer') });
    if (!url) return;
    const href = /^(https?:|mailto:)/i.test(url) ? url : `https://${url}`;
    if (editor.state.selection.empty) chain().insertContent({ type: 'text', text: url, marks: [{ type: 'link', attrs: { href } }] }).run();
    else chain().setLink({ href }).run();
  };

  return (
    <div className="toolbar" onMouseDown={(e) => e.preventDefault()}>
      <IconButton icon={Bold} label={t('Gras (Ctrl+B)')} size={16} active={s.bold} onClick={() => chain().toggleBold().run()} />
      <IconButton icon={Italic} label={t('Italique (Ctrl+I)')} size={16} active={s.italic} onClick={() => chain().toggleItalic().run()} />
      <IconButton icon={UnderlineIcon} label={t('Souligné (Ctrl+U)')} size={16} active={s.underline} onClick={() => chain().toggleUnderline().run()} />
      <IconButton icon={Strikethrough} label={t('Barré')} size={16} active={s.strike} onClick={() => chain().toggleStrike().run()} />
      <Menu
        trigger={(open) => <IconButton icon={Palette} label={t('Couleur du texte')} size={16} onClick={open} />}
        align="left"
        items={[{ label: t('Couleur par défaut'), onSelect: () => chain().unsetColor().run() }]}
        header={(
          <div className="color-grid">
            {TEXT_COLORS.map((c) => <button key={c} type="button" className="color-dot" style={{ background: c }} aria-label={c} onClick={() => chain().setColor(c).run()} />)}
          </div>
        )}
      />
      <span className="bar-sep" />
      <IconButton icon={Heading2} label={t('Titre')} size={16} active={s.h2} onClick={() => chain().toggleHeading({ level: 2 }).run()} />
      <IconButton icon={Heading3} label={t('Sous-titre')} size={16} active={s.h3} onClick={() => chain().toggleHeading({ level: 3 }).run()} />
      <IconButton icon={List} label={t('Liste à puces')} size={16} active={s.bullet} onClick={() => chain().toggleBulletList().run()} />
      <IconButton icon={ListOrdered} label={t('Liste numérotée')} size={16} active={s.ordered} onClick={() => chain().toggleOrderedList().run()} />
      <IconButton icon={Quote} label={t('Citation')} size={16} active={s.quote} onClick={() => chain().toggleBlockquote().run()} />
      <span className="bar-sep" />
      <IconButton icon={Link2} label={s.link ? t('Retirer le lien') : t('Lien')} size={16} active={s.link} onClick={editLink} />
      <IconButton icon={ImagePlus} label={t('Image dans le texte')} size={16} onClick={() => fileInput.current?.click()} />
      <input ref={fileInput} type="file" accept="image/*" hidden onChange={(e) => {
        const file = e.target.files?.[0];
        e.target.value = '';
        if (file) insertImage(editor, file).catch(() => toast(t('Image illisible'), { tone: 'error' }));
      }} />
      <Menu
        trigger={(open) => <IconButton icon={Smile} label={t('Émoji')} size={16} onClick={open} />}
        items={[]}
        header={(
          <div className="emoji-grid">
            {EMOJIS.map((e) => <button key={e} type="button" onClick={() => chain().insertContent(e).run()}>{e}</button>)}
          </div>
        )}
      />
      <IconButton icon={RemoveFormatting} label={t('Effacer la mise en forme')} size={16} onClick={() => chain().unsetAllMarks().clearNodes().run()} />
    </div>
  );
}
