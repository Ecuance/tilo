import {useCallback, useEffect, useState} from 'react';
import {Badge, Banner, Button, Card, Heading, HStack, Text, TextInput, VStack} from '@astryxdesign/core';

import {Erreur} from '../composants/Erreur';
import {formaterCentimes, formaterHorodatage, formaterQuantite} from '../format/montant';
import {useClient} from '../ipc/ClientContext';
import {PaiementCarte} from './PaiementCarte';
import {
  libelleMoyen,
  moyensPaiement,
  versErreur,
  type ErreurIpc,
  type ReglementDto,
  type VueEnvoi,
  type VueMoyen,
  type VuePanier,
  type VuePartage,
  type VuePlanSalle,
  type VueTable,
  type VueTableSalle,
  type VueTentativeCarte,
  type VueTicket,
} from '../ipc/contrat';

interface Props {
  moyens: VueMoyen[];
  onPanier: (panier: VuePanier) => void;
  onAjouter: () => void;
  onEncaisser: () => void;
  onTicket: (ticket: VueTicket) => void;
}

const LIBELLES_PARTAGE: Record<string, string> = {
  PARTS_EGALES: 'Parts égales',
  MONTANTS: 'Par montants',
  PAR_COUVERT: 'Par couvert',
};

/**
 * Service à table (F-RES-01 à F-RES-05) : plan de salle, table ouverte, envoi en cuisine et
 * partage de l'addition. Les bons, les parts et les totaux sont calculés par Rust ; cet écran
 * n'affiche que les vues reçues et transmet des intentions.
 */
