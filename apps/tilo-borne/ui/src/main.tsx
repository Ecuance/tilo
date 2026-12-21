import {StrictMode} from 'react';
import {createRoot} from 'react-dom/client';

import './styles.css';
import {App} from './App';
import {clientNavigateur} from './api/client';

const racine = document.getElementById('racine');
if (racine) {
  createRoot(racine).render(
    <StrictMode>
      <App client={clientNavigateur()} />
    </StrictMode>,
  );
}
