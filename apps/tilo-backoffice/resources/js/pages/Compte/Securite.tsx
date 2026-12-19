import {useState} from 'react';
import {router} from '@inertiajs/react';
import {Badge, Banner, Button, Card, Heading, HStack, Text, TextInput, VStack} from '@astryxdesign/core';

import {Gabarit} from '../../composants/Gabarit';
import {authentifier, inscrire, webauthnDisponible} from '../../webauthn';

interface Cle {
  id: number;
  nom: string;
  enrolee: string;
  utilisee: string;
  uv: boolean;
  algorithme: string;
}

interface Props {
  cles: Cle[];
  verifie: boolean;
  options: Record<string, unknown> | null;
  codes_restants: number;
  codes: string[] | null;
  politique: string;
}

/** Sécurité du compte (D-REF-06) : clés ES384 (préférées) ou ES256 (tolérées), codes de secours, vérification de la session. */
export default function Securite({cles, verifie, options, codes_restants, codes, politique}: Props) {
  const [nom, setNom] = useState('');
  const [erreur, setErreur] = useState<string | null>(null);
  const disponible = webauthnDisponible();

  async function enroler() {
    if (!options) return;
    setErreur(null);
    try {
      const reponse = await inscrire(options);
      router.post('/compte/securite/cles', {nom: nom || 'Clé de sécurité', reponse}, {onError: (e) => setErreur(e.reponse ?? e.nom ?? 'Refus.')});
    } catch (e) {
      setErreur(e instanceof Error ? e.message : 'Enrôlement impossible.');
    }
  }

  async function verifier() {
    setErreur(null);
    try {
      const r = await fetch('/compte/securite/verification', {headers: {Accept: 'application/json'}, credentials: 'same-origin'});
      const opts = (await r.json()) as Record<string, unknown>;
      const reponse = await authentifier(opts);
      router.post('/compte/securite/verification', {reponse}, {onError: (e) => setErreur(e.reponse ?? 'Refus.')});
    } catch (e) {
      setErreur(e instanceof Error ? e.message : 'Vérification impossible.');
    }
  }

  return (
    <Gabarit titre="Sécurité du compte">
      <Heading level={1}>Sécurité du compte</Heading>
      <Banner
        status={verifie ? 'success' : 'info'}
        title={verifie ? 'Second facteur vérifié pour cette session' : 'Second facteur non vérifié'}
        description={
          politique === 'AUCUN'
            ? 'Politique AUCUN : second facteur non exigé (développement seulement).'
            : 'Les écritures fiscales (import, édition, publication, validation) exigent une clé de sécurité vérifiée.'
        }
      />
      {erreur && <Banner status="error" title={erreur} />}
      {!disponible && <Banner status="warning" title="Ce navigateur ne gère pas WebAuthn en JSON (niveau 3)." />}
      {codes && codes.length > 0 && (
        <Card padding={4}>
          <VStack gap={2}>
            <Heading level={2}>Codes de secours</Heading>
            <Text>Notez-les maintenant : ils ne seront plus affichés. Chaque code ne sert qu'une fois.</Text>
            <ul aria-label="Codes de secours" className="codes">
              {codes.map((c) => (
                <li key={c} className="empreinte">
                  {c}
                </li>
              ))}
            </ul>
          </VStack>
        </Card>
      )}
      <Card padding={4}>
        <VStack gap={3}>
          <Heading level={2}>Clés enrôlées</Heading>
          {cles.length === 0 ? (
            <Text>
              Aucune clé : enrôlez une clé de sécurité ES384 (ECDSA P-384, préférée) ou un authentificateur intégré ES256 (Windows Hello, Touch ID,
              Android), toléré pour l'ouverture de session seulement.
            </Text>
          ) : (
            <ul aria-label="Clés enrôlées">
              {cles.map((c) => (
                <li key={c.id}>
                  {c.nom} — enrôlée le {c.enrolee}, dernière utilisation {c.utilisee} <Badge label={c.algorithme} /> {c.uv && <Badge label="UV" />}
                </li>
              ))}
            </ul>
          )}
          <Text>{codes_restants} code(s) de secours utilisable(s).</Text>
          {cles.length > 0 && !verifie && (
            <Button label="Vérifier ma clé pour cette session" variant="primary" onClick={() => void verifier()} isDisabled={!disponible} />
          )}
        </VStack>
      </Card>
      {options && (
        <Card padding={4}>
          <VStack gap={3}>
            <Heading level={2}>Enrôler une clé</Heading>
            <TextInput label="Nom de la clé" value={nom} onChange={setNom} />
            <HStack gap={2}>
              <Button label="Enrôler" variant="primary" onClick={() => void enroler()} isDisabled={!disponible} />
              {cles.length > 0 && (
                <Button label="Régénérer les codes de secours" variant="secondary" onClick={() => router.post('/compte/securite/codes')} />
              )}
            </HStack>
          </VStack>
        </Card>
      )}
    </Gabarit>
  );
}
