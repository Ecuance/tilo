import {useState} from 'react';
import {Badge, Banner, Button, Card, Heading, HStack, Text, TextInput, VStack} from '@astryxdesign/core';

import {BoutonConfirme} from '../../composants/BoutonConfirme';
import {useEnvoi} from '../../composants/envoi';
import {useVerification} from '../../composants/SecondFacteur';
import {Gabarit} from '../../composants/Gabarit';
import {instantFr} from '../../dates';
import {inscrire, webauthnDisponible} from '../../webauthn';

interface Cle {
  id: number;
  nom: string;
  enrolee: string;
  utilisee: string;
  uv: boolean;
  algorithme: string;
  /** Date de retrait ; null : en service. */
  retiree: string | null;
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
  const [refus, setErreur] = useState<string | null>(null);
  const {enCours, erreur: refusServeur, envoyer} = useEnvoi();
  const verification = useVerification();
  const erreur = refus ?? refusServeur ?? verification.erreur;
  const enService = cles.filter((c) => c.retiree === null);
  const retirees = cles.filter((c) => c.retiree !== null);
  const disponible = webauthnDisponible();

  async function enroler() {
    if (!options) return;
    setErreur(null);
    try {
      const reponse = await inscrire(options);
      envoyer('/compte/securite/cles', {nom: nom || 'Clé de sécurité', reponse}, () => setNom(''));
    } catch (e) {
      setErreur(e instanceof Error ? e.message : 'Enrôlement impossible.');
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
          {enService.length === 0 ? (
            <Text>
              Aucune clé : enrôlez une clé de sécurité ES384 (ECDSA P-384, préférée) ou un authentificateur intégré ES256 (Windows Hello, Touch ID,
              Android), toléré pour l'ouverture de session seulement.
            </Text>
          ) : (
            <ul aria-label="Clés enrôlées">
              {enService.map((c) => (
                <li key={c.id}>
                  {c.nom} — enrôlée le {instantFr(c.enrolee)}, dernière utilisation le {instantFr(c.utilisee)} <Badge label={c.algorithme} /> {c.uv && <Badge label="UV" />}
                  {verifie && enService.length > 1 && (
                    <BoutonConfirme
                      label={`Retirer ${c.nom}`}
                      question="La clé n’ouvrira plus rien et ne pourra plus être enrôlée. Sa trace est conservée."
                      confirmer={`Confirmer le retrait de ${c.nom}`}
                      variant="secondary"
                      enCours={enCours}
                      onConfirme={() => envoyer(`/compte/securite/cles/${c.id}/retrait`, {})}
                    />
                  )}
                </li>
              ))}
            </ul>
          )}
          {verifie && enService.length === 1 && (
            <Text>Dernière clé en service : pour la retirer, enrôlez d’abord sa remplaçante.</Text>
          )}
          {retirees.length > 0 && (
            <ul aria-label="Clés retirées">
              {retirees.map((c) => (
                <li key={c.id}>
                  {c.nom} — retirée le {instantFr(c.retiree ?? '')}
                </li>
              ))}
            </ul>
          )}
          <Text>{codes_restants} code(s) de secours utilisable(s).</Text>
          {enService.length > 0 && !verifie && (
            <Button label="Vérifier ma clé pour cette session" variant="primary" onClick={() => void verification.verifier()} isLoading={verification.enCours} isDisabled={!disponible} />
          )}
        </VStack>
      </Card>
      {options && (
        <Card padding={4}>
          <VStack gap={3}>
            <Heading level={2}>Enrôler une clé</Heading>
            <TextInput label="Nom de la clé" value={nom} onChange={setNom} />
            <HStack gap={2} wrap="wrap">
              <Button label="Enrôler" variant="primary" onClick={() => void enroler()} isLoading={enCours} isDisabled={!disponible} />
              {enService.length > 0 && (
                <BoutonConfirme
                  label="Régénérer les codes de secours"
                  question="Les codes déjà notés ne marcheront plus."
                  confirmer="Générer de nouveaux codes"
                  variant="secondary"
                  enCours={enCours}
                  onConfirme={() => envoyer('/compte/securite/codes', {})}
                />
              )}
            </HStack>
          </VStack>
        </Card>
      )}
    </Gabarit>
  );
}
