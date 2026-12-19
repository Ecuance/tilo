import {useEffect, useState} from 'react';
import {Button, Card, Heading, HStack, Text, TextInput, VStack} from '@astryxdesign/core';

import {Erreur} from '../composants/Erreur';
import {analyserCentiemes, formaterCentimes} from '../format/montant';
import {useClient} from '../ipc/ClientContext';
import {
  LIBELLES_MOYENS,
  MOYENS,
  messageErreur,
  type DemandeReglement,
  type EvaluationReglementsVue,
  type PanierVue,
  type TicketVue,
} from '../ipc/contrat';

/** Valeurs faciales proposées en raccourci (saisie, pas calcul). */
const BILLETS = [500, 1000, 2000, 5000];

interface Props {
  panier: PanierVue;
  onTicket: (ticket: TicketVue) => void;
  onRetour: () => void;
}

/**
 * Paiement multi-moyens. Le reste dû, le rendu et la validité sont calculés par Rust
 * (commande evaluer_reglements) à chaque modification.
 */
export function Paiement({panier, onTicket, onRetour}: Props) {
  const client = useClient();
  const [reglements, setReglements] = useState<DemandeReglement[]>([]);
  const [saisie, setSaisie] = useState('');
  const [evaluation, setEvaluation] = useState<EvaluationReglementsVue | null>(null);
  const [erreur, setErreur] = useState<string | null>(null);

  useEffect(() => {
    let actif = true;
    client
      .evaluerReglements(reglements)
      .then((e) => actif && setEvaluation(e))
      .catch((e: unknown) => actif && setErreur(messageErreur(e)));
    return () => {
      actif = false;
    };
  }, [client, reglements]);

  const montantSaisi = analyserCentiemes(saisie);
  const ajouter = (r: DemandeReglement) => {
    setReglements((rs) => [...rs, r]);
    setSaisie('');
  };

  const valider = async () => {
    setErreur(null);
    try {
      onTicket(await client.validerVente(reglements));
    } catch (e) {
      setErreur(messageErreur(e));
    }
  };

  return (
    <VStack gap={4} maxWidth={900}>
      <Heading level={1}>Paiement</Heading>
      <Card padding={4}>
        <HStack justify="between" align="center">
          <Text>Total à payer</Text>
          <span className="total-principal">{formaterCentimes(panier.totalTtcCentimes)}</span>
        </HStack>
      </Card>

      <Card padding={4}>
        <VStack gap={3}>
          <TextInput
            label="Montant remis (€) - vide : montant exact"
            inputMode="decimal"
            value={saisie}
            onChange={setSaisie}
            status={saisie !== '' && montantSaisi === null ? {type: 'error', message: 'Montant invalide'} : undefined}
          />
          <div className="liste-boutons" role="group" aria-label="Moyens de paiement">
            {MOYENS.map((m) => (
              <Button
                key={m}
                label={LIBELLES_MOYENS[m]}
                className="tactile"
                variant="secondary"
                isDisabled={
                  saisie === ''
                    ? !evaluation || evaluation.resteDuCentimes === 0
                    : montantSaisi === null || montantSaisi === 0
                }
                onClick={() => {
                  // Vide = « montant exact » : le reste dû renvoyé par Rust, repris tel quel.
                  const montant = saisie === '' ? evaluation?.resteDuCentimes : montantSaisi;
                  if (montant) ajouter({moyen: m, montantCentimes: montant});
                }}
              />
            ))}
          </div>
          <div className="liste-boutons" role="group" aria-label="Billets reçus en espèces">
            {BILLETS.map((b) => (
              <Button
                key={b}
                label={`Espèces ${formaterCentimes(b)}`}
                className="tactile"
                variant="ghost"
                onClick={() => ajouter({moyen: 'especes', montantCentimes: b})}
              />
            ))}
          </div>
        </VStack>
      </Card>

      <Card padding={4}>
        <VStack gap={2}>
          <Heading level={2}>Règlements</Heading>
          {reglements.length === 0 && <Text color="secondary">Aucun règlement saisi.</Text>}
          {reglements.map((r, i) => (
            <HStack key={i} justify="between" align="center">
              <Text>
                {LIBELLES_MOYENS[r.moyen]} : {formaterCentimes(r.montantCentimes)}
              </Text>
              <Button
                label="Supprimer"
                size="sm"
                variant="ghost"
                aria-label={`Supprimer le règlement ${LIBELLES_MOYENS[r.moyen]}`}
                onClick={() => setReglements((rs) => rs.filter((_, j) => j !== i))}
              />
            </HStack>
          ))}
          {evaluation && (
            <VStack gap={1}>
              <Text>Réglé : {formaterCentimes(evaluation.totalRegleCentimes)}</Text>
              <Text weight="bold">Reste dû : {formaterCentimes(evaluation.resteDuCentimes)}</Text>
              <Text weight="bold">Rendu : {formaterCentimes(evaluation.renduCentimes)}</Text>
              {evaluation.message && reglements.length > 0 && (
                <Text color="secondary">{evaluation.message}</Text>
              )}
            </VStack>
          )}
        </VStack>
      </Card>

      <Erreur message={erreur} onFermer={() => setErreur(null)} />
      <HStack gap={2}>
        <Button label="Retour au panier" className="tactile" variant="secondary" onClick={onRetour} />
        <Button
          label="Valider la vente"
          className="tactile"
          variant="primary"
          size="lg"
          isDisabled={!evaluation?.validable}
          clickAction={valider}
        />
      </HStack>
    </VStack>
  );
}
