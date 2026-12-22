import { createRoot } from 'react-dom/client';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { initAll } from '@amplitude/unified';
import './styles/studio.css';
import './styles/app.css';
import App from './app/App';
import Audience from './features/slides/Audience';
import { AUDIENCE } from './features/slides/audienceLink';
import { initAccount } from './shared/account';
import { initSettings } from './shared/settings';
import { lockChrome } from './shared/lockChrome';
import { reportErrors } from './shared/errorReport';

function startApp() {
  const amplitudeKey = import.meta.env.VITE_AMPLITUDE_API_KEY;
  if (!amplitudeKey) {
    console.error('[amplitude] VITE_AMPLITUDE_API_KEY is not set — no events will be sent');
  } else {
    initAll(amplitudeKey, {
      serverZone: 'US',
      analytics: { autocapture: true, identityStorage: 'localStorage' },
      sessionReplay: { sampleRate: 1 },
    });
  }

  reportErrors();
  initSettings();
  initAccount();
  lockChrome();

  createRoot(document.getElementById('root')!).render(<App />);
}

function startAudience() {
  document.getElementById('splash')?.remove();
  lockChrome();
  createRoot(document.getElementById('root')!).render(<Audience />);
}

if ('__TAURI_INTERNALS__' in window && getCurrentWindow().label === AUDIENCE) startAudience();
else startApp();
