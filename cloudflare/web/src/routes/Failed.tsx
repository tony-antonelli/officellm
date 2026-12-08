import { t } from '../i18n';

export function Failed() {
  return (
    <div className="grid h-full place-items-center text-center">
      <div>
        <p className="text-sm text-muted">{t.error}</p>
        <button onClick={() => window.location.reload()} className="mt-4 rounded-md border border-line px-3 py-1.5 text-sm hover:bg-sunken">{t.retry}</button>
      </div>
    </div>
  );
}
