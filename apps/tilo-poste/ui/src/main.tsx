import {StrictMode} from 'react';
import {createRoot} from 'react-dom/client';

import './styles.css';
import {App} from './App';

const racine = document.getElementById('racine');
if (racine) {
  createRoot(racine).render(
    <StrictMode>
      <App />
    </StrictMode>,
  );
}
