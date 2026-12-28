import { createRoot } from 'react-dom/client';
import { App } from './App';
import './styles.css';

// No StrictMode: development double effects would start and stop the camera twice.
const rootElement = document.getElementById('root');
if (!rootElement) throw new Error('Missing #root element');

createRoot(rootElement).render(<App />);

if ('serviceWorker' in navigator) {
  window.addEventListener('load', () => {
    void navigator.serviceWorker.register('/sw.js').catch(() => undefined);
  });
}
