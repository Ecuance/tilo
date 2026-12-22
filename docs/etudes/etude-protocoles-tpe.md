# Étude — Protocoles caisse-TPE (paiement par carte intégré)

| Champ | Valeur |
|---|---|
| Statut | Étude courte (lot O, paiement par carte intégré) — proposition, non normative |
| Date | 21/12/2026 |
| Périmètre | Dialogue entre le poste de caisse et le terminal de paiement électronique (TPE) : envoi du montant, résultat, ticket carte, coupures, annulation |
| Documents liés | [etude-stack-ihm.md](etude-stack-ihm.md) § 3 (R4), [decisions-ouvertes.md](../decisions-ouvertes.md) (D-TPE-01, D-TPE-02, D-INT-01, V-16), [fonctionnalites.md](../specifications/fonctionnalites.md) (F-PAI-03, F-PAI-04), [modele-stockage.md](../conception/modele-stockage.md) § 3.4.4 et § 6.4, [obligations-caisse.md](../legal/obligations-caisse.md) (TECH-PAI-01) |
| Démarche | Recherche web le 21/12/2026 (sites de l'Association du Paiement, de nexo standards, dépôts publics). Aucun code ni texte des implémentations tierces n'est repris (clean room, CLAUDE.md « Indépendance et licences ») |

## 1. Synthèse

- Il n'existe **pas de protocole caisse-TPE à la fois dominant en France et à spécification publique et gratuite**.
- **Caisse-AP** (ex-« Concert », version 3.20) est le protocole de fait des TPE vendus en France (Ingenico, Verifone…), sur liaison IP ou série. Sa spécification est **vendue** par l'Association du Paiement (**950 €** constatés le 21/12/2026). La licence comprend une documentation personnalisée avec un **identifiant IPC** attribué à l'éditeur et un **questionnaire d'auto-évaluation**. Ce questionnaire est requis pour que la caisse soit reconnue compatible.
- **nexo Retailer** (« Sale to POI », v3.1 ; NIS v4.0) : spécifications **gratuites sous licence d'utilisation (EULA)** après inscription sur nexo-standards.org. Le protocole est porté par des acquéreurs européens (par exemple l'API terminal de Worldline). Sa **prise en charge native par les TPE installés en France n'est pas confirmée** : il faut la vérifier auprès de la banque acquéreuse du commerçant (V-16).
- Des implémentations ouvertes de Caisse-AP existent (Akretion / OCA pour Odoo : module sous AGPL-3, simulateur sous GPLv3). Leur licence est copyleft : **on ne les copie pas et on ne les utilise pas** (clean room). Elles montrent seulement que le protocole sur IP (port TCP configurable, 8888 par défaut chez ces projets) est d'usage courant.
- **Choix retenu (D-INT-01)** : une abstraction de terminal (`crates/tilo-tpe`), un **simulateur complet** et un **protocole de démonstration interne** (`TILO-TPE-SIM/1`) dès maintenant. L'adaptateur **Caisse-AP** sera écrit en interne **après l'achat de la spécification**, une dépense que l'utilisateur doit décider (D-TPE-02). Le TPE autonome (F-PAI-03, D-TPE-01) reste le mode par défaut tant qu'aucun TPE n'est configuré.

## 2. Protocoles examinés

| Protocole | Spécification | Licence et coût | Présence en France | Verdict |
|---|---|---|---|---|
| Caisse-AP v3.20 (ex-Concert), IP ou série | Association du Paiement (associationdupaiement.fr, rubrique « protocole caisse ») | Achat (950 € le 21/12/2026), documentation nominative avec identifiant IPC, auto-évaluation de conformité | Protocole de fait des TPE bancaires français | **Cible** de l'adaptateur réel, après achat |
| nexo Retailer (Sale to POI v3.1) | nexo-standards.org | Gratuite sous EULA, après inscription | Acquéreurs européens ; TPE français non confirmés | À vérifier (V-16) ; adaptateur possible plus tard derrière la même abstraction |
| SDK et API propriétaires des constructeurs ou PSP (SumUp, Stripe Terminal, Yavin…) | Fournisseur | Licence commerciale ou service tiers | Variable | **Écarté** : contraire à l'indépendance (CLAUDE.md) |
| Implémentations Caisse-AP d'Akretion / OCA | Dépôts publics | AGPL-3 / GPLv3 | — | **Écarté** (copyleft, clean room) |

