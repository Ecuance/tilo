import {useCallback, useEffect, useState} from 'react';
import {Button, Card, Heading, HStack, Text, TextInput, VStack} from '@astryxdesign/core';

import {AccordResponsable} from '../composants/AccordResponsable';
import {Erreur} from '../composants/Erreur';
import {formaterCentimes} from '../format/montant';
import {useClient} from '../ipc/ClientContext';
import {versErreur, type AutorisationDto, type ErreurIpc, type ReglementDto, type VuePaiementCarte, type VueTpe} from '../ipc/contrat';

interface Props {
  /** Montant à présenter au TPE (centimes), fourni par Rust (reste dû) ou saisi. */
  montant: number | null;
  /**
   * Règlement CB accepté, à ajouter tel quel (référence d'autorisation et de tentative). Absent :
   * l'écran appelant présente lui-même les montants, seule la reprise est proposée ici.
   */
  onAccepte?: (reglement: ReglementDto) => void;
  /** Informe l'écran de paiement que le TPE est intégré (saisie manuelle CB masquée). */
  onIntegre?: (integre: boolean) => void;
}

/**
 * Paiement par carte au TPE intégré (F-PAI-04) : attente du TPE, refus, reprise après
 * coupure. Toute la logique (tentatives scellées, reprise, contrôles) est en Rust ; l'écran
 * n'affiche que les vues renvoyées par la requête TPE et transmet des intentions.
 */
