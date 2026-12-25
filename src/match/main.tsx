import { createRoot } from 'react-dom/client';
import { MatchApp } from './app';
import './match.css';

const rootEl = document.getElementById('root');
if (rootEl) createRoot(rootEl).render(<MatchApp />);