## 3. Ce qui est fait (lot O)

- **Abstraction** `TerminalPaiement` (`crates/tilo-tpe`) : `payer` (montant en centimes, sens débit ou remboursement, identifiant de transaction unique), `interroger` (état d'une transaction après une coupure), `annuler`. Réponses : acceptée (ticket carte), refusée (code), annulée. Erreurs typées : injoignable, coupure, délai dépassé, occupé, protocole, donnée sensible.
- **Reprise sans double débit** (`payer_avec_reprise`) : après une coupure, le poste **interroge** le terminal avec le même identifiant de transaction et ne relance jamais un débit dont l'issue est inconnue. Si l'interrogation échoue, l'issue reste **INCONNUE**, la réconciliation est obligatoire et le JET est écrit (MS § 6.4). Une proptest vérifie qu'il n'y a jamais deux débits.
- **Ticket carte non sensible** (TECH-PAI-01) : marque, **quatre derniers chiffres au plus**, AID et mode de lecture. Toute réponse qui contient un numéro de carte complet est rejetée (`DonneeSensible`) et n'est jamais écrite.
- **Simulateur** `TpeSimule` : idempotent par identifiant de transaction, avec des scénarios programmables (accepter, refuser, annulation par le client, coupure avant ou après débit, injoignable) et des montants « magiques » pour la démonstration (centimes 13 : refus 51 ; 66 : coupure après débit ; 99 : annulation par le client).
- **Protocole de démonstration** `TILO-TPE-SIM/1` : messages JSON, un par ligne, sur TCP. Serveur : `tilo-simulateur --tpe <adresse>`. Client : `TpeReseau`. C'est un protocole interne, **pas un protocole bancaire**.
- **Traçabilité fiscale** : tentative `PAIEMENT_TENTATIVE` scellée (phase `INITIEE`) **avant** l'envoi au TPE, issue scellée ensuite (`ACCEPTEE`, `REFUSEE`, `ANNULEE`, `ABANDONNEE`, `INCONNUE`). La réconciliation produit le JET `RECONCILIATION_PAIEMENT`, et les incidents le JET `PERIPHERIQUE_ERREUR`. Le règlement CB porte la référence `AUT:<autorisation> TENT:<numéro de tentative>`.
- **Mode formation** : toujours un TPE simulé, jamais le terminal réel (règle 4 de CLAUDE.md).

## 4. Ce qu'il faut pour brancher Caisse-AP

1. **Acheter la spécification** Caisse-AP auprès de l'Association du Paiement (licence nominative de l'éditeur, identifiant IPC). C'est une décision de dépense (D-TPE-02).
2. **Écrire l'adaptateur** `CaisseAp` qui implémente `TerminalPaiement` : liaison TCP (ou série), encodage des messages de la spécification, correspondance des codes de réponse vers `ReponseTpe`, interrogation après coupure si la spécification le permet (sinon l'issue reste `INCONNUE` et la réconciliation reste manuelle), masquage du numéro de carte avant toute sortie de l'adaptateur.
3. **Configurer** le poste : `tpe.protocole = "CAISSE_AP"`, adresse et port, délai de réponse (`config.rs`). Référentiel : `terminal_paiement_version.protocole = CAISSE_AP`.
4. **Qualifier** l'adaptateur sur un TPE de test fourni par la banque acquéreuse, puis remplir le questionnaire d'auto-évaluation.
5. Aucune modification du canon `PAIEMENT_TENTATIVE`, du noyau du poste ni de l'IHM n'est nécessaire : seul l'adaptateur change.

## 5. Points ouverts

- V-16 : prise en charge de nexo Retailer par les TPE vendus en France ; conditions exactes de la licence Caisse-AP (droit de redistribuer un adaptateur compilé, mises à jour).
- Remboursement par carte des corrections (avoir, retour) : la tentative `REMBOURSEMENT` existe dans le canon et l'abstraction, mais l'écran de correction ne pilote pas encore le TPE.
- Prérequis de clôture : refuser le Z tant qu'une tentative `INITIEE` est en suspens (MS § 6.4) ; compteurs de tentatives refusées et annulées dans le Z.
- Impression du ticket carte sur l'imprimante ESC/POS (aujourd'hui affiché seulement).
