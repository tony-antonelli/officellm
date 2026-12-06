import { t } from '../i18n';

export function Gone() {
  return (
    <div className="mx-auto flex h-full max-w-md flex-col items-center justify-center px-6 text-center">
      <img src="/s/icon.png" width={44} height={44} alt="" className="rounded-xl" />
      <h1 className="mt-5 text-lg font-semibold">{t.goneTitle}</h1>
      <p className="mt-2 text-sm text-muted">{t.goneBody}</p>
      <a href="https://officellm.vn" className="mt-6 rounded-lg bg-ink px-4 py-2 text-sm font-semibold text-white hover:bg-ink-2">{t.home}</a>
    </div>
  );
}
