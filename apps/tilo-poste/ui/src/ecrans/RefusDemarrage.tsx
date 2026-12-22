import {useState} from 'react';
import {Banner, Button, Card, Heading, Text, VStack} from '@astryxdesign/core';

import {AccordResponsable} from '../composants/AccordResponsable';
import {useClient} from '../ipc/ClientContext';
import {estErreurIpc, titreErreur, type ErreurIpc, type VueDemarrage, type VueSourceFigee} from '../ipc/contrat';
import {SourcesFigees} from './SourcesFigees';

type Levee = 'heure' | 'restauration' | 'sans_plancher' | 'successeur' | null;

/**
 * Refus de démarrer (base fiscale altérée, configuration ou clés illisibles, horloge reculée) :
 * le poste reste bloqué et aucun contournement n'est proposé (LEG-INALT-01, INA § 3.13). Deux
 * levées de blocage contrôlées, sur accord d'un responsable vérifié par Rust :
 * - horloge reculée : le responsable confirme l'heure actuelle (JET HEURE_CORRIGEE, aucune date
 *   réécrite, TECH-HORO-01) ;
 * - base altérée ou illisible : restauration de la dernière sauvegarde vérifiée, refusée si elle
 *   ferait reculer un compteur (JET RESTAURATION, F-ADM-04) ; si le dernier numéro transmis au
 *   serveur est inconnu, Rust refuse et un second accord explicite est demandé (TECH-NUM-01) ;
 * - source figée après une restauration, ou base perdue sans sauvegarde : ouverture d'une source
 *   successeur (ADR 0002). Aucun numéro n'est réutilisé et l'ancienne source reste consultable.
 *   Poste relié au serveur : ce qu'il n'a pas reçu est d'abord transmis, puis l'administration
 *   enrôle le successeur, dont le dossier est déposé sur la machine.
 */
