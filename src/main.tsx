import { createRoot } from 'react-dom/client';
import './styles/studio.css';
import './styles/app.css';
import App from './app/App';
import { initAccount } from './shared/account';
import { initSettings } from './shared/settings';
import { lockChrome } from './shared/lockChrome';

initSettings();
initAccount();
lockChrome();

createRoot(document.getElementById('root')!).render(<App />);