export function PaiementCarte({montant, onAccepte, onIntegre}: Props) {
  const client = useClient();
  const [vue, setVue] = useState<VueTpe | null>(null);
  const [attente, setAttente] = useState(false);
  const [resultat, setResultat] = useState<VuePaiementCarte | null>(null);
  const [motif, setMotif] = useState('');
  const [erreur, setErreur] = useState<ErreurIpc | null>(null);
  const [aClore, setAClore] = useState<string | null>(null);

  const appliquer = useCallback(
    (v: VueTpe) => {
      setVue(v);
      onIntegre?.(v.terminal.integre);
    },
    [onIntegre],
  );

  useEffect(() => {
    let actif = true;
    client
      .tpe({action: 'ETAT'})
      .then((v) => actif && appliquer(v))
      .catch(() => actif && setVue(null)); // sans TPE intégré : rien à afficher
    return () => {
      actif = false;
    };
  }, [client, appliquer]);

  // Sans TPE intégré, seules les tentatives déjà scellées restent à traiter (clôture du jour).
  const integre = vue?.terminal.integre ?? false;
  if (!vue || (!integre && vue.tentatives.length === 0)) return null;

  const forcer = async (transaction_id: string, responsable: AutorisationDto | null) => {
    const v = await client.tpe({action: 'FORCER_INCONNUE', transaction_id, motif, responsable});
    appliquer(v);
    setResultat(v.paiement);
    setMotif('');
    setAClore(null);
  };

  const clore = async (transaction_id: string) => {
    setErreur(null);
    try {
      await forcer(transaction_id, null);
    } catch (e) {
      const err = versErreur(e);
      if (err.code === 'HABILITATION') setAClore(transaction_id);
      else setErreur(err);
    }
  };

  const agir = async (action: Parameters<typeof client.tpe>[0]) => {
    setErreur(null);
    setAttente(action.action === 'PAYER' || action.action === 'RECONCILIER');
    try {
      const v = await client.tpe(action);
      appliquer(v);
      const r = v.paiement ?? v.reconciliations.find((x) => x.statut === 'ACCEPTE') ?? v.reconciliations[0] ?? null;
      setResultat(r);
      if (r?.statut === 'ACCEPTE' && r.reference_reglement && action.action === 'PAYER') {
        onAccepte?.({moyen: r.moyen, montant: r.montant, ref_externe: r.reference_reglement});
      }
    } catch (e) {
      setErreur(versErreur(e));
      // Une tentative a pu être scellée avant l'erreur : la reprise doit être proposée.
      await client.tpe({action: 'ETAT'}).then(appliquer, () => undefined);
    } finally {
      setAttente(false);
    }
  };

  const enSuspens = vue.tentatives.filter((t) => t.phase === 'INITIEE');
  const disponibles = vue.tentatives.filter((t) => t.phase === 'ACCEPTEE');

  return (
    <Card padding={4}>
      <VStack gap={3}>
        <HStack justify="between" align="center">
          <Heading level={2}>{integre ? `Carte bancaire (TPE ${vue.terminal.code ?? ''})` : 'Paiements par carte à régulariser'}</Heading>
          {vue.terminal.mode_test && <Text color="secondary">TPE de test : aucun débit réel</Text>}
        </HStack>
        {attente ? (
          <Text role="status" weight="bold">
            Attente du TPE : présentez ou insérez la carte sur le terminal…
          </Text>
        ) : (
          integre && onAccepte && <Button
            label={montant ? `Payer ${formaterCentimes(montant)} par carte` : 'Payer par carte'}
            className="tactile"
            variant="primary"
            isDisabled={!montant || enSuspens.length > 0}
            clickAction={() => (montant ? agir({action: 'PAYER', montant, moyen: null, remboursement: false}) : undefined)}
          />
        )}
        {resultat && (
          <VStack gap={1} role="status" aria-label="Résultat du paiement par carte">
            <Text weight="bold">{resultat.message}</Text>
            {resultat.ticket_cb.length > 0 && <pre className="ticket-cb">{resultat.ticket_cb.join('\n')}</pre>}
          </VStack>
        )}
        {enSuspens.length > 0 && (
          <VStack gap={2} aria-label="Paiements à reprendre">
            <Text weight="bold">
              {integre
                ? "Paiement interrompu : issue inconnue. Ne représentez pas la carte, reprenez d'abord (interrogation du TPE)."
                : "Paiement interrompu : issue inconnue. Vérifiez le journal du TPE, puis inscrivez le motif et l'accord d'un responsable."}
            </Text>
            {integre && (
              <Button label="Reprendre (interroger le TPE)" variant="primary" clickAction={() => agir({action: 'RECONCILIER'})} />
            )}
            <HStack gap={2} align="end">
              <TextInput label="Motif si le TPE reste muet" value={motif} onChange={setMotif} />
              {enSuspens.map((t) => (
                <Button
                  key={t.transaction_id}
                  label={`Clore ${t.tentative} en issue inconnue`}
                  variant="secondary"
                  isDisabled={motif.trim() === ''}
                  clickAction={() => clore(t.transaction_id)}
                />
              ))}
            </HStack>
          </VStack>
        )}
        {disponibles.length > 0 && (
          <VStack gap={2} aria-label="Paiements acceptés non utilisés">
            {disponibles.map((t) => (
              <HStack key={t.transaction_id} justify="between" align="center">
                <Text>
                  {t.tentative} : {formaterCentimes(t.montant)} accepté (autorisation {t.autorisation})
                </Text>
                <HStack gap={2}>
                  {onAccepte && t.sens === 'DEBIT' && t.reference_reglement && (
                    <Button
                      label="Utiliser"
                      size="sm"
                      variant="secondary"
                      onClick={() => onAccepte({moyen: t.moyen, montant: t.montant, ref_externe: t.reference_reglement})}
                    />
                  )}
                  {integre && (
                    <Button
                      label="Annuler au TPE"
                      size="sm"
                      variant="ghost"
                      clickAction={() => agir({action: 'ANNULER', transaction_id: t.transaction_id})}
                    />
                  )}
                </HStack>
              </HStack>
            ))}
          </VStack>
        )}
        <Erreur erreur={erreur} onFermer={() => setErreur(null)} />
        {aClore && (
          <AccordResponsable
            titre="Clore un paiement d'issue inconnue"
            description="Le client a peut-être été débité : contrôlez le relevé du TPE. Après accord, la vente pourra être encaissée par un autre moyen ; l'accord est inscrit au journal (RECONCILIATION_PAIEMENT)."
            libelleAction="Clore la tentative"
            onFermer={() => setAClore(null)}
            onAccord={(a) => forcer(aClore, a)}
          />
        )}
      </VStack>
    </Card>
  );
}