export function Salle({moyens, onPanier, onAjouter, onEncaisser, onTicket}: Props) {
  const client = useClient();
  const [plan, setPlan] = useState<VuePlanSalle | null>(null);
  const [table, setTable] = useState<VueTable | null>(null);
  const [envoi, setEnvoi] = useState<VueEnvoi | null>(null);
  const [partage, setPartage] = useState<VuePartage | null>(null);
  const [moyensParts, setMoyensParts] = useState<string[]>([]);
  /** Référence du paiement accepté par le TPE, par part (null : à présenter). */
  const [refsParts, setRefsParts] = useState<(string | null)[]>([]);
  const [attenteTpe, setAttenteTpe] = useState<number | null>(null);
  const [versionTpe, setVersionTpe] = useState(0);
  const [nbParts, setNbParts] = useState('2');
  const [choix, setChoix] = useState<number[]>([]);
  const [ouverture, setOuverture] = useState<{code: string; couverts: string} | null>(null);
  const [autre, setAutre] = useState('');
  const [deplacement, setDeplacement] = useState({source: '', cible: ''});
  const [erreur, setErreur] = useState<ErreurIpc | null>(null);
  const payables = moyensPaiement(moyens);

  const lire = useCallback(async () => {
    try {
      const p = await client.planSalle();
      setPlan(p);
      if (p.active) setTable(await client.ouvrirTable(p.active, null));
    } catch (e) {
      setErreur(versErreur(e));
    }
  }, [client]);

  useEffect(() => {
    void lire();
  }, [lire]);

  const executer = async (f: () => Promise<void>) => {
    setErreur(null);
    try {
      await f();
    } catch (e) {
      setErreur(versErreur(e));
    }
  };

  const montrerTable = (t: VueTable) => {
    setTable(t);
    setPartage(null);
    setChoix([]);
    onPanier(t.panier);
  };

  const ouvrir = (code: string, couverts: number | null) =>
    executer(async () => {
      setOuverture(null);
      setEnvoi(null);
      montrerTable(await client.ouvrirTable(code, couverts));
    });

  const poser = () =>
    executer(async () => {
      setPlan(await client.poserTable());
      setTable(null);
      setPartage(null);
      setEnvoi(null);
      onPanier(await client.panier());
    });

  const envoyer = () =>
    executer(async () => {
      setEnvoi(await client.envoyerPreparation());
      if (table) montrerTable(await client.ouvrirTable(table.table, null));
    });

  const calculer = (mode: 'egales' | 'couvert') =>
    executer(async () => {
      const p = await client.calculerPartage(
        mode === 'egales' ? {type: 'PARTS_EGALES', parts: Number(nbParts) || 0} : {type: 'PAR_COUVERT'},
      );
      setPartage(p);
      setMoyensParts(p.parts.map(() => payables[0]?.code ?? 'CB'));
      setRefsParts(p.parts.map(() => null));
    });

  /**
   * TPE intégré (F-PAI-04) : chaque part par carte est présentée au terminal, l'une après l'autre.
   * Un paiement déjà accepté pour cette addition est repris, jamais représenté ; un refus arrête
   * la suite sans rien encaisser et les parts déjà payées sont conservées.
   */
  const payerParts = async (
    cartes: {i: number; montant: number}[],
    refs: (string | null)[],
    tentatives: VueTentativeCarte[],
    commande: string | null,
  ) => {
    const disponibles = tentatives.filter(
      (t) =>
        t.phase === 'ACCEPTEE' &&
        t.sens === 'DEBIT' &&
        t.commande === commande &&
        !refs.includes(t.reference_reglement),
    );
    for (const {i, montant} of cartes) {
      const acquis = disponibles.findIndex((t) => t.montant === montant && t.reference_reglement);
      if (acquis >= 0) {
        refs[i] = disponibles.splice(acquis, 1)[0]?.reference_reglement ?? null;
        continue;
      }
      setAttenteTpe(i);
      const r = (await client.tpe({action: 'PAYER', montant, moyen: null, remboursement: false})).paiement;
      if (r?.statut !== 'ACCEPTE' || !r.reference_reglement) {
        const refus: ErreurIpc = {
          code: 'REFUS_METIER',
          message: `Part ${i + 1} : ${r?.message ?? 'paiement par carte non obtenu'}`,
        };
        throw refus;
      }
      refs[i] = r.reference_reglement;
    }
  };

  const encaisserParts = () =>
    executer(async () => {
      if (!partage || !table) return;
      const refs = [...refsParts];
      const cartes = partage.parts.flatMap((montant, i) =>
        montant > 0 && (moyensParts[i] ?? 'CB') === 'CB' && !refs[i] ? [{i, montant}] : [],
      );
      if (cartes.length > 0) {
        const tpe = await client.tpe({action: 'ETAT'});
        if (tpe.terminal.integre) {
          try {
            await payerParts(cartes, refs, tpe.tentatives, table.panier.commande);
          } finally {
            setRefsParts(refs);
            setAttenteTpe(null);
            setVersionTpe((v) => v + 1);
          }
        }
      }
      const reglements: ReglementDto[] = partage.parts
        .map((montant, i) => ({moyen: moyensParts[i] ?? 'CB', montant, ref_externe: refs[i] ?? null}))
        .filter((r) => r.montant > 0);
      const ticket = await client.valider(reglements, table.panier.commande);
      setTable(null);
      setPartage(null);
      onTicket(ticket);
    });

  const detacherPart = () =>
    executer(async () => {
      if (!table) return;
      const lignes = table.panier.lignes
        .filter((l) => choix.includes(l.num))
        .map((l) => ({num: l.num, quantite_milli: l.quantite_milli}));
      const part = await client.scinderTable(lignes);
      montrerTable(part);
      onEncaisser();
    });

  if (table) {
    const couverts = Array.from({length: table.couverts}, (_, i) => i + 1);
    const couvertDe = (num: number) => table.couverts_lignes.find((c) => c.num === num)?.couvert ?? null;
    return (
      <VStack gap={4}>
        <HStack gap={3} align="center">
          <Heading level={1}>
            Table {table.table} — {table.couverts} couvert{table.couverts > 1 ? 's' : ''}
          </Heading>
          {table.partage_en_cours && <Badge variant="purple" label="Part en cours d'encaissement" />}
          <span className="espace" />
          <Text color="secondary">Ouverte {formaterHorodatage(table.ouverte_le)}</Text>
        </HStack>
        <Erreur erreur={erreur} onFermer={() => setErreur(null)} />
        {table.partage_en_cours && (
          <Banner
            status="info"
            title="Partage par article"
            description="La part est dans le panier : l'encaisser (un ticket), ou poser la table pour annuler le partage."
          />
        )}
        <Card padding={4}>
          <VStack gap={2}>
            {table.panier.lignes.length === 0 && <Text color="secondary">Aucune ligne : ajouter des articles.</Text>}
            {table.panier.lignes.map((l) => (
              <HStack key={l.num} gap={2} align="center">
                {!table.partage_en_cours && (
                  <input
                    type="checkbox"
                    aria-label={'Prendre la ligne ' + l.num + ' dans la part'}
                    checked={choix.includes(l.num)}
                    onChange={(e) =>
                      setChoix(e.target.checked ? [...choix, l.num] : choix.filter((n) => n !== l.num))
                    }
                  />
                )}
                <Text>
                  {formaterQuantite(l.quantite_milli)} × {l.libelle}
                </Text>
                {table.non_envoyees.includes(l.num) && <Badge variant="neutral" label="À envoyer" />}
                <span className="espace" />
                {!table.partage_en_cours &&
                  couverts.map((c) => (
                    <Button
                      key={c}
                      label={'C' + c}
                      size="sm"
                      aria-label={'Ligne ' + l.num + ' au couvert ' + c}
                      aria-pressed={couvertDe(l.num) === c}
                      variant={couvertDe(l.num) === c ? 'primary' : 'ghost'}
                      clickAction={() =>
                        executer(async () =>
                          montrerTable(await client.affecterCouvert(l.num, couvertDe(l.num) === c ? null : c)),
                        )
                      }
                    />
                  ))}
                <Text>{formaterCentimes(l.brut)}</Text>
              </HStack>
            ))}
            <HStack gap={2}>
              <Text>Total</Text>
              <span className="espace" />
              <strong>{formaterCentimes(table.panier.totaux.ttc)}</strong>
            </HStack>
          </VStack>
        </Card>
        <HStack gap={2}>
          {!table.partage_en_cours && (
            <Button label="Ajouter des articles" className="tactile" variant="secondary" onClick={onAjouter} />
          )}
          {!table.partage_en_cours && (
            <Button
              label="Envoyer en cuisine"
              className="tactile"
              variant="primary"
              isDisabled={table.non_envoyees.length === 0}
              clickAction={envoyer}
            />
          )}
          <Button
            label="Encaisser"
            className="tactile"
            variant="primary"
            isDisabled={table.panier.lignes.length === 0}
            onClick={() => {
              onPanier(table.panier);
              onEncaisser();
            }}
          />
          {!table.partage_en_cours && (
            <Button
              label="Détacher la part choisie"
              className="tactile"
              variant="secondary"
              isDisabled={choix.length === 0}
              clickAction={detacherPart}
            />
          )}
          <Button label="Poser la table" className="tactile" variant="ghost" clickAction={poser} />
        </HStack>
        {envoi && (
          <Card padding={4}>
            <VStack gap={2}>
              <Heading level={2}>Bons envoyés</Heading>
              {envoi.bons.map((b) => (
                <Text key={b.bon_id}>
                  {b.libelle_poste} — bon n° {b.rang} {b.nature === 'ANNULATION' ? '(annulation)' : ''} :{' '}
                  {b.lignes.map((l) => formaterQuantite(l.quantite_milli) + ' × ' + l.libelle).join(', ')}
                  {b.imprime ? ' — imprimé' : ''}
                  {b.erreur_impression ? ' — impression en échec : ' + b.erreur_impression : ''}
                </Text>
              ))}
            </VStack>
          </Card>
        )}
        {!table.partage_en_cours && table.panier.lignes.length > 0 && (
          <Card padding={4}>
            <VStack gap={2}>
              <Heading level={2}>Partager l'addition (un ticket, plusieurs règlements)</Heading>
              <HStack gap={2} align="end">
                <TextInput
                  label="Nombre de parts"
                  inputMode="numeric"
                  value={nbParts}
                  onChange={(v) => setNbParts(v.replace(/\D/g, '').slice(0, 2))}
                />
                <Button label="Parts égales" className="tactile" variant="secondary" clickAction={() => calculer('egales')} />
                <Button label="Par couvert" className="tactile" variant="secondary" clickAction={() => calculer('couvert')} />
              </HStack>
              {partage && (
                <VStack gap={2}>
                  <Text>
                    {LIBELLES_PARTAGE[partage.mode] ?? partage.mode} : {formaterCentimes(partage.total)}
                  </Text>
                  {partage.parts.map((m, i) => (
                    <HStack key={i} gap={2} align="center">
                      <Text>
                        Part {i + 1} : {formaterCentimes(m)}
                      </Text>
                      {refsParts[i] && <Badge variant="success" label="Payée par carte" />}
                      <span className="espace" />
                      {payables.map((mp) => (
                        <Button
                          key={mp.code}
                          label={libelleMoyen(moyens, mp.code)}
                          size="sm"
                          aria-pressed={moyensParts[i] === mp.code}
                          variant={moyensParts[i] === mp.code ? 'primary' : 'ghost'}
                          isDisabled={Boolean(refsParts[i])}
                          onClick={() => setMoyensParts(moyensParts.map((x, j) => (j === i ? mp.code : x)))}
                        />
                      ))}
                    </HStack>
                  ))}
                  {attenteTpe !== null && (
                    <Text role="status" weight="bold">
                      Part {attenteTpe + 1} : présentez ou insérez la carte sur le terminal…
                    </Text>
                  )}
                  <PaiementCarte key={versionTpe} montant={null} />
                  <Button
                    label={'Encaisser en ' + partage.parts.length + ' règlements'}
                    className="tactile"
                    variant="primary"
                    clickAction={encaisserParts}
                  />
                </VStack>
              )}
            </VStack>
          </Card>
        )}
      </VStack>
    );
  }

  const tuile = (t: VueTableSalle) => {
    const o = t.ouverte;
    const libelle = o
      ? t.code + ' · ' + o.couverts + ' couv. · ' + formaterCentimes(o.ttc) + (o.a_envoyer ? ' · à envoyer' : '')
      : t.code + ' · libre';
    return (
      <Button
        key={t.code}
        label={libelle}
        className="tactile"
        variant={o ? 'primary' : 'secondary'}
        clickAction={async () => {
          if (o) await ouvrir(t.code, null);
          else setOuverture({code: t.code, couverts: String(t.couverts_max || 2)});
        }}
      />
    );
  };

  const occupees = plan
    ? [...plan.zones.flatMap((z) => z.tables), ...plan.hors_plan].filter((t) => t.ouverte !== null)
    : [];

  return (
    <VStack gap={4}>
      <HStack gap={3} align="center">
        <Heading level={1}>Salle</Heading>
        <span className="espace" />
        {plan && plan.bons_en_attente > 0 && (
          <Text color="secondary">{plan.bons_en_attente} bon(s) en attente d'envoi à l'écran de cuisine</Text>
        )}
        <Button label="Actualiser" variant="secondary" className="tactile" clickAction={lire} />
      </HStack>
      <Erreur erreur={erreur} onFermer={() => setErreur(null)} />
      {plan && plan.version === null && (
        <Text color="secondary">Aucun plan de salle reçu du serveur : saisir le code de la table.</Text>
      )}
      {plan?.zones.map((z) => (
        <Card key={z.code} padding={4}>
          <VStack gap={2}>
            <Heading level={2}>{z.libelle}</Heading>
            <div className="liste-boutons" role="group" aria-label={'Tables ' + z.libelle}>
              {z.tables.map(tuile)}
            </div>
          </VStack>
        </Card>
      ))}
      {plan && plan.hors_plan.length > 0 && (
        <Card padding={4}>
          <VStack gap={2}>
            <Heading level={2}>Autres tables ouvertes</Heading>
            <div className="liste-boutons">{plan.hors_plan.map(tuile)}</div>
          </VStack>
        </Card>
      )}
      <HStack gap={2} align="end">
        <TextInput label="Ouvrir la table" value={autre} onChange={(v) => setAutre(v.toUpperCase().slice(0, 32))} />
        <Button
          label="Ouvrir"
          className="tactile"
          variant="secondary"
          isDisabled={autre.trim() === ''}
          onClick={() => setOuverture({code: autre.trim(), couverts: '2'})}
        />
      </HStack>
      {ouverture && (
        <Card padding={4}>
          <HStack gap={2} align="end">
            <TextInput
              label={'Couverts de la table ' + ouverture.code}
              inputMode="numeric"
              value={ouverture.couverts}
              onChange={(v) => setOuverture({...ouverture, couverts: v.replace(/\D/g, '').slice(0, 2)})}
            />
            <Button
              label="Ouvrir la table"
              className="tactile"
              variant="primary"
              clickAction={() => ouvrir(ouverture.code, Number(ouverture.couverts) || null)}
            />
            <Button label="Annuler" variant="ghost" onClick={() => setOuverture(null)} />
          </HStack>
        </Card>
      )}
      {occupees.length > 0 && (
        <Card padding={4}>
          <VStack gap={2}>
            <Heading level={2}>Transférer ou fusionner</Heading>
            <HStack gap={2} align="end">
              <TextInput
                label="Table d'origine"
                value={deplacement.source}
                onChange={(v) => setDeplacement({...deplacement, source: v.toUpperCase()})}
              />
              <TextInput
                label="Table de destination"
                value={deplacement.cible}
                onChange={(v) => setDeplacement({...deplacement, cible: v.toUpperCase()})}
              />
              <Button
                label="Transférer"
                className="tactile"
                variant="secondary"
                clickAction={() =>
                  executer(async () => setPlan(await client.transfererTable(deplacement.source, deplacement.cible)))
                }
              />
              <Button
                label="Fusionner"
                className="tactile"
                variant="secondary"
                clickAction={() =>
                  executer(async () => setPlan(await client.fusionnerTables(deplacement.source, deplacement.cible)))
                }
              />
            </HStack>
          </VStack>
        </Card>
      )}
      {plan && plan.journal.length > 0 && (
        <Card padding={4}>
          <VStack gap={1}>
            <Heading level={2}>Journal de service</Heading>
            {plan.journal.slice(0, 8).map((e, i) => (
              <Text key={i} color="secondary">
                {formaterHorodatage(e.le)} — {e.detail}
              </Text>
            ))}
          </VStack>
        </Card>
      )}
    </VStack>
  );
}
