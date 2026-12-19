import './styles.css';
import {createInertiaApp, type ResolvedComponent} from '@inertiajs/react';
import {createRoot} from 'react-dom/client';

// Back-office Tilo : chaque page reçoit des modèles d'affichage calculés par Rust (ADR 0004).
void createInertiaApp({
  title: (titre) => (titre ? `${titre} — Tilo back-office` : 'Tilo back-office'),
  resolve: (nom) => {
    const pages = import.meta.glob<ResolvedComponent>('./pages/**/*.tsx');
    const page = pages[`./pages/${nom}.tsx`];
    if (!page) throw new Error(`Page inconnue : ${nom}`);
    return page();
  },
  setup({el, App, props}) {
    createRoot(el).render(<App {...props} />);
  },
  progress: {color: '#1f4e8c'},
});
