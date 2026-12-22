import './styles.css';
import {createInertiaApp, type ResolvedComponent} from '@inertiajs/react';
import {createRoot} from 'react-dom/client';

// Site de vente en ligne : chaque page reçoit de Rust des textes prêts à afficher (ADR 0004).
void createInertiaApp({
  title: (titre) => titre,
  resolve: (nom) => {
    const pages = import.meta.glob<ResolvedComponent>('./pages/**/*.tsx');
    const page = pages[`./pages/${nom}.tsx`];
    if (!page) throw new Error(`Page inconnue : ${nom}`);
    return page();
  },
  setup({el, App, props}) {
    createRoot(el).render(<App {...props} />);
  },
  // Style de la barre dans styles.css : la CSP refuse tout style injecté.
  progress: {includeCSS: false, showSpinner: false},
});
