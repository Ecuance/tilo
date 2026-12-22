import {useEffect, useState} from 'react';
import {Button, Card, Heading, HStack, Text, TextInput, VStack} from '@astryxdesign/core';

import {Erreur} from '../composants/Erreur';
import {PaiementCarte} from './PaiementCarte';
import {analyserCentiemes, formaterCentimes} from '../format/montant';
import {useClient} from '../ipc/ClientContext';
import {
  libelleMoyen,
  MOYEN_AVOIR_UTILISE,
  moyensPaiement,
  versErreur,
  type ErreurIpc,
  type ReglementDto,
  type VueEvaluationReglements,
  type VueMoyen,
  type VuePanier,
  type VueSoldeAvoir,
  type VueTicket,
} from '../ipc/contrat';

/** Valeurs faciales proposées en raccourci (saisie, pas calcul). */
const BILLETS = [500, 1000, 2000, 5000];

interface Props {
  panier: VuePanier;
  moyens: VueMoyen[];
  onTicket: (ticket: VueTicket) => void;
  onRetour: () => void;
}

/**
 * Paiement multi-moyens. Le reste dû, le rendu et la validité sont calculés par Rust
 * (EVALUER_REGLEMENTS, même fonction que la validation) à chaque modification.
 */
export function Paiement({panier, moyens, onTicket, onRetour}: Props) {
  const client = useClient();
  const [reglements, setReglements] = useState<ReglementDto[]>([]);
  const [saisie, setSaisie] = useState('');
  const [evaluation, setEvaluation] = useState<VueEvaluationReglements | null>(null);
  const [erreur, setErreur] = useState<ErreurIpc | null>(null);
  const especes = moyens.find((m) => m.rendu_autorise)?.code;
  // TPE intégré : la carte passe par le terminal (F-PAI-04), pas par une saisie manuelle.
  const [tpeIntegre, setTpeIntegre] = useState(false);
  const boutons = moyensPaiement(moyens).filter((m) => !(tpeIntegre && m.code === 'CB'));
  const bonsAcceptes = moyens.some((m) => m.code === MOYEN_AVOIR_UTILISE);
  const [numeroBon, setNumeroBon] = useState('');
  const [soldeBon, setSoldeBon] = useState<VueSoldeAvoir | null>(null);

  useEffect(() => {
    let actif = true;
    client
      .evaluerReglements(reglements)
      .then((e) => actif && setEvaluation(e))
      .catch((e: unknown) => actif && setErreur(versErreur(e)));
    return () => {
      actif = false;
    };
  }, [client, reglements]);

  const montantSaisi = analyserCentiemes(saisie);
  const ajouter = (moyen: string, montant: number, ref_externe: string | null = null) => {
    setReglements((rs) => [...rs, {moyen, montant, ref_externe}]);
    setSaisie('');
  };

  // Bon d'avoir : solde déduit par Rust des enregistrements scellés, contrôlé à la validation.
  const consulterBon = async () => {
    setErreur(null);
    setSoldeBon(null);
    try {
      setSoldeBon(await client.soldeAvoir(numeroBon.trim()));
    } catch (e) {
      setErreur(versErreur(e));
    }
  };

  const valider = async () => {
    setErreur(null);
    try {
      onTicket(await client.valider(reglements, panier.commande));
    } catch (e) {
      setErreur(versErreur(e));
    }
  };

  return (
    <VStack gap={4} maxWidth={900}>
      <Heading level={1}>Paiement</Heading>
      <Card padding={4}>
        <HStack justify="between" align="center">
          <Text>Total à payer</Text>
          <span className="total-principal">{formaterCentimes(panier.totaux.ttc)}</span>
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
            {boutons.map((m) => (
              <Button
                key={m.code}
                label={m.libelle}
                className="tactile"
                variant="secondary"
                isDisabled={
                  saisie === '' ? !evaluation || evaluation.reste_du === 0 : montantSaisi === null || montantSaisi === 0
                }
                onClick={() => {
                  // Vide = « montant exact » : le reste dû renvoyé par Rust, repris tel quel.
                  const montant = saisie === '' ? evaluation?.reste_du : montantSaisi;
                  if (montant) ajouter(m.code, montant);
                }}
              />
            ))}
          </div>
          {bonsAcceptes && (
            <HStack gap={2} align="end">
              <TextInput label="N° du bon d'avoir (ticket de retour)" value={numeroBon} onChange={setNumeroBon} />
              <Button label="Solde du bon" variant="secondary" isDisabled={numeroBon.trim() === ''} clickAction={consulterBon} />
              <Button
                label="Payer avec le bon"
                variant="secondary"
                isDisabled={
                  numeroBon.trim() === '' ||
                  (saisie === '' ? !evaluation || evaluation.reste_du === 0 : montantSaisi === null || montantSaisi === 0)
                }
                onClick={() => {
                  const montant = saisie === '' ? evaluation?.reste_du : montantSaisi;
                  if (montant) ajouter(MOYEN_AVOIR_UTILISE, montant, numeroBon.trim());
                }}
              />
            </HStack>
          )}
          {soldeBon && (
            <Text role="status">
              Bon {soldeBon.numero} : émis {formaterCentimes(soldeBon.emis)}, utilisé {formaterCentimes(soldeBon.utilise)}, solde{' '}
              {formaterCentimes(soldeBon.solde)}
            </Text>
          )}
          {especes && (
            <div className="liste-boutons" role="group" aria-label="Billets reçus en espèces">
              {BILLETS.map((b) => (
                <Button
                  key={b}
                  label={`Espèces ${formaterCentimes(b)}`}
                  className="tactile"
                  variant="ghost"
                  onClick={() => ajouter(especes, b)}
                />
              ))}
            </div>
          )}
        </VStack>
      </Card>

      <PaiementCarte
        montant={saisie === '' ? (evaluation?.reste_du ?? null) : montantSaisi}
        onAccepte={(r) => ajouter(r.moyen, r.montant, r.ref_externe)}
        onIntegre={setTpeIntegre}
      />

      <Card padding={4}>
        <VStack gap={2}>
          <Heading level={2}>Règlements</Heading>
          {reglements.length === 0 && <Text color="secondary">Aucun règlement saisi.</Text>}
          {reglements.map((r, i) => (
            <HStack key={i} justify="between" align="center">
              <Text>
                {libelleMoyen(moyens, r.moyen)}
                {r.ref_externe ? ` (${r.ref_externe})` : ''} : {formaterCentimes(r.montant)}
              </Text>
              <Button
                label="Supprimer"
                size="sm"
                variant="ghost"
                aria-label={`Supprimer le règlement ${libelleMoyen(moyens, r.moyen)}`}
                onClick={() => setReglements((rs) => rs.filter((_, j) => j !== i))}
              />
            </HStack>
          ))}
          {evaluation && (
            <VStack gap={1}>
              <Text>Réglé : {formaterCentimes(evaluation.regle)}</Text>
              <Text weight="bold">Reste dû : {formaterCentimes(evaluation.reste_du)}</Text>
              <Text weight="bold">Rendu : {formaterCentimes(evaluation.rendu)}</Text>
              {evaluation.message && reglements.length > 0 && <Text color="secondary">{evaluation.message}</Text>}
            </VStack>
          )}
        </VStack>
      </Card>

      <Erreur erreur={erreur} onFermer={() => setErreur(null)} />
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