export function RefusDemarrage({
  refus,
  repertoire,
  sauvegardeDisponible = null,
  sourcesFigees = [],
  successeurLocal = false,
  synchronise = false,
  onRedemarre,
}: {
  refus: ErreurIpc;
  repertoire: string;
  sauvegardeDisponible?: string | null;
  sourcesFigees?: VueSourceFigee[];
  successeurLocal?: boolean;
  synchronise?: boolean;
  onRedemarre?: (d: VueDemarrage) => void;
}) {
  const client = useClient();
  const [levee, setLevee] = useState<Levee>(null);
  const [envoi, setEnvoi] = useState<{enCours: boolean; erreur: string | null}>({enCours: false, erreur: null});
  const altere = refus.code === 'BASE_ALTEREE' || refus.code === 'STOCKAGE';
  // INV-INALT-09, TECH-HORO-01 : aucune écriture antérieure au dernier enregistrement fiscal.
  const figee = refus.code === 'SOURCE_FIGEE';
  const horlogeReculee = refus.code === 'HORLOGE_RECULEE';
  const restaurable = altere && sauvegardeDisponible !== null;

  const aTransmettre = figee && synchronise ? (sourcesFigees[0]?.non_transmis ?? 0) : 0;

  const transmettre = async () => {
    setEnvoi({enCours: true, erreur: null});
    try {
      await client.relancerSynchronisation();
      onRedemarre?.(await client.demarrage());
      setEnvoi({enCours: false, erreur: null});
    } catch (e) {
      setEnvoi({enCours: false, erreur: estErreurIpc(e) ? e.message : String(e)});
    }
  };

  const lever = async (f: () => Promise<VueDemarrage>) => {
    const d = await f();
    setLevee(null);
    onRedemarre?.(d);
  };

  return (
    <VStack align="center" padding={6}>
      <Card padding={6} maxWidth={720}>
        <VStack gap={4}>
          <Heading level={1}>Démarrage refusé</Heading>
          <Banner status="error" title={titreErreur(refus.code)} description={refus.message} />
          {altere ? (
            <Text>
              Les données fiscales de ce poste ont été modifiées en dehors de Tilo : leur intégrité
              (chaînage SHA-512 et signatures) n'est plus vérifiée. Le poste refuse de fonctionner.
              Ne supprimez ni ne déplacez aucun fichier : la base actuelle est conservée pour le
              contrôle, même après une restauration.
            </Text>
          ) : figee ? (
            <Text>
              Des tickets émis après la sauvegarde ont pu être perdus. Pour ne jamais donner deux fois
              le même numéro, l'ancienne numérotation est arrêtée et reste consultable ; la vente
              reprend sur une nouvelle numérotation, qui commence à 1 et cite l'ancienne.
            </Text>
          ) : horlogeReculee ? (
            <Text>
              L'horloge de ce poste indique une heure antérieure au dernier enregistrement fiscal.
              Aucune date n'est corrigée automatiquement : remettez le poste à l'heure (heure
              réseau) puis relancez l'application, ou faites confirmer l'heure actuelle par un
              responsable. L'anomalie et la confirmation sont inscrites au journal des événements.
            </Text>
          ) : (
            <Text>
              Le poste ne peut pas démarrer. Corrigez la cause indiquée puis relancez l'application.
            </Text>
          )}
          {horlogeReculee && (
            <Button
              label="Confirmer l'heure actuelle (responsable)"
              variant="primary"
              className="tactile"
              onClick={() => setLevee('heure')}
            />
          )}
          {restaurable && (
            <Button
              label="Restaurer la dernière sauvegarde vérifiée (responsable)"
              variant="primary"
              className="tactile"
              onClick={() => setLevee('restauration')}
            />
          )}
          {successeurLocal && (
            <Button
              label="Ouvrir la nouvelle numérotation (responsable)"
              variant="primary"
              className="tactile"
              onClick={() => setLevee('successeur')}
            />
          )}
          {synchronise && !successeurLocal && (figee || (altere && !restaurable)) && (
            <div>
              <Text weight="bold">Marche à suivre (poste relié au serveur)</Text>
              <ol>
                <li>Encaissez sur un autre poste en attendant.</li>
                {aTransmettre > 0 && (
                  <li>
                    Transmettez au serveur les enregistrements qu'il n'a pas reçus ({aTransmettre}) : il n'en
                    acceptera plus une fois le poste remplacé.
                  </li>
                )}
                <li>
                  Demandez à l'administrateur de remplacer ce poste (par exemple P01B pour P01). Indiquez-lui l'ancien
                  poste et son dernier enregistrement connu
                  {sourcesFigees[0] ? ` : ${sourcesFigees[0].source}, n° ${sourcesFigees[0].seq}` : ''}, et si des
                  tickets émis ensuite manquent.
                </li>
                <li>
                  Copiez le dossier du nouveau poste dans le répertoire de données indiqué ci-dessous, puis relancez
                  l'application : l'ouverture de la nouvelle numérotation sera proposée.
                </li>
                <li>Ne supprimez rien dans ce répertoire : l'ancienne base reste nécessaire en cas de contrôle.</li>
              </ol>
              {aTransmettre > 0 && (
                <Button
                  label="Transmettre au serveur"
                  variant="primary"
                  className="tactile"
                  isDisabled={envoi.enCours}
                  onClick={() => void transmettre()}
                />
              )}
              {envoi.erreur !== null && (
                <Banner status="error" title={titreErreur('SYNCHRONISATION')} description={envoi.erreur} />
              )}
            </div>
          )}
          <SourcesFigees sources={sourcesFigees} etablissement="" moyens={[]} />
          <Text size="sm" color="secondary">
            Code : {refus.code} - Répertoire de données : {repertoire}
          </Text>
        </VStack>
      </Card>
      {levee === 'heure' && (
        <AccordResponsable
          titre="Confirmer l'heure actuelle"
          description="Le responsable confirme que l'heure affichée par le poste est exacte. Les enregistrements existants ne sont pas modifiés ; la confirmation est inscrite au journal (HEURE_CORRIGEE)."
          libelleAction="Confirmer et redémarrer"
          onFermer={() => setLevee(null)}
          onAccord={(a) => lever(() => client.corrigerHeureDemarrage(a.responsable_id, a.pin))}
        />
      )}
      {levee === 'restauration' && (
        <AccordResponsable
          titre="Restaurer la dernière sauvegarde"
          description={`Sauvegarde : ${sauvegardeDisponible ?? ''}. Elle est revérifiée et refusée si elle ferait reculer un numéro déjà acquitté ; la restauration est inscrite au journal (RESTAURATION). Si des tickets ont pu être émis après elle, la vente reprendra sur une nouvelle numérotation.`}
          libelleAction="Restaurer et redémarrer"
          onFermer={() => setLevee(null)}
          onAccord={async (a) => {
            try {
              await lever(() => client.restaurerSauvegarde(a.responsable_id, a.pin));
            } catch (e) {
              if (!estErreurIpc(e) || e.code !== 'PLANCHER_INCONNU') throw e;
              setLevee('sans_plancher');
            }
          }}
        />
      )}
      {levee === 'successeur' && (
        <AccordResponsable
          titre="Ouvrir la nouvelle numérotation"
          description="L'ancienne numérotation est définitivement arrêtée ; la nouvelle commence à 1. L'opération et le nom du responsable sont inscrits au journal."
          libelleAction="Ouvrir et redémarrer"
          onFermer={() => setLevee(null)}
          onAccord={(a) => lever(() => client.ouvrirSourceSuccesseur(a.responsable_id, a.pin))}
        />
      )}
      {levee === 'sans_plancher' && (
        <AccordResponsable
          key="sans_plancher"
          titre="Dernier numéro transmis au serveur inconnu"
          description="Ce poste ne sait pas quels tickets le serveur a déjà reçus. Si des tickets ont pu être émis après la sauvegarde, la numérotation restaurée sera arrêtée et consultable, et la vente reprendra sur une nouvelle numérotation : aucun numéro n'est réutilisé. Votre accord est inscrit au journal (RESTAURATION, sans plancher)."
          libelleAction="Restaurer malgré tout"
          onFermer={() => setLevee(null)}
          onAccord={(a) => lever(() => client.restaurerSauvegarde(a.responsable_id, a.pin, true))}
        />
      )}
    </VStack>
  );
}
