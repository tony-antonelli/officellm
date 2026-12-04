import { useState } from 'react';
import { useT } from '../i18n';
import { IEdit } from './Icons';

export default function EditableText({ value, placeholder, onSave, multiline }: {
  value: string; placeholder: string; onSave: (v: string) => void; multiline?: boolean;
}) {
  const t = useT();
  const [editing, setEditing] = useState(false);
  const [v, setV] = useState(value);
  if (!editing) {
    return (
      <div className={`editable ${value ? '' : 'placeholder'}`} onClick={() => { setV(value); setEditing(true); }} title={t.common.clickToEdit}>
        {value || placeholder} <IEdit size={12} />
      </div>
    );
  }
  const done = () => { setEditing(false); if (v.trim() !== value) onSave(v.trim()); };
  return multiline
    ? <textarea className="edit-input" autoFocus rows={2} value={v} onChange={(e) => setV(e.target.value)} onBlur={done}
        onKeyDown={(e) => { if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); done(); } if (e.key === 'Escape') setEditing(false); }} />
    : <input className="edit-input" autoFocus value={v} onChange={(e) => setV(e.target.value)} onBlur={done}
        onKeyDown={(e) => { if (e.key === 'Enter') done(); if (e.key === 'Escape') setEditing(false); }} />;
}
