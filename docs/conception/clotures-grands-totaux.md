# Conception détaillée — Clôtures périodiques, grands totaux et mode formation

- **Statut** : proposition (2026-12-18), à valider. Complète [modele-stockage.md](modele-stockage.md) (§ 8 et § 9) sans le contredire ; les ajouts et écarts sont listés au § 16. **Révision du 2026-12-18** : intégration des reports d'[inalterabilite-jet.md](inalterabilite-jet.md) § 11.2 (I-INA-21 à 26) et des reports croisés d'[archivage.md](archivage.md), renvoi au catalogue normatif du JET (voir « Historique des révisions » en fin de document).
- **Besoin couvert** : « 3. Conservation : clôtures périodiques et grands totaux » (expression de besoin utilisateur), y compris la séparation des environnements (mode formation / test).
- **Documents qui font foi** : [CLAUDE.md](../../CLAUDE.md), [ADR 0001](../adr/0001-cryptographie-post-quantique.md), [modele-stockage.md](modele-stockage.md), [obligations-caisse.md](../legal/obligations-caisse.md), [études des solutions existantes](../etudes/solutions-existantes/).
- **Documents de conception liés** : [inalterabilite-jet.md](inalterabilite-jet.md) (« INA » : catalogue normatif du JET, numérotation, contre-passation, duplicata ; il fait foi pour les codes JET), [archivage.md](archivage.md) (« AR » : archives, rétention, purge).
- **Exigences principales** : LEG-CLOT-01 à 05, LEG-CONS-01 à 04, LEG-SECU-04, LEG-DATA-02, LEG-ARCH-07, LEG-TICKET-04, TECH-CLOT-01/02, TECH-ECOLE-01, TECH-JET-01, TECH-TICKET-01, TECH-CONS-01 ; BOI-TVA-DECLA-30-10-30 § 150, § 170, § 180, § 190, § 260 ; référentiel LNE v1.8 exig. 5, 6, 7, 9, 15.
- **Langage** : 100 % Rust. Les blocs de code sont des esquisses de types et de traits, pas du code à copier. Aucune reprise de code de projets GPL/AGPL (démarche « clean room »).

## Table des matières

1. [Écarts avec l'expression de besoin](#1-écarts-avec-lexpression-de-besoin)
2. [Définitions](#2-définitions)
3. [Règles de calcul : ce qui entre dans quel total](#3-règles-de-calcul--ce-qui-entre-dans-quel-total)
4. [Hiérarchie : sessions, Z de source, clôtures d'établissement, mois, exercice](#4-hiérarchie--sessions-z-de-source-clôtures-détablissement-mois-exercice)
5. [Déclenchement et cas limites temporels](#5-déclenchement-et-cas-limites-temporels)
6. [Atomicité, machine à états et prérequis](#6-atomicité-machine-à-états-et-prérequis)
7. [Invariants vérifiables](#7-invariants-vérifiables)
8. [Contenu canonique de l'enregistrement CLOTURE](#8-contenu-canonique-de-lenregistrement-cloture)
9. [Signature, horodatage, contrôle à l'ingestion](#9-signature-horodatage-contrôle-à-lingestion)
10. [Ticket Z imprimé et rapport X](#10-ticket-z-imprimé-et-rapport-x)
11. [Immutabilité, corrections post-clôture, conservation après purge](#11-immutabilité-corrections-post-clôture-conservation-après-purge)
12. [Mode formation (séparation des environnements)](#12-mode-formation-séparation-des-environnements)
13. [Événements JET liés](#13-événements-jet-liés)
14. [Schéma SQL complémentaire (PostgreSQL + SQLite)](#14-schéma-sql-complémentaire-postgresql--sqlite)
15. [API Rust](#15-api-rust)
16. [Impacts sur modele-stockage.md](#16-impacts-sur-modele-stockagemd)
17. [Stratégie de tests](#17-stratégie-de-tests)
18. [Risques, points à vérifier, décisions ouvertes](#18-risques-points-à-vérifier-décisions-ouvertes)

---

## 1. Écarts avec l'expression de besoin

| Expression de besoin | Décision du projet | Raison / source |
|---|---|---|
| « conserver les données 6 ans minimum » | **10 ans minimum**, rétention WORM = fin d'exercice + 10 ans + 1 an de marge ; clôtures et grands totaux **jamais purgés** (en ligne à vie de la base) | LPF L. 102 B modifié par la loi n° 2026-534 art. 36 (délais expirant après le 01/01/2027) ; LEG-CONS-01, TECH-CONS-01 ; CLAUDE.md règle 6. Les 6 ans de BOI § 155 / § 250 et LNE exig. 16-17 ne sont pas encore alignés **[à vérifier : mise à jour du BOFiP et du référentiel]** |
| « hash SHA-256 du fichier d'archive » (besoin 4) | **SHA-512** + double signature **ML-DSA-87 + ECDSA P-384** du manifeste, jeton RFC 3161, Evidence Records RFC 4998. Fichiers compagnons **`.sha512`** (format `sha512sum`), **`.sig`** (sceau `FR-TILO-SCEAU/1` portant les 2 signatures détachées) et **`.tsr`** (jeton RFC 3161), selon archivage.md § 9.3. **Pas de `.sha256` par défaut** : SHA-256 est interdit hors paramètres internes LMS (ADR 0001). Un `.sha256` « informatif, non probant » ne serait produit qu'à la demande explicite d'un contrôleur, hors archive scellée, par l'outil de restitution, et après amendement de l'ADR 0001 (décision **D-CLO-12**, même objet que D-A05 d'archivage.md ; la formulation la plus stricte des deux, amendement préalable de l'ADR, est retenue dans les deux documents, § 18.3) | ADR 0001 ; modele-stockage § 10.1 ; archivage.md § 9.3, § 9.6 |
| Le Z contient « CA HT, TVA par taux, TTC, GT période, GT perpétuel » | Couvert, et **étendu** : ventilation par moyen de paiement (encaissé, rendu, net), par nature (ventes, annulations, retours), compteurs, GT perpétuel en valeur absolue, cumuls « mois à date » et « exercice à date », espèces (fond, mouvements, attendu, compté, écart), intervalle de séquences et racine Merkle | Leçons Dolibarr (Z sans TVA ni tous les moyens), TiBillet (remboursements et chèques hors Z) ; BOI § 170 ; LNE exig. 6-7 |
| Mode « formation » : mention « FORMATION - NE PAS ENCAISSER » | Couvert, **en plus** de la mention « SIMULATION – FACTICE » exigée par la doctrine (BOI § 150 cite « factice » ou « simulation » ; LNE exig. 5 : « dummy/simulation » en fond) | LEG-SECU-04, TECH-ECOLE-01 |
| Numérotation distincte du mode formation | Couvert par construction (source, base, clés et chaîne distinctes) ; préfixe imprimé **`F-`** (proposition : renommer les sources `E-*` du modèle en `F-*`, § 16) | modele-stockage § 9 |
| Exemples de code Python / PHP / Node.js | **Rust uniquement** (esquisses de traits et de types) | CLAUDE.md |
| « tâche manuelle ou automatique à heure fixe » | Couvert, plus une **clôture de secours** (oubli, poste éteint) et un **blocage** de l'encaissement tant que la journée précédente n'est pas close | LEG-CLOT-01 (« cumulatives et impératives ») ; modele-stockage § 8.3 règle 3 |

---

## 2. Définitions

Tous les montants sont des **centimes `i64` signés** (`Centimes`), jamais des flottants ; les taux sont en points de base (`TauxBp`, 20 % = 2000). Les additions utilisent l'arithmétique contrôlée (`checked_add`) : un dépassement est une erreur typée, jamais un arrondi. Borne canonique : `|n| ≤ 2^53 − 1` (modele-stockage § 4.1 règle 3).

| Terme | Définition précise | Source |
|---|---|---|
| **Journée commerciale** (`date_metier`) | Date locale de l'établissement (fuseau IANA, ex. `Europe/Paris`), décalée par l'**heure de coupure** paramétrée (ex. 04:00 : une vente à 01:30 le 15 appartient à la journée du 14). Paramètre fiscal versionné | modele-stockage § 8.1 |
| **Source** | Flux de numérotation et de signature : poste physique `P-<etab>-<poste>`, poste virtuel `WEB-<site>`, serveur `SRV-<etab>`, `SRV-A` ; source de formation `F-<etab>-<poste>` dans la base formation (§ 12, préfixe proposé **D-CLO-10**) ; une source successeur (remplacement, recul après restauration) porte un suffixe de génération (`P03` → `P03B`, option par défaut proposée de **D-INA-10**) | modele-stockage § 3.2 ; INA § 5.3, § 5.9, § 5.10 |
| **Session de caisse** | Période d'exploitation d'**un** poste, de `SESSION_OUVERTURE` à `SESSION_FERMETURE` (fond compté, mouvements d'espèces, attendu / compté / écart). Contrôle de caisse, **pas** une clôture fiscale | modele-stockage § 3.4.7, § 8.2 |
| **Z de source** (clôture J de périmètre `SOURCE`) | Enregistrement `CLOTURE` signé par la source, qui couvre l'intervalle de séquences `[seq_debut, seq_fin]` de sa chaîne depuis le Z précédent, pour une journée commerciale | § 4.2 |
| **Clôture d'établissement** (J, M, A de périmètre `ETABLISSEMENT`) | Enregistrement `CLOTURE` signé par `SRV-<etab>` qui **agrège des clôtures** de rang inférieur (jamais des tickets directement) | § 4.3 |
| **Clôture d'assujetti** (A de périmètre `ASSUJETTI`) | Clôture d'exercice signée par `SRV-A`, agrégeant les clôtures A des établissements ; déclenche l'archive | § 4.4 |
| **CA de la période** | `Σ total_ht`, `Σ total_tva` (par taux), `Σ total_ttc` des tickets `TICKET` (natures `VENTE`, `ANNULATION`, `RETOUR`, montants **signés**) enregistrés dans la période, **hors** lignes à régime « hors CA » (§ 3.5) | BOI § 170 |
| **GT de la période** (`gt_periode`) | « Chiffre d'affaires depuis le début de la période » (BOI § 170) : pour une clôture de niveau J, M ou A, c'est le CA signé de **toute** la période de ce niveau. Égal, pour une clôture, au CA de la période (HT, TVA, TTC) | BOI § 170, LEG-CLOT-02 |
| **Cumuls à date** (`cumuls_a_date`) | Dans une clôture J : CA signé **depuis le début du mois** et **depuis le début de l'exercice**, ce Z compris. Dans une clôture M : depuis le début de l'exercice. Informatifs mais vérifiables (récurrence § 7) | ajout de conception |
| **GT perpétuel** (`perpetuel.ttc`, `.ht`, `.tva`) | Cumul signé du CA depuis la **mise en service** du périmètre (source, établissement ou assujetti), **jamais remis à zéro**, y compris lors d'une mise à jour logicielle | BOI § 170 ; LEG-CLOT-03 ; TECH-CLOT-02 |
| **GT perpétuel en valeur absolue** (`perpetuel.abs_ttc`) | `Σ \|total_ttc\|` de chaque ticket depuis la mise en service = ventes + \|annulations\| + \|retours\|. Révèle les couples vente/annulation qui laissent le GT signé inchangé. Toujours `abs_ttc ≥ \|ttc\|` et non décroissant | modele-stockage § 8.3 ; pratique de place **[à vérifier : exigé par NF525 ?]** |
| **Perpétuels par nature** | `ventes_ttc` (≥ 0), `annulations_ttc` (≤ 0), `retours_ttc` (≤ 0), `nb_tickets` : `ttc = ventes + annulations + retours` et `abs_ttc = ventes − annulations − retours` | ajout de conception |
| **Total encaissé** | `Σ (montant − rendu)` des règlements des tickets de la période, par moyen de paiement. Égal au CA TTC **plus** les encaissements hors CA (§ 3.5) | INV-04 modele-stockage |
| **Rapport X** | Calcul du moteur unique sur l'intervalle **ouvert** (depuis le dernier Z) : non fiscal, non scellé, ne ferme rien ; son impression est tracée au JET | § 10.3 |
| **Mise en service** d'un périmètre | Genèse de la source (enrôlement) ou création de l'établissement / de l'assujetti sur le serveur. Le premier Z porte `precedente` absente et des perpétuels de départ à 0 (ou un report, § 4.6) | LEG-CLOT-03 |

---

## 3. Règles de calcul : ce qui entre dans quel total

Une seule fonction pure, `tilo_fiscal::totaux::agreger`, implémente ces règles (moteur unique, modele-stockage § 8.4). Elle lit **les valeurs stockées** des tickets (`totaux`, `tva[]`, `reglements[]`) ; elle **ne recalcule jamais** la TVA sur des sommes. Les rapports du back-office, l'e-reporting et `tilo-verify` appellent la même fonction (leçon TiBillet : périmètres de rapport divergents).

### 3.1 Tableau de prise en compte

| Enregistrement / élément | CA période et GT | Perpétuel signé | Perpétuel absolu | Ventilation moyens | Compteurs |
|---|---|---|---|---|---|
| `TICKET` `VENTE` | + (HT, TVA par taux, TTC) | + | + \|total\| | + règlements | `tickets.VENTE` (+ `corrections_par_type.REEMISSION` si `type_correction = REEMISSION`) |
| `TICKET` `ANNULATION` (inverse total) | − (dans la période **de l'annulation**, jamais celle de l'original) | − | + \|total\| | règlements négatifs (remboursement) | `tickets.ANNULATION`, `corrections_par_type.<type_correction>` (INA § 4.2) |
| `TICKET` `RETOUR` (avoir partiel) | − | − | + \|total\| | remboursement (négatif) ou émission d'un avoir (`AVOIR_EMIS`, négatif) | `tickets.RETOUR`, `corrections_par_type.<type_correction>` |
| `TICKET` forme `NOTE` | comme un ticket | | | | `notes` |
| `FACTURE` | **0** (elle référence des tickets déjà comptés ; pas de double compte) | 0 | 0 | 0 | `factures` |
| `JUSTIFICATIF_PROVISOIRE` | 0 | 0 | 0 | 0 | `justificatifs_provisoires` (+ montant indicatif) |
| `PAIEMENT_TENTATIVE` refusée / annulée | 0 | 0 | 0 | 0 | `tentatives_refusees`, `tentatives_annulees` |
| `MOUVEMENT_ESPECES` (apport, prélèvement, dépense, transfert) | 0 | 0 | 0 | rubrique **espèces** séparée, jamais mélangée au CA (leçon Dolibarr) | par nature |
| Fond de caisse (ouverture) | 0 | 0 | 0 | rubrique espèces | — |
| `IMPRESSION` `DUPLICATA` | 0 | 0 | 0 | 0 | `duplicatas` |
| JET `TIROIR_SANS_VENTE`, `LIGNE_SUPPRIMEE`, `VENTE_ABANDONNEE`, `PRIX_MODIFIE`, `REMISE_SEUIL` (INA § 6.4.3-6.4.4) | 0 | 0 | 0 | 0 | compteurs `tiroir_sans_vente`, `lignes_supprimees`, `ventes_abandonnees` (+ `ventes_abandonnees_ttc`, montant indicatif), `prix_modifies`, `remises_seuil` |
| JET **miroirs** (`SESSION_OUVERTE`, `SESSION_FERMEE`, `MOUVEMENT_ESPECES`, `CONTRE_PASSATION`, `DUPLICATA`, `ECHEC_IMPRESSION`, `CLOTURE_EFFECTUEE` ; INA § 6.3) | 0 | 0 | 0 | 0 | aucun : l'action est comptée **une seule fois**, par l'enregistrement métier reflété, jamais par son miroir |
| JET serveur `RETOUR_EXCEDENTAIRE` (INA § 4.4) | 0 | 0 | 0 | 0 | `retours_excedentaires` (clôtures d'établissement seulement) |
| Ticket marqué `hors_ligne` | normal | | | | `hors_ligne` |

### 3.2 Annulations, retours, avoirs, remboursements

1. **Signes imposés** (INV-05 renforcé, § 16 ; INV-INALT-05/06 d'INA § 9.2 : référence `{source_id, seq, numero, hash}`, PU et taux recopiés de l'original, pas de correction d'une correction) : `VENTE` a `total_ttc ≥ 0` ; `ANNULATION` et `RETOUR` ont `total_ttc ≤ 0` ; une annulation est l'inverse **exact** de l'original (lignes, TVA, règlements) ; le cumul des retours d'un ticket ne dépasse pas l'original.
2. **Rattachement temporel** : une correction compte dans la période où **elle** est enregistrée (date métier de la correction). L'original n'est jamais retiré de son Z (BOI § 90 : opérations de « plus » et de « moins »). Le Z affiche à part « dont corrections de tickets de périodes antérieures » (nombre, TTC).
3. **Échange** = deux tickets : un `RETOUR` (négatif) et une `VENTE` (positive), liés par une référence ; jamais un ticket mixte de signe indéterminé.
4. **Remboursement** = règlement négatif du ticket de correction, avec son moyen réel (espèces, CB avec référence TPE…).
5. **Avoir sous forme de bon** : le `RETOUR` est réglé par un règlement `AVOIR_EMIS` (négatif) ; l'utilisation ultérieure du bon est un règlement `AVOIR_UTILISE` (positif) d'une `VENTE`. Le CA est porté par les tickets ; la ventilation par moyen montre l'encours d'avoirs.
6. **Correction d'un moyen de paiement après coup** (ex. CB saisie au lieu d'espèces) : **annulation + ré-émission** avec le bon moyen, dans la période ouverte (`ANNULATION` de `type_correction = CORRECTION_REGLEMENT`, puis `VENTE` de `type_correction = REEMISSION`, INA § 4.2). Le CA net est inchangé, le perpétuel absolu augmente (c'est voulu : la correction est visible). Jamais de modification de la ligne d'origine (leçon TiBillet, qui cassait volontairement l'empreinte). Une **nature** de ticket dédiée (CA nul, moyen A −x, moyen B +x) reste une option (**D-CLO-05**, non tranchée ; option par défaut proposée : non au MVP). Elle ne doit pas être confondue avec la valeur `CORRECTION_REGLEMENT` de `type_correction`, qui qualifie l'annulation de la voie « annulation + ré-émission » et existe dès `canon_v = 1`.

### 3.3 Arrondis

- L'arrondi de TVA est fait **une fois**, à l'émission du ticket, par la règle unique de `tilo-domain` (demi supérieur, à la ligne puis ventilation ; modele-stockage § 3.2). Le Z additionne les valeurs `tva[]` stockées des tickets : **aucun écart d'arrondi** n'est possible entre `Σ tickets` et le Z, par construction.
- La base HT par taux du Z est `Σ base_ht` des tickets pour ce taux ; on ne recalcule jamais « TTC du Z / (1 + taux) ».
- Pas d'**arrondi de caisse** (pièces de 1 et 2 centimes) en France ; si un établissement l'exige un jour, ce sera une ligne de règlement `ARRONDI` hors CA, jamais une modification du total (**D-CLO-06**).

### 3.4 Rendu de monnaie et ventilation par moyen de paiement

- Par moyen (liste **ouverte** issue du référentiel versionné, moyens personnalisés compris ; leçon Dolibarr) : `nb` règlements, `encaisse` (Σ montants, signé), `rendu` (Σ rendus), `net = encaisse − rendu`.
- Le rendu n'est autorisé que sur les moyens marqués `rendu_autorise` dans le référentiel (espèces par défaut) ; il est ventilé sur le moyen qui a été rendu (espèces).
- Aucun moyen `INCONNU` : un règlement sans moyen valide est refusé à l'émission (leçon TiBillet : « moyen inconnu hors total général »).
- **Invariant** : `Σ_moyens net = CA TTC + Σ hors_ca`.
- Rubrique **espèces** (Z de source et session) : fond d'ouverture, + espèces nettes encaissées, + apports, − prélèvements, − dépenses, ± transferts = **attendu** ; **compté** (si comptage effectué) ; **écart** motivé. Ces montants ne sont **jamais** additionnés au CA.

### 3.5 Lignes « hors chiffre d'affaires »

Certaines lignes de ticket sont encaissées sans constituer du CA taxable au moment de la vente : débours, consignes remboursables, recharges de porte-monnaie (cashless), bons cadeaux polyvalents **[à vérifier : traitement TVA des bons polyvalents, CGI art. 256 ter ; consignes]**. Proposition (**D-CLO-04**) : champ `regime` sur chaque ligne (`CA` par défaut ; `DEBOURS`, `CONSIGNE`, `RECHARGE`, `BON_POLYVALENT`), recopié dans le canon du ticket ; le Z les totalise dans `hors_ca[]`, hors CA et hors GT, mais dans le total encaissé. Tant que la décision n'est pas prise, seul `CA` est autorisé.

---
## 4. Hiérarchie : sessions, Z de source, clôtures d'établissement, mois, exercice

### 4.1 Vue d'ensemble

```text
                    ┌──────────────────────── Serveur (HSM) ─────────────────────────┐
 Assujetti (SRV-A)  │  A-assujetti (exercice) ──► déclenche l'archive (modele § 10)   │
                    │        ▲ agrège                                                 │
 Établissement      │  A-etab ◄── M-etab ◄── J-etab (quotidienne, + rattrapages)       │
 (SRV-<etab>)       │                          ▲ inclut (hash)                        │
                    └──────────────────────────┼──────────────────────────────────────┘
                                               │ synchronisation (ajout seul)
 Source (poste)      A-source ◄── M-source ◄── Z (J-source) ◄── tickets, JET, sessions…
 P-<etab>-<poste>                               ▲ couvre [seq_debut, seq_fin]
                                    sessions de caisse (contrôle, non fiscal)
```

Principe : **chaque niveau n'agrège que le niveau immédiatement inférieur** (le Z agrège des enregistrements, les clôtures supérieures agrègent des clôtures, par leurs hashes et une racine Merkle). Le même moteur calcule tout ; une clôture supérieure est donc vérifiable **sans** les tickets (par les clôtures inférieures), et les clôtures inférieures **avec** les tickets.

### 4.2 Z de source (J, périmètre `SOURCE`)

- Produit et **signé par la source** (clés du poste, ou clés de service `WEB-<site>` sur le serveur pour un poste virtuel), y compris **hors ligne**.
- Couvre l'intervalle **contigu** `[seq_debut, seq_fin]` de la chaîne de la source : `seq_debut = seq_fin(Z précédent) + 1` (ou 1), `seq_fin = seq(Z) − 1`. Tous les types d'enregistrement de l'intervalle sont couverts (tickets, JET, sessions, impressions…), la racine Merkle porte sur tous leurs hashes (modele-stockage § 4.4).
- Une journée commerciale **avec activité** (au moins une session ouverte, un ticket, une facture, un mouvement d'espèces ou un justificatif provisoire) a **exactement un** Z. Une journée sans activité n'a pas de Z ; les enregistrements JET de jours sans activité (démarrage sans vente) sont couverts par le Z suivant et comptés dans ses compteurs.
- Un Z est produit même si **aucune vente** n'a eu lieu dans une journée avec session (Z « à zéro ») : leçon TiBillet (clôture refusée sans vente).
- Le Z **ferme d'office** la session ouverte (`SESSION_FERMETURE` avec `comptage_effectue = false`, motif `Z`), dans la même transaction et **avant** lui (modele-stockage § 8.2).

### 4.3 Clôture journalière d'établissement (J, périmètre `ETABLISSEMENT`)

- Produite par le serveur (`SRV-<etab>`, HSM) pour chaque journée commerciale où au moins une source de l'établissement a produit un Z, **et** pour chaque journée où un Z tardif arrive (rattrapage seul).
- Déclenchement : dès que les Z de **toutes les sources actives** de la journée sont reçus, ou à l'**échéance** (J+1 12:00 locale par défaut, paramètre fiscal) avec la liste des sources manquantes (`sources_manquantes[]`, motif : hors ligne, éteinte, retirée) et JET `CLOTURE_ETAB_INCOMPLETE`.
- **Source active** = source enrôlée, non retirée, qui a émis au moins un enregistrement de date métier égale à la journée, connu du serveur, ou qui avait une session ouverte à la fin de la journée précédente.
- Contenu : liste ordonnée des Z inclus (`source_id`, `seq`, `numero`, `hash`, `date_metier`, drapeau `rattrapage`), racine Merkle de leurs hashes, agrégats (somme des agrégats des Z inclus, calculée par le moteur unique).
- **Z tardif** (poste resté hors ligne) : jamais de réouverture de la clôture déjà émise ; il est inclus dans la **prochaine** clôture J d'établissement, rubrique « rattrapage », sa date d'origine conservée (modele-stockage § 8.3 règle 5). Règle d'ordre : les Z d'une même source sont inclus **dans l'ordre de leur numéro**, chacun une seule fois.
- Conséquence assumée : le CA d'une clôture d'établissement est celui des Z **reçus** ; le CA « par date d'opération » reste exactement reconstituable (ventilation `rattrapage` par date d'origine dans chaque clôture, et Z de source).

### 4.4 Clôtures mensuelles et d'exercice

| Clôture | Périmètre | Agrège | Déclenchement | Signataire |
|---|---|---|---|---|
| **M-source** | `SOURCE` | tous les Z de la source dont la `date_metier` est dans le mois civil | automatiquement **juste après le Z du dernier jour d'activité du mois**, ou au premier Z / à la première action du mois suivant (en cascade avant toute vente) | clés de la source |
| **A-source** | `SOURCE` | les M-source de l'exercice | juste après la M-source du dernier mois de l'exercice | clés de la source |
| **M-etab** | `ETABLISSEMENT` | les J-etab émises dans le mois (date de la J-etab) | après la J-etab du dernier jour du mois (donc à l'échéance J+1 12:00 au plus tard) | `SRV-<etab>` |
| **A-etab** | `ETABLISSEMENT` | les M-etab de l'exercice | après la dernière M-etab | `SRV-<etab>` |
| **A-assujetti** | `ASSUJETTI` | les A-etab de l'exercice | après la dernière A-etab ; déclenche l'archive d'exercice (modele § 10) | `SRV-A` |

- **Mois sans activité** : une M-source est quand même produite pour chaque mois civil depuis la mise en service (M « vide », agrégats nuls, perpétuels reportés), en cascade au redémarrage : la continuité des mois est ainsi vérifiable sans trou. Idem pour les M-etab. Pas de limite de rattrapage (leçon TiBillet : rattrapage limité à 12 clôtures par passage).
- **Cumulatives et impératives** (LEG-CLOT-01) : une M exige tous les Z du mois (pour la source) ou toutes les J du mois (pour l'établissement) ; une A exige toutes les M de l'exercice.
- Les mois sont **toujours civils**. L'exercice est un paramètre fiscal versionné (`exercice_version`, § 14) : `id`, `date_debut`, `date_fin`.

### 4.5 Exercice décalé, premier exercice, changement d'exercice

- **Exercice décalé** (ex. 01/07 → 30/06) : la A agrège les M de juillet à juin. Les cumuls « exercice à date » des Z repartent de zéro au premier jour de l'exercice.
- **Fin d'exercice en milieu de mois** : refusée par défaut (la date de fin doit être un dernier jour de mois), car elle couperait une M. Si un cas réel l'exige, la M est scindée en deux M partielles (`date_debut`/`date_fin`) **[décision D-CLO-08]**.
- **Premier exercice** plus long ou plus court qu'un an (création d'entreprise) : accepté (la A couvre toutes ses M). Attention à la contrainte `CHECK (periode_fin − periode_debut ≤ 371)` de `fiscal.archive` (modele § 3.6) et à LNE exig. 11 (« au plus un an ou un exercice ») : un exercice de 18 mois produit soit une archive d'exercice (contrainte à assouplir), soit deux archives **[à vérifier, § 16]**.
- **Changement de date de clôture d'exercice** (décision d'assemblée) : nouvelle version de `exercice_version` (JET `PARAM_FISCAL_MODIFIE`, double validation D-10), **uniquement pour l'exercice en cours ou futur**, jamais pour un exercice dont la A est émise. La nouvelle date de fin doit être postérieure à la dernière journée close. Effet au prochain jour métier (modele § 3.5 règle 5).

### 4.6 Remise à zéro : uniquement au changement de système

| Événement | GT perpétuel de la source | GT perpétuel établissement / assujetti |
|---|---|---|
| Mise à jour logicielle (mineure ou majeure), migration de schéma, rotation de clé, changement de politique crypto | **inchangé** (LEG-CLOT-03, TECH-CLOT-02) | inchangé |
| Remplacement d'un poste (panne, vol, perte, nouvelle source `source_precedente`) | la nouvelle source repart à **0** ; son premier Z porte `report_source_precedente` {source, numéro et hash du dernier Z connu, perpétuels finaux} ; JET `COMPTEURS_REPORT` | **inchangé** (le système central n'a pas changé) |
| Changement de système de caisse (migration depuis un autre logiciel vers celui-ci) | 0 | 0, avec un enregistrement informatif `reprise_systeme_precedent` (GT déclarés par l'ancien logiciel, non vérifiables par nous, signés par un responsable) ; anciens compteurs archivés (BOI § 170) |
| Mode formation | sans effet (bases séparées, § 12) | sans effet |

Aucune commande de « remise à zéro » n'existe dans le logiciel (leçon TiBillet).

---

## 5. Déclenchement et cas limites temporels

### 5.1 Paramètres (fiscaux, versionnés, JET `PARAM_FISCAL_MODIFIE`, effet au jour métier suivant)

| Paramètre | Défaut | Règle de validation |
|---|---|---|
| `fuseau` | `Europe/Paris` | identifiant IANA ; DOM-TOM : fuseau propre |
| `heure_coupure` | 04:00 | interdite dans `[02:00, 03:00[` locales (heures ambiguës ou inexistantes lors des changements d'heure en Europe) |
| `z_auto` | activé | — |
| `heure_z_auto` | = `heure_coupure` | entre la fermeture habituelle et la coupure, ou à la coupure ; même interdiction `[02:00, 03:00[` |
| `delai_report_z_auto` | 15 min, 4 tentatives | si un prérequis manque (§ 6.2) |
| `echeance_etab` | J+1 12:00 | — |
| `rappel_z_manuel` | 30 min avant `heure_z_auto` | LNE exig. 6 : l'utilisateur est informé si la clôture est manuelle |

### 5.2 Modes de déclenchement (`declenchement` dans le canon)

| Valeur | Quand | Opérateur |
|---|---|---|
| `MANUEL` | l'opérateur habilité choisit « Clôturer la journée » (après un X de contrôle et, s'il le souhaite, le comptage de la session) | obligatoire |
| `AUTO_HEURE_FIXE` | à `heure_z_auto` si le poste est allumé et les prérequis remplis | absent (« système ») |
| `SECOURS` | Z non fait pour une journée close **et** une action survient alors que la journée commerciale a changé : démarrage du poste, tentative d'ouvrir une session ou de vendre. Le poste **bloque** l'encaissement, affiche « Journée du JJ/MM non clôturée », et produit le Z après confirmation par un opérateur habilité (ou automatiquement au démarrage si aucune session n'était ouverte) | celui qui confirme, ou absent |
| `CASCADE` | M ou A produite automatiquement à la suite d'un Z | absent |
| `SERVEUR` | clôtures d'établissement et d'assujetti ; Z des postes virtuels web à `heure_z_auto` | absent |
| `GROUPEE` | le back-office demande en un geste le Z de toutes les sources en ligne d'un établissement (grands événements : leçon TiBillet « 40 PV ») ; **chaque poste signe son propre Z**, le serveur ne signe jamais pour un poste | celui qui lance |

Le serveur **ne peut jamais** produire le Z d'un poste physique (il n'a pas ses clés et ne voit pas sa chaîne complète) : un poste injoignable apparaît dans `sources_manquantes[]`, jamais dans un Z « fabriqué ». Différence volontaire avec la clôture automatique serveur de TiBillet, qui clôture globalement le lieu sans signature par poste.

### 5.3 Cas limites

| Cas | Comportement |
|---|---|
| **Journée à cheval sur minuit** | réglé par `heure_coupure` : les ventes de 00:00 à la coupure appartiennent à la veille ; le Z auto se déclenche à la coupure |
| **Vente après la coupure alors que le Z n'est pas fait** (bar encore ouvert) | la vente appartiendrait au jour J+1 : elle est **bloquée** tant que le Z de J n'est pas fait ; Z de secours proposé, puis nouvelle session. La coupure doit donc être réglée après l'heure de fermeture réelle (aide à la configuration) |
| **Commande ouverte** (table de restaurant, panier en attente) au moment du Z | non fiscale tant que non réglée : **reportée** telle quelle sur la journée suivante, jamais effacée (leçon TiBillet : « tout clôturer quand même » effaçait les ventes en pause). Le Z liste le nombre de commandes ouvertes reportées (information non fiscale). Les justificatifs provisoires déjà émis sont des enregistrements de J (comptés) ; le ticket final sera de J+1 |
| **Paiement électronique en cours** ou tentative `INITIEE` sans issue | le Z est **différé** (JET `CLOTURE_DIFFEREE`, motif) jusqu'à résolution (INV-11) ; au-delà des tentatives, alerte bloquante et écran de réconciliation (modele § 6.4) |
| **Poste éteint** à l'heure du Z auto | Z de `SECOURS` au démarrage suivant, **avant** toute autre opération fiscale ; le Z porte la date métier de la journée close, et son horodatage réel |
| **Poste hors ligne** | Z local signé et imprimé normalement ; envoyé à la synchronisation ; inclus dans la J-etab du jour ou en rattrapage. Au-delà du seuil D-05 (72 h sans synchronisation), alerte puis blocage selon la décision D-05 |
| **Changement d'heure** (dernier dimanche de mars / octobre) | la journée commerciale dure 23 h ou 25 h ; tous les calculs de date métier se font en heure locale via la base tz (horodatage stocké en UTC + `tz_min`). Une `heure_z_auto` inexistante (saut de printemps) est reportée au premier instant valide ; une heure ambiguë (automne) prend la **première** occurrence. La coupure est interdite dans la plage à risque (§ 5.1) |
| **Horloge du poste reculée** | une date métier ne peut pas être antérieure ou égale à celle du dernier Z (INV-06) ; plus largement, aucune écriture n'est admise avant l'horodatage du dernier enregistrement de la chaîne au-delà de la tolérance de la politique (INV-INALT-09, TECH-HORO-01) : refus `HORLOGE_RECULEE`, JET `HORLOGE_ANOMALIE {reference: CHAINE, action: BLOCAGE}`, blocage jusqu'à ce que l'horloge dépasse de nouveau ce dernier horodatage ou jusqu'à `HEURE_CORRIGEE` (modele § 6.5) ; jamais de correction automatique des dates |
| **Horloge avancée par erreur** (ex. un an) | les journées « sautées » ne créent pas de Z (pas d'activité) ; mais une vente datée dans le futur clôturerait à tort la journée réelle : la tolérance d'horloge (contrôle NTP à l'ouverture de session, écart serveur > 5 min → `HORLOGE_ANOMALIE`) bloque l'ouverture de session si l'écart dépasse la tolérance de la politique (`tolerance_horloge_s`) **[décision D-CLO-07 : seuil de blocage hors ligne]** ; le dépassement émet `HORLOGE_ANOMALIE {action: BLOCAGE}` (INA § 6.5, J-10) |
| **Mise à jour logicielle** dans la journée | autorisée seulement **journée close** (après Z) ou poste sans session ; le Z porte la `version_logicielle` de son émission, et `moteur_v` (§ 8.2) ; les perpétuels continuent ; JET `MISE_A_JOUR` (processus) puis `VERSION_LOGICIEL` (constat au démarrage) selon INA § 6.4.1 |
| **Changement de taux de TVA** au 1er du mois | les tickets recopient le taux ; le Z ventile par taux rencontré, l'ancien et le nouveau peuvent coexister sur un Z (corrections de tickets antérieurs) |
| **Fin de mois / d'exercice pendant une journée commerciale** | la journée appartient au mois de sa `date_metier` (ex. la nuit du 31 au 1er avant la coupure appartient au 31) |

---

## 6. Atomicité, machine à états et prérequis

### 6.1 Machine à états d'une source (poste)

```text
                 ouvrir session (fond compté)
 ┌───────────┐ ─────────────────────────────► ┌──────────────────┐
 │ JOURNEE   │                                 │ SESSION_OUVERTE  │◄─┐ ventes, mouvements,
 │ OUVERTE   │ ◄───────────────────────────── │                  │──┘ comptages, X
 │ sans sess.│     fermer session (comptage)   └────────┬─────────┘
 └─────┬─────┘                                          │ Z (manuel/auto/secours/groupé)
       │ Z                                              ▼
       │                                       ┌──────────────────┐ prérequis KO
       └─────────────────────────────────────► │ CLOTURE_EN_COURS │──────────► CLOTURE_DIFFEREE
                                               └────────┬─────────┘ (JET, nouvelle tentative)
                                                        │ commit (Z [+ M] [+ A])
                                                        ▼
 changement de journée commerciale             ┌──────────────────┐
 ◄──────────────────────────────────────────── │ JOURNEE_CLOSE    │ ventes interdites
 (nouvelle journée : JOURNEE_OUVERTE)          └──────────────────┘ (INV-06), X/duplicata OK

 JOURNEE_OUVERTE ou SESSION_OUVERTE + journée commerciale changée ──► Z_EN_RETARD
   (aucune vente ni ouverture de session ; seule action : Z de secours)

 Transversal : FORMATION (bascule vers la base formation, § 12) possible depuis
 JOURNEE_OUVERTE ou JOURNEE_CLOSE, jamais avec une vente réelle en cours.
```

L'état est **dérivé** de la chaîne (dernier Z, dernière session, date métier courante), jamais stocké dans une table mutable ; le fichier `technique.db` peut en garder un cache, recalculé au démarrage.

### 6.2 Prérequis d'un Z de source

1. Aucune vente en cours de validation ; aucune `PAIEMENT_TENTATIVE INITIEE` sans issue (INV-11).
2. Signataire disponible (TPM / processus `caisse-signer`) ; espace disque suffisant (le Z reste possible sous la réserve disque, modele § 6.5).
3. Chaîne locale vérifiée depuis le dernier Z (hash, signatures, contiguïté, miroirs INV-INALT-04) : un Z ne scelle jamais une chaîne corrompue ; le contrôle est tracé par `VERIFICATION_INTEGRITE {portee: AVANT_Z}` ; sinon JET `ANOMALIE_INTEGRITE` et état `BLOQUE` de la source (INA § 7.4).
4. Pour `MANUEL` : rôle autorisé.
5. Source hors état `BLOQUE` et JET inscriptible : l'échec d'écriture du JET **bloque la clôture** comme toute opération sensible (INA § 7.2, TECH-JET-02) ; il n'existe pas de clôture « sans trace ».

### 6.3 Transaction du Z (poste, SQLite `BEGIN IMMEDIATE`)

```text
cloturer_journee(source, declenchement, operateur?):
  1. BEGIN IMMEDIATE                                 -- verrou d'écriture unique
  2. contrôle des prérequis 6.2 ; lecture tête de chaîne, dernier Z (prec), date métier d
  3. si session ouverte : écrire SESSION_FERMETURE {comptage_effectue: false, motif: "Z"} (scellée)
     puis son miroir JET SESSION_FERMEE {forcee_par_z: true}   -- INA § 6.3 (I-INA-21)
  4. intervalle = [prec.seq_fin + 1, tete.seq]       -- tete inclut la fermeture forcée et son miroir
     enrs ← read_range(intervalle) ; re-vérification hash + signatures (contrôle 6.2.3)
  5. ag ← agreger(enrs, d, mode)                      -- moteur unique, pur
     z  ← cloturer(prec, ag, contexte)                -- calcule GT, perpétuels, cumuls, Merkle
     contrôle des invariants INV-CLO-01..10 sur z (auto-vérification avant scellement)
  6. canon ← canonicalise_v1(z) ; h ← hash ; sigs ← signer(TBS(h), [ML-DSA-87, ECDSA-P384])
  7. allocate(CLOTURE) puis INSERT enregistrement, signature ×2, cloture, cloture_ventilation, cloture_plage
                                                     -- allocation dans la transaction (INA § 5.4)
  8. si dernier jour d'activité du mois (ou cascade différée) : M-source (étapes 5-7, mêmes règles)
     si dernier mois de l'exercice : A-source
  9. JET CLOTURE_EFFECTUEE {refs des clôtures créées}   -- miroir unique de la cascade (INA § 6.3)
 10. COMMIT (synchronous=FULL)
 11. après COMMIT seulement : impression du Z (puis IMPRESSION ORIGINAL ou ECHEC_IMPRESSION),
     notification du synchroniseur
```

- **Tout ou rien** : un échec à n'importe quelle étape annule tout (pas de Z partiel, pas de M sans Z) ; le poste reste en `CLOTURE_EN_COURS` → `CLOTURE_DIFFEREE` et inscrit `CLOTURE_ECHEC` dans une transaction séparée (ou dans le fichier d'incidents, modele § 6.3).
- La M et la A **dans la même transaction** que le Z qui les déclenche évitent un état « Z fait, M manquante ». Si la cascade ne peut pas être faite (ex. poste éteint le 31 au soir après le Z), elle est rejouée en tête de la journée suivante, avant toute vente.
- Les enregistrements des étapes 8-9 (M, A, JET) se trouvent **après** l'intervalle du Z : ils appartiennent à l'intervalle du Z suivant (INV-06 les exempte, § 16).
- Côté serveur, les clôtures d'établissement suivent le même schéma dans **une transaction PostgreSQL** sous le verrou de ligne `fiscal.verrouiller_tete('SRV-<etab>')` (`SELECT … FOR UPDATE` sur `fiscal.tete_chaine`, isolement `READ COMMITTED`, `lock_timeout`) et non plus sous `pg_advisory_xact_lock` ; ordre de verrouillage `SRV-<etab>` → `SRV-A` pour la cascade d'assujetti ; signature par le HSM (INA § 2.5, § 5.5 ; report I-INA-21, qui dépend de **D-INA-01**, option par défaut proposée : registre monotone, ADR 0002).

---
## 7. Invariants vérifiables

Vérifiés **à trois endroits** avec le même code : (1) auto-vérification avant scellement (poste et serveur), (2) ingestion serveur, (3) `tilo-verify` (y compris sur archive, sans base). Les identifiants `INV-CLO-*` complètent INV-01 à INV-11 de modele-stockage § 6.1 et sont eux-mêmes complétés par INV-INALT-01 à 16 (INA § 9.2), notamment INV-INALT-04 (miroirs JET) et INV-INALT-05 (contre-passations).

| ID | Invariant | Lien |
|---|---|---|
| INV-CLO-01 | **Z = Σ enregistrements** : les agrégats du Z sont égaux à `agreger(enregistrements de [seq_debut, seq_fin])` recalculé avec la version du moteur `moteur_v` déclarée | LEG-CLOT-02, INV-04 |
| INV-CLO-02 | **Couverture contiguë** : `seq_debut(Z_k) = seq(Z_{k−1}) + 1` (1 pour le premier), `seq_fin(Z_k) = seq(Z_k) − 1` ; les enregistrements de cascade (M, A, JET `CLOTURE_EFFECTUEE`) émis après `Z_{k−1}`, immédiatement ou en différé (§ 4.4), appartiennent à la couverture de `Z_k` (§ 6.3) ; une couverture ne contient jamais de clôture J ; aucun enregistrement hors Z une fois le Z suivant émis (précisé le 2026-12-19, clôture différée) | INV-07 |
| INV-CLO-03 | `hash_fin` = hash de `seq_fin` ; `merkle_racine` = MTH des hashes de l'intervalle ; `plages num_doc` par type = min/max des `num_doc` de l'intervalle, contiguës d'un Z à l'autre | INV-02, modele § 4.4 |
| INV-CLO-04 | **Récurrence du perpétuel** : `perpetuel(C_k) = perpetuel(C_{k−1}) + gt_periode(C_k)` pour chaque composante (ttc, ht, tva, ventes, annulations, retours, nb_tickets) ; `abs_ttc(C_k) = abs_ttc(C_{k−1}) + Σ \|ttc ticket\|` ; pour la première clôture d'un périmètre : `perpetuel = gt_periode` (le `report` éventuel est informatif et n'entre pas dans le cumul, § 4.6) | INV-08, LEG-CLOT-03 |
| INV-CLO-05 | `abs_ttc ≥ \|ttc\|` ; `abs_ttc`, `ventes_ttc`, `nb_tickets` non décroissants ; `annulations_ttc`, `retours_ttc` non croissants ; `ttc = ht + tva` à chaque niveau ; `Σ tva[].ttc = ca.ttc` | |
| INV-CLO-06 | **Moyens** : `Σ reglements[].net = ca.ttc + Σ hors_ca[].ttc` ; `net = encaisse − rendu` par moyen | INV-04 |
| INV-CLO-07 | **Hiérarchie** : `agrégats(M) = Σ agrégats(Z inclus)`, `agrégats(A) = Σ agrégats(M inclus)`, `agrégats(J-etab) = Σ agrégats(Z inclus)` — additivité composante par composante, ventilations comprises (fusion par clé) | LEG-CLOT-01 |
| INV-CLO-08 | **Complétude** : une M-source inclut **tous** les Z de la source de date métier dans le mois et eux seuls, dans l'ordre des numéros ; une A inclut toutes les M de l'exercice ; mois consécutifs sans trou depuis la mise en service | LEG-CLOT-01 |
| INV-CLO-09 | **Unicité d'inclusion** : chaque Z de source est inclus dans exactement une J-etab (une fois synchronisé), dans l'ordre de ses numéros ; à tout instant, `perpetuel(J-etab_n) = Σ_sources perpetuel(dernier Z inclus de la source)`, la somme portant sur toutes les sources ayant appartenu à l'établissement (remplacées comprises) | § 4.3 |
| INV-CLO-10 | **Cumuls à date** : `mois_a_date(Z_k) = (même mois que Z_{k−1} ? mois_a_date(Z_{k−1}) : 0) + gt_periode(Z_k)` ; idem exercice ; `exercice_a_date` du dernier Z de l'exercice = `gt_periode(A-source)` | |
| INV-CLO-11 | **Chaîne des clôtures** : `precedente` = (seq, numéro, hash) de la clôture précédente du **même niveau et même périmètre** ; numéros `num_doc` CLOTURE contigus par source (tous niveaux confondus) et numéros par niveau (`numero_niveau`) contigus | INV-02 |
| INV-CLO-12 | **Période close** : aucun enregistrement de date métier ≤ date du dernier Z hormis JET, IMPRESSION, CLOTURE (cascade) ; l'exemption JET couvre les miroirs émis dans la transaction du Z (`SESSION_FERMEE` de la fermeture forcée, `CLOTURE_EFFECTUEE`) (I-INA-24) | INV-06, LEG-CLOT-05 |
| INV-CLO-13 | **Séparation des modes** : une clôture réelle n'agrège que des enregistrements `mode = REEL` sous politique réelle ; aucune clé, source, politique ou étiquette de domaine formation dans la base réelle (et réciproquement) | INV-10, LEG-SECU-04 |
| INV-CLO-14 | **Sessions** : toute session ouverte dans l'intervalle est fermée dans l'intervalle (par l'opérateur ou par le Z) ; les attendus de session recalculés = ceux stockés | modele § 8.2 |
| INV-CLO-15 | **Unicité** : au plus un Z par (source, date métier) ; au plus une clôture par (cible, niveau, période) hors J-etab de rattrapage | UNIQUE du schéma |
| INV-CLO-16 | **Contre-preuve X/Z** : sur un même intervalle, le rapport X et le Z ont des agrégats identiques (leçon TiBillet : « le Z fige exactement le X qui le précède ») | test |

Toute violation → JET `ANOMALIE_INTEGRITE` (serveur) avec l'identifiant d'invariant, **aucune correction automatique**.

---

## 8. Contenu canonique de l'enregistrement CLOTURE

### 8.1 Principes

- Structure Rust dédiée `ClotureCanonV1` (`#[serde(deny_unknown_fields)]`), sérialisée en JCS selon `canon_v = 1` (modele § 4.1) : entiers uniquement (centimes, points de base, compteurs), pas de `null` (champ absent = omis), chaînes NFC, énumérations en majuscules, hexadécimal minuscule pour les hashes.
- Les agrégats sont **stockés** (données élémentaires figées à l'émission) **et** recalculables (INV-CLO-01/07) ; le hash porte sur la valeur stockée.
- Une clôture est **autoportante** : elle recopie l'identité de l'établissement et les paramètres utilisés (coupure, exercice), pour rester lisible sans le référentiel.

### 8.2 Champs

| Champ | Type canonique | J-source | M/A-source | J/M/A-etab, A-assujetti | Remarque |
|---|---|---|---|---|---|
| `t`, `v` | `"CLOTURE"`, `1` | ✔ | ✔ | ✔ | |
| `mode` | `"REEL"` \| `"FORMATION"` | ✔ | ✔ | ✔ | `FORMATION` n'existe que dans la base formation |
| `regime` | `"FR-286-3BIS"` | ✔ | ✔ | ✔ | `RegimeFiscal::id` (modele § 12.2) |
| `niveau` | `"J"` \| `"M"` \| `"A"` | ✔ | ✔ | ✔ | = colonne `periode` |
| `perimetre` | `"SOURCE"` \| `"ETABLISSEMENT"` \| `"ASSUJETTI"` | ✔ | ✔ | ✔ | |
| `cible` | `{siren, siret?, etab_id?, source_id?}` | ✔ | ✔ | ✔ | |
| `etablissement` | `{siren, siret, nom, adresse}` | ✔ | ✔ | ✔ (sauf assujetti : raison sociale) | autoportance |
| `numero_niveau` | entier ≥ 1 | ✔ | ✔ | ✔ | n° de Z / de M / de A **par niveau** (affiché « Z n° 412 ») ; `num_doc` de l'en-tête reste le compteur CLOTURE tous niveaux |
| `date_debut`, `date_fin` | `YYYY-MM-DD` | = journée | mois / exercice | journée, mois, exercice | |
| `exercice` | `{id, debut, fin}` | ✔ | ✔ | ✔ | recopie de `exercice_version` |
| `parametres` | `{fuseau, heure_coupure, version_param}` | ✔ | — | ✔ (J) | |
| `declenchement` | énumération § 5.2 | ✔ | `CASCADE` | `SERVEUR` | |
| `operateur` | `{id, nom_affiche}` | si manuel / secours confirmé | — | si déclenché par un humain | D-09 |
| `horodatage`, `tz_min` | RFC 3339 ms UTC, entier | ✔ | ✔ | ✔ | instant réel d'émission |
| `moteur_v` | entier | ✔ | ✔ | ✔ | **version du moteur de totaux** : le vérificateur garde toutes les versions et recalcule avec celle-ci (une correction de bogue ne rend pas les anciens Z « faux ») |
| `couverture` | `{seq_debut, seq_fin, prev_hash_debut, hash_fin, nb_enregistrements, plages:[{type_enr, de, a}], merkle_racine}` | ✔ | — | — | intervalle de la chaîne |
| `inclusions` | `[{source_id, seq, niveau, numero_niveau, date_debut, date_fin, hash, rattrapage?}]`, `merkle_racine` | — | ✔ | ✔ | ordre : (source_id, numero) |
| `sources_attendues`, `sources_manquantes` | `[source_id]`, `[{source_id, motif}]` | — | — | J-etab | motif : `HORS_LIGNE`, `ETEINTE`, `RETIREE`, `INCONNU` |
| `sessions` | `[{ouverture_seq, fermeture_seq, forcee, operateur_id}]` | ✔ | — | — | |
| `compteurs` | objet d'entiers : `tickets:{VENTE, ANNULATION, RETOUR}`, `notes`, `factures`, `justificatifs_provisoires`, `duplicatas`, `envois_electroniques`, `echecs_impression`, `tiroir_sans_vente`, `lignes_supprimees`, `ventes_abandonnees`, `tentatives_refusees`, `tentatives_annulees`, `tickets_hors_ligne`, `corrections_periodes_anterieures`, `commandes_ouvertes_reportees` ; **ajoutés le 2026-12-18 (I-INA-22)** : `corrections_par_type:{ANNULATION_TOTALE, RETOUR_PARTIEL, RETOUR_ECHANGE, CORRECTION_REGLEMENT, REEMISSION}` (chacun `{nb, ttc}`), `prix_modifies`, `remises_seuil`, `ventes_abandonnees_ttc` (montant indicatif, hors CA) ; `retours_excedentaires` (clôtures d'établissement seulement) | ✔ | Σ | Σ (+ `retours_excedentaires`) | aucun n'entre dans le CA ni le GT ; présents même à 0 |
| `ca` | `{ht, tva, ttc}` | ✔ | ✔ | ✔ | CA signé de la période |
| `tva` | `[{taux_bp, base_ht, tva, ttc, nb_lignes}]` trié par `taux_bp` | ✔ | ✔ | ✔ | un élément par taux rencontré, taux 0 compris |
| `natures` | `[{nature, nb, ht, tva, ttc}]` | ✔ | ✔ | ✔ | `VENTE`, `ANNULATION`, `RETOUR` |
| `remises` | `{lignes_ttc, globales_ttc}` | ✔ | ✔ | ✔ | informatif (déjà inclus dans le CA) |
| `hors_ca` | `[{regime, nb, ttc}]` | si D-CLO-04 | | | |
| `reglements` | `[{moyen, nb, encaisse, rendu, net}]` trié par `moyen` | ✔ | ✔ | ✔ | tous les moyens rencontrés |
| `especes` | `{fond_ouverture, encaisse_net, apports, prelevements, depenses, transferts, attendu, compte?, ecart?}` | ✔ | Σ des mouvements | Σ | `compte`/`ecart` omis si comptage non effectué |
| `gt_periode` | `{ht, tva, ttc}` | ✔ | ✔ | ✔ | = `ca` (champ explicite exigé par BOI § 170) |
| `cumuls_a_date` | `{mois:{ht,ttc}, exercice:{ht,ttc}}` | ✔ | `{exercice}` (M) | ✔ (J), `{exercice}` (M) | |
| `rattrapage` | `[{date_origine, nb_z, ttc}]` | — | — | J-etab | ventilation des Z tardifs |
| `perpetuel` | `{ttc, ht, tva, abs_ttc, ventes_ttc, annulations_ttc, retours_ttc, nb_tickets, mise_en_service}` | ✔ | ✔ | ✔ | jamais remis à zéro |
| `report` | `{nature: "SOURCE_PRECEDENTE"\|"SYSTEME_PRECEDENT", ref?, perpetuel:{…}, declare_par?}` | 1re clôture seulement | | | § 4.6 |
| `precedente` | `{seq, numero_niveau, hash}` | ✔ (sauf 1re) | ✔ | ✔ | même niveau, même périmètre |
| `referentiel_hash` | hex | ✔ | — | — | jeu de référentiel en vigueur (modele § 3.5) |
| `version_logicielle` | `semver+build_hash` | ✔ | ✔ | ✔ | CLAUDE.md règle 10 |

Champs de l'en-tête (modele § 3.3), non répétés : `source_id`, `seq`, `type_enr = CLOTURE`, `num_doc`, `hash_alg`, `canon_v`, `politique_id`, `prev_hash`, `prev_type_hash` (= hash de la clôture précédente de la source, tous niveaux).

### 8.3 Exemple (Z de source, extrait, JCS)

```json
{"ca":{"ht":152840,"ttc":179566,"tva":26726},
 "compteurs":{"duplicatas":1,"tickets":{"ANNULATION":1,"RETOUR":0,"VENTE":87},"tiroir_sans_vente":2},
 "couverture":{"hash_fin":"9c1e…","merkle_racine":"41aa…","nb_enregistrements":131,
   "plages":[{"a":4187,"de":4100,"type_enr":"TICKET"}],"seq_debut":10231,"seq_fin":10361},
 "cumuls_a_date":{"exercice":{"ht":20114500,"ttc":23998870},"mois":{"ht":2415210,"ttc":2880455}},
 "date_debut":"2027-03-14","date_fin":"2027-03-14","declenchement":"MANUEL",
 "gt_periode":{"ht":152840,"ttc":179566,"tva":26726},
 "moteur_v":1,"mode":"REEL","niveau":"J","numero_niveau":73,"perimetre":"SOURCE",
 "perpetuel":{"abs_ttc":24412320,"annulations_ttc":-201450,"ht":20114500,"mise_en_service":"2027-01-02",
   "nb_tickets":6342,"retours_ttc":-11000,"ttc":23998870,"tva":3884370,"ventes_ttc":24211320},
 "reglements":[{"encaisse":64000,"moyen":"CB","nb":41,"net":64000,"rendu":0},
               {"encaisse":121566,"moyen":"ESPECES","nb":46,"net":115566,"rendu":6000}],
 "t":"CLOTURE",
 "tva":[{"base_ht":9479,"nb_lignes":22,"taux_bp":550,"ttc":10000,"tva":521},
        {"base_ht":143361,"nb_lignes":160,"taux_bp":2000,"ttc":169566,"tva":26205}],
 "v":1}
```

(Valeurs fictives ; les clés sont triées par JCS ; le premier Z de l'exercice n'est pas montré.)

---

## 9. Signature, horodatage, contrôle à l'ingestion

- **Signature** : une clôture est un enregistrement fiscal comme un autre : chaînage SHA-512 (cadre `FR-TILO/ENR/1`), **double signature parallèle ML-DSA-87 + ECDSA P-384** sur le TBS (modele § 4.3), politique `POL-FR-2027-1`. Signataires : clés de la source pour J/M/A-source ; HSM `SRV-<etab>` / `SRV-A` pour les clôtures serveur ; jamais de signature dégradée (HSM indisponible → clôture serveur différée, JET).
- **Contre-signature** : un Z de poste est couvert par le `LOT_INGESTION` qui le reçoit (heure serveur, racine Merkle du lot ; modele § 7.4).
- **Date certaine** : l'**ancrage quotidien** RFC 3161 inclut le hash de chaque clôture du jour (modele § 4.4). Les clôtures **A** (source, établissement, assujetti) reçoivent en plus un **jeton RFC 3161 dédié** (empreinte SHA-512), conservé dans l'archive et couvert par les Evidence Records RFC 4998 (**proposition, § 16**).
- **Recalcul à l'ingestion** : le serveur recalcule chaque Z reçu avec le moteur `moteur_v` déclaré (INV-CLO-01 à 06, 11, 12, 14) **avant** de l'accepter. Un Z incohérent mais correctement signé révèle un logiciel altéré ou un bogue : le lot va en quarantaine (`422`), la source est bloquée, JET `ANOMALIE_INTEGRITE` (modele § 7.2-7.3). Le serveur ne « corrige » jamais un Z.

---

## 10. Ticket Z imprimé et rapport X

### 10.1 Mentions du Z imprimé (ESC/POS, rendu depuis le canon signé)

1. En-tête : **« TICKET Z — CLÔTURE JOURNALIÈRE N° 73 »** (ou « CLÔTURE MENSUELLE / D'EXERCICE »), identifiant `<etab>-<poste>-Z<numero_niveau>` (`M…`, `A…` ; établissement : `<etab>-SRV-Z…` ; INA § 5.3, format proposé **D-INA-10**), raison sociale, adresse, SIRET, n° de TVA intracommunautaire **[à vérifier : obligatoire sur un Z ?]**, poste (`P-…` et libellé).
2. Journée commerciale, période couverte, horodatage d'émission, **déclenchement** (« Clôture manuelle par … », « Clôture automatique », « Clôture de secours (journée non clôturée) »), sessions couvertes (dont fermées d'office).
3. Plage des tickets (premier et dernier n°), nombre d'enregistrements, plage de séquences.
4. CA : **HT, TVA, TTC** ; **tableau par taux** (base HT, TVA, TTC) ; par nature (ventes, annulations, retours), remises ; dont corrections de périodes antérieures.
5. **Moyens de paiement** : nombre, encaissé, rendu, net, pour **chaque** moyen ; total encaissé.
6. **Espèces** : fond, encaissé net, apports, prélèvements, dépenses, attendu, compté, écart (ou « comptage non effectué »).
7. Compteurs : tickets, notes, factures, provisoires, duplicatas, tiroir sans vente, lignes supprimées, ventes abandonnées, paiements refusés, tickets hors ligne.
8. **GT de la période**, cumuls **mois à date** et **exercice à date**.
9. **GT perpétuel** (TTC, HT) et **GT perpétuel absolu** ; date de mise en service.
10. Z précédent (n°, 16 premiers caractères hexadécimaux de son hash).
11. Version logicielle, politique, 16 premiers caractères du hash du Z, **QR code** (`source_id`, `seq`, hash complet) vérifiable avec `tilo-verify` (modele § 8.5).
12. Mention de certification ou d'attestation (LNE exig. 9 : « Système de caisse certifié … ») selon la voie D-14.
13. Si le poste est hors ligne : « Émis hors ligne — non encore transmis ».

Réimpression (I-INA-26, règles d'INA § 8.2) : enregistrement `IMPRESSION DUPLICATA` + miroir JET `DUPLICATA`, scellés **avant** le rendu ; rendu exclusivement depuis le canon scellé du Z (`ClotureCanonV1`) ; mentions **« DUPLICATA n° k »** en tête et en pied (double hauteur, répétée entre les blocs sur thermique), « Réimprimé le … par … — poste … », « Original n° … émis le … », identifiant d'impression `<etab>-<poste>-I<num_doc>` ; motif obligatoire (liste fermée) ; rang `k` par (document, source émettrice) **[D-INA-07]** ; responsable requis dès le 2ᵉ duplicata **[D-INA-06]** (LEG-TICKET-04). L'impression papier n'est pas obligatoire (BOI § 155) : le Z peut être seulement affiché et envoyé (`ENVOI_ELECTRONIQUE`), toujours tracé. Écran du Z réduit à « Imprimer un duplicata » et « Fermer » (leçon TiBillet).

### 10.2 Les clôtures serveur

Consultables et imprimables (PDF) depuis le back-office avec les mêmes mentions, plus la liste des Z inclus, les sources manquantes et les rattrapages.

### 10.3 Rapport X (non fiscal)

- Même moteur, même mise en page, sur l'intervalle ouvert `[seq_fin(dernier Z) + 1, tête]` ; variantes : par session, par opérateur, par poste ou par établissement (back-office, en lisant les clôtures et les tickets via le moteur).
- Titre imprimé : **« RAPPORT X — NON FISCAL — NE VAUT PAS CLÔTURE »**, heure du calcul, tête de chaîne couverte.
- Pas d'enregistrement fiscal ; chaque impression ou affichage d'un X sur un poste inscrit au JET `RAPPORT_X {seq_fin_couvert, ca_ttc, sha512_contenu}` : la consultation est tracée et le Z suivant peut être comparé (INV-CLO-16). Remplace l'astuce « lancer puis annuler la clôture » de Pastèque.

---

## 11. Immutabilité, corrections post-clôture, conservation après purge

1. **Pas de réouverture** : une clôture est un enregistrement scellé ; aucune API, aucun rôle, aucun « mode maintenance » ne permet de la rouvrir ou de la recalculer (leçon Dolibarr : réouverture sans trace ; CLAUDE.md interdits). LEG-CLOT-05.
2. **Correction après Z** = écriture nouvelle dans la **période ouverte** (`ANNULATION`, `RETOUR`, annulation + ré-émission), avec `ref` vers l'original et motif ; elle apparaît dans le Z suivant (rubrique « corrections de périodes antérieures »). La période close n'est jamais touchée.
3. **Écart de caisse découvert après le Z** : pas de modification de la session close ; mention au comptage d'ouverture de la session suivante (motif), ou mouvement d'espèces motivé.
4. **Clôture erronée** (bogue du moteur détecté plus tard) : la clôture reste ; le vérificateur la signale (avec la version `moteur_v`) ; un JET `ANOMALIE_INTEGRITE` signé par un responsable documente l'écart ; la nouvelle version du logiciel corrige les clôtures **futures**. Jamais de « Z rectificatif » qui remplacerait l'ancien.
5. **Conservation en ligne après purge** (BOI § 170, § 260 ; LEG-CLOT-04, LEG-ARCH-07) : les enregistrements `CLOTURE` (classe `TRACE`), les tables `cloture`, `cloture_ventilation`, `cloture_inclusion`, `cloture_plage`, `cloture_source_manquante`, `referentiel.exercice_version`, le squelette `chaine_index` et les registres monotones `tete_chaine` / `tete_compteur` (INA § 2.5, report I-INA-31) ne sont **jamais** purgés ; les miroirs JET (`SESSION_FERMEE`, `CONTRE_PASSATION`, `DUPLICATA`, `CLOTURE_EFFECTUEE`…) restent en ligne après la purge des enregistrements `TRANSACTION` qu'ils reflètent (AR § 15, report I-INA-30). Après purge des tickets d'un exercice, le back-office affiche toujours les Z, M, A et les GT ; `tilo-verify` vérifie la chaîne des clôtures en ligne et, avec l'archive, l'inclusion de chaque ticket (preuve Merkle Z → ticket).
6. **Durée** : clôtures en ligne pour toute la vie de la base (au moins 10 ans après la fin de l'exercice, LEG-CONS-01) ; dans les archives d'exercice WORM jusqu'à `retain_until` (fin d'exercice + 11 ans, modele § 10.3, AR § 12.3).

---
## 12. Mode formation (séparation des environnements)

Le mode formation **est** le « mode école » de modele-stockage § 9 : cette section en précise l'application aux clôtures, aux mentions et à la numérotation. Exigences : LEG-SECU-04 (BOI § 150), LEG-DATA-02 (BOI § 50), TECH-ECOLE-01, LNE exig. 5.

### 12.1 Isolation par construction (rappel et compléments)

| Aspect | Réalisation |
|---|---|
| Stockage | fichier SQLite distinct sur le poste (`ecole-<source>.db`, même schéma et mêmes protections que le fichier fiscal, INA § 2.2) ; base PostgreSQL distincte `caisse_<siren>_ecole` côté serveur, rôles distincts ; aucune table, vue ni requête croisée (modele § 9) |
| Sources et numérotation | sources **`F-<etab>-<poste>`** (proposition : remplace `E-*`, § 16 ; décision **D-CLO-10** ouverte, option par défaut `F-` déjà appliquée par INA § 5.3 et § 5.11 et par AR § 4.3), jamais réutilisées en réel ; chaîne, `seq` et `num_doc` propres ; n° imprimé **`F-<etab>-<poste>-<num_doc>`** ; Z « **F-Z n° k** » |
| Clés | paires ML-DSA-87 + ECDSA P-384 distinctes, émises par les racines **ÉCOLE** (`pki = ECOLE_PQ / ECOLE_CL`) ; protection logicielle simple |
| Domaine | étiquettes `FR-TILO-ECOLE/…` : un enregistrement formation ne peut jamais être valide dans une chaîne réelle |
| Politique | `POL-FR-ECOLE-2027-1` (`"ecole": true`) ; le vérificateur réel rejette toute racine, politique ou étiquette école (INV-10, INV-CLO-13) |
| Canon | `"mode":"FORMATION"` dans **chaque** enregistrement (ticket, Z…) — valeur affichée ; la valeur technique `ECOLE` du modèle est renommée `FORMATION` (§ 16) |
| Sécurisation | **même** moteur, mêmes contrôles, mêmes signatures et clôtures J/M/A que le réel (LEG-SECU-04 : opérations fictives sécurisées) ; GT et perpétuels **propres à la base formation** |
| Type Rust | `Mode` est un **paramètre de type** (`Reel` / `Formation`) : `agreger::<Reel>` n'accepte que des `SealedRecord<Reel>`, qui ne se construisent qu'après vérification sous une politique réelle ; un `GrandTotal<Formation>` ne peut pas être additionné à un `GrandTotal<Reel>` (erreur de compilation) |

### 12.2 Mentions (écran et justificatifs)

- **Écran** : bandeau permanent, couleur distincte, texte « **FORMATION — AUCUNE VENTE RÉELLE** », non masquable, plus fond d'écran différencié ; nom de l'opérateur visible (LNE exig. 5).
- **Tickets, notes, factures, Z, X, duplicatas, envois électroniques** (tous formats, y compris PDF et courriel : leçon TiBillet, mention absente de certains formats) :
  - en tête **et** en pied, en double hauteur : **« FORMATION - NE PAS ENCAISSER »** ;
  - entre chaque bloc (et au plus toutes les 5 lignes d'articles) : « *** SIMULATION – FACTICE *** » (les imprimantes thermiques n'ont pas de vrai filigrane : la répétition en tient lieu, LNE « dummy/simulation » en fond) ;
  - numéro `F-…`, opérateur, responsable ayant autorisé la session de formation ;
  - **pas** de mention de certification, pas de QR de vérification réel (le QR, s'il existe, porte le préfixe `F-` et renvoie vers une vérification formation).
- La mention du modèle (« SIMULATION — FACTICE — NE PAS REMETTRE AU CLIENT ») est **remplacée** par cette combinaison (§ 16).

### 12.3 Entrée, sortie, périphériques

- Entrée : opérateur + responsable habilité ; uniquement depuis `JOURNEE_OUVERTE` sans vente réelle en cours, ou `JOURNEE_CLOSE`. JET **réel** `ENTREE_ECOLE {operateur, responsable, source_formation}` (libellé affiché « Entrée dans le mode formation » ; codes conservés, INA § 6.5 J-09 ; l'entrée et la sortie consomment chacune un `num_doc(JET)` réel, INA § 5.11) puis bascule de base ; sortie : JET réel `SORTIE_ECOLE {nb_tickets_formation, tete_formation}`. La session réelle éventuellement ouverte est **suspendue** (aucune vente réelle pendant la formation) mais pas fermée.
- Tiroir : non ouvert (D-12) ; TPE : mode test seulement, sinon moyens « CB SIMULÉE / ESPÈCES SIMULÉES » ; aucun envoi e-reporting ni comptable.
- Z formation : déclenché manuellement ou à la sortie du mode ; jamais imposé à l'heure fixe réelle ; il ne bloque ni n'est bloqué par le Z réel.

### 12.4 Conservation des données formation

BOI § 50 vise aussi les données du mode école (LEG-DATA-02). Le modèle propose 1 an (D-12). **Proposition** : conservation et archivage annuels identiques au réel (10 ans), en archives séparées `archive-ecole-…` (coût négligeable), pour ne pas contredire LEG-DATA-02 / LEG-CONS-01 **[à vérifier : durée exigée pour les données école ; décision D-CLO-09]**. Dans l'attente de la décision, archivage.md § 4.3 applique l'option par défaut (10 ans, série d'archives `ecole-` distincte, rétention identique au réel) : c'est la règle la plus stricte au regard de LEG-DATA-02 / LEG-CONS-01. Jamais de commande de remise à zéro : une nouvelle base formation peut être ouverte par exercice, chaînée sur la précédente (comme les segments du poste, modele § 3.7).

---

## 13. Événements JET liés

**Catalogue normatif** (révision du 2026-12-18) : la liste fermée et versionnée des codes JET (`code_v = 1`) est celle d'INA § 6.4. Les codes ajoutés par ce document y figurent sans changement de sens (§ 6.4.10 pour `CLOTURE_*` et `COMPTEURS_REPORT`, § 6.4.5 pour `RAPPORT_X`, § 6.4.6 pour `EXERCICE_DEFINI` ; report I-INA-25). En cas de divergence, le catalogue fait foi ; les champs communs (`operateur`, `responsable`, `session`, `refs`, `version_logicielle`) ne sont pas répétés dans `details` (INA § 6.2).

Codes existants utilisés : `ENTREE_ECOLE`, `SORTIE_ECOLE`, `PARAM_FISCAL_MODIFIE`, `HEURE_CORRIGEE`, `HORLOGE_ANOMALIE`, `ANOMALIE_INTEGRITE`, `ECHEC_ECRITURE_JOURNAL`, `VERSION_LOGICIEL`, `MISE_A_JOUR`, `TIROIR_SANS_VENTE`, `LIGNE_SUPPRIMEE`, `VENTE_ABANDONNEE`, `ARCHIVE*`, `PURGE` ; et, depuis la révision du 2026-12-18 (catalogue INA) : `SESSION_FERMEE` (miroir de la fermeture forcée par le Z), `CONTRE_PASSATION`, `DUPLICATA`, `ECHEC_IMPRESSION`, `PRIX_MODIFIE`, `REMISE_SEUIL`, `RETOUR_EXCEDENTAIRE` (compteurs, § 8.2), `VERIFICATION_INTEGRITE` (prérequis § 6.2), `ARCHIVE_DEMANDEE` (déclenchée par la A-assujetti), `PURGE_DEMANDEE`, `ANCRAGE_ECHEC` (date certaine des clôtures, § 9).

Codes **ajoutés** (liste fermée versionnée, § 16) :

| Code | Gravité | Source | Détails canoniques |
|---|---|---|---|
| `CLOTURE_EFFECTUEE` | INFO | source / serveur | `{clotures:[{seq, niveau, numero_niveau, hash}], declenchement}` — rend le JET lisible seul (NF525 attendrait les clôtures dans le JET **[à vérifier]**) |
| `CLOTURE_DIFFEREE` | ALERTE | source / serveur | `{niveau, date_metier, motif: VENTE_EN_COURS \| TENTATIVE_NON_RESOLUE \| SIGNATAIRE \| HSM \| CHAINE_INVALIDE, tentative_n}` |
| `CLOTURE_ECHEC` | CRITIQUE | source / serveur | `{niveau, date_metier, erreur}` (fichier d'incidents si la base refuse l'écriture) |
| `CLOTURE_RAPPEL` | INFO | source | rappel de clôture manuelle affiché (LNE exig. 6) `{heure_z_auto}` |
| `RAPPORT_X` | INFO | source | `{seq_fin_couvert, ca_ttc, sha512_contenu}` (l'opérateur est le champ commun `operateur`, INA § 6.2 ; harmonisé le 2026-12-18) |
| `CLOTURE_ETAB_INCOMPLETE` | ALERTE | `SRV-<etab>` | `{date_metier, sources_manquantes:[{source_id, motif, dernier_seq_connu}]}` |
| `CLOTURE_RATTRAPAGE` | ALERTE | `SRV-<etab>` | `{z:{source_id, seq, date_origine}, cloture_etab_seq}` |
| `CLOTURE_GROUPEE_DEMANDEE` | INFO | `SRV-<etab>` | `{sources_contactees, reponses}` (opérateur : champ commun) |
| `COMPTEURS_REPORT` | ALERTE | nouvelle source / serveur | `{nature, source_precedente?, perpetuel_reporte, declare_par}` (§ 4.6) |
| `EXERCICE_DEFINI` | INFO | `SRV-A` | `{exercice_id, debut, fin, version}` (en plus de `PARAM_FISCAL_MODIFIE`) |

---

## 14. Schéma SQL complémentaire (PostgreSQL + SQLite)

Mêmes règles que modele-stockage § 3.6-3.7 : projections append-only insérées dans la transaction de l'enregistrement `CLOTURE`, triggers `fiscal.interdit()` (PG) et `RAISE(ABORT)` (SQLite), aucun `UPDATE`/`DELETE`, jamais purgées.

### 14.1 PostgreSQL (serveur)

```sql
-- Colonnes ajoutées à fiscal.cloture (table pas encore créée : intégrées directement au DDL de modele § 3.6)
--   numero        : devient numero_niveau (n° par niveau) ; num_doc reste dans chaine_index
ALTER TABLE fiscal.cloture  -- (forme indicative ; en pratique : DDL initial modifié, aucune migration)
  ADD COLUMN mode TEXT NOT NULL DEFAULT 'REEL' CHECK (mode IN ('REEL','FORMATION')),
  ADD COLUMN declenchement TEXT NOT NULL CHECK (declenchement IN
      ('MANUEL','AUTO_HEURE_FIXE','SECOURS','CASCADE','SERVEUR','GROUPEE')),
  ADD COLUMN exercice_id TEXT NOT NULL,
  ADD COLUMN moteur_v SMALLINT NOT NULL CHECK (moteur_v >= 1),
  ADD COLUMN precedente_hash BYTEA CHECK (precedente_hash IS NULL OR octet_length(precedente_hash) = 64),
  ADD COLUMN perpetuel_tva BIGINT NOT NULL,
  ADD COLUMN perpetuel_ventes_ttc BIGINT NOT NULL CHECK (perpetuel_ventes_ttc >= 0),
  ADD COLUMN perpetuel_annulations_ttc BIGINT NOT NULL CHECK (perpetuel_annulations_ttc <= 0),
  ADD COLUMN perpetuel_retours_ttc BIGINT NOT NULL CHECK (perpetuel_retours_ttc <= 0),
  ADD COLUMN perpetuel_nb_tickets BIGINT NOT NULL CHECK (perpetuel_nb_tickets >= 0),
  ADD COLUMN cumul_mois_ht BIGINT, ADD COLUMN cumul_mois_ttc BIGINT,          -- J seulement
  ADD COLUMN cumul_exercice_ht BIGINT, ADD COLUMN cumul_exercice_ttc BIGINT,  -- J et M
  ADD COLUMN total_encaisse_net BIGINT NOT NULL,
  ADD CONSTRAINT ck_cloture_totaux CHECK (total_ttc = total_ht + total_tva),
  ADD CONSTRAINT ck_cloture_perp CHECK (
        perpetuel_abs_ttc >= abs(perpetuel_ttc)
    AND perpetuel_ttc = perpetuel_ventes_ttc + perpetuel_annulations_ttc + perpetuel_retours_ttc
    AND perpetuel_abs_ttc = perpetuel_ventes_ttc - perpetuel_annulations_ttc - perpetuel_retours_ttc),
  ADD CONSTRAINT ck_cloture_couverture CHECK (
        (perimetre = 'SOURCE' AND periode = 'J') = (seq_debut IS NOT NULL AND seq_fin IS NOT NULL AND hash_fin IS NOT NULL));
-- La contrainte UNIQUE (cible, periode, date_debut) du modèle reste valable : une J-etab de rattrapage
-- porte la date de son émission (jour courant), pas la date d'origine des Z tardifs.

-- Axes de ventilation étendus (remplace le CHECK de modele § 3.6)
--   axe IN ('TAUX_TVA','MOYEN','NATURE','SESSION','HORS_CA','ESPECES','COMPTEUR','RATTRAPAGE','CATEGORIE')
--   colonnes ajoutées : encaisse BIGINT, rendu BIGINT (axe MOYEN) ; date_origine DATE (axe RATTRAPAGE)

-- Inclusions (M, A, J-etab, A-assujetti) : une ligne par clôture inférieure incluse
CREATE TABLE fiscal.cloture_inclusion (
  source_id TEXT NOT NULL, seq BIGINT NOT NULL,                 -- clôture englobante
  rang INTEGER NOT NULL CHECK (rang >= 1),                      -- ordre des feuilles Merkle
  inc_source_id TEXT NOT NULL, inc_seq BIGINT NOT NULL,          -- clôture incluse
  inc_hash BYTEA NOT NULL CHECK (octet_length(inc_hash) = 64),
  rattrapage BOOLEAN NOT NULL DEFAULT false,
  niveau_englobant TEXT NOT NULL CHECK (niveau_englobant IN
      ('M_SOURCE','A_SOURCE','J_ETAB','M_ETAB','A_ETAB','A_ASSUJETTI')),  -- recopie, pour l'unicité
  PRIMARY KEY (source_id, seq, rang),
  UNIQUE (source_id, seq, inc_source_id, inc_seq),
  UNIQUE (inc_source_id, inc_seq, niveau_englobant),            -- INV-CLO-08/09 : une seule inclusion par niveau
  FOREIGN KEY (source_id, seq) REFERENCES fiscal.cloture (source_id, seq),
  FOREIGN KEY (inc_source_id, inc_seq) REFERENCES fiscal.cloture (source_id, seq)
);

-- Plages de numéros de documents couvertes par un Z de source
CREATE TABLE fiscal.cloture_plage (
  source_id TEXT NOT NULL, seq BIGINT NOT NULL,
  type_enr TEXT NOT NULL, num_de BIGINT NOT NULL, num_a BIGINT NOT NULL CHECK (num_a >= num_de),
  PRIMARY KEY (source_id, seq, type_enr),
  FOREIGN KEY (source_id, seq) REFERENCES fiscal.cloture (source_id, seq)
);

-- Sources manquantes d'une J-etab
CREATE TABLE fiscal.cloture_source_manquante (
  source_id TEXT NOT NULL, seq BIGINT NOT NULL,
  manquante_source_id TEXT NOT NULL REFERENCES fiscal.source,
  motif TEXT NOT NULL CHECK (motif IN ('HORS_LIGNE','ETEINTE','RETIREE','INCONNU')),
  PRIMARY KEY (source_id, seq, manquante_source_id),
  FOREIGN KEY (source_id, seq) REFERENCES fiscal.cloture (source_id, seq)
);

-- Référentiel versionné : exercices et paramètres de clôture (modele § 3.5, jamais d'UPDATE)
CREATE TABLE referentiel.exercice_version (
  siren TEXT NOT NULL, exercice_id TEXT NOT NULL, version INTEGER NOT NULL CHECK (version >= 1),
  date_debut DATE NOT NULL, date_fin DATE NOT NULL CHECK (date_fin > date_debut),
  valide_depuis TIMESTAMPTZ NOT NULL, auteur TEXT NOT NULL, valideur TEXT NOT NULL,   -- D-10
  jet_source_id TEXT NOT NULL, jet_seq BIGINT NOT NULL,
  PRIMARY KEY (siren, exercice_id, version),
  CHECK (date_fin = (date_trunc('month', date_fin) + interval '1 month - 1 day')::date)  -- D-CLO-08
);
-- parametre_version (existant) porte : fuseau, heure_coupure, heure_z_auto, delai_report_z_auto,
-- echeance_etab, rappel_z_manuel (parametre_version.fiscal = true)

-- Vues de consultation (rôle caisse_lecture), en ligne après purge
CREATE VIEW fiscal.v_gt_courant AS                 -- dernier GT perpétuel par cible et niveau
  SELECT DISTINCT ON (cible, perimetre, periode) cible, perimetre, periode, numero, date_fin,
         perpetuel_ttc, perpetuel_ht, perpetuel_abs_ttc, source_id, seq
  FROM fiscal.cloture ORDER BY cible, perimetre, periode, date_fin DESC, seq DESC;
CREATE VIEW fiscal.v_controle_z AS                 -- recoupement SQL rapide (le contrôle probant est en Rust)
  SELECT c.source_id, c.seq, c.total_ttc AS z_ttc,
         (SELECT coalesce(sum(t.total_ttc),0) FROM fiscal.ticket t
           WHERE t.source_id = c.source_id AND t.seq BETWEEN c.seq_debut AND c.seq_fin) AS tickets_ttc
  FROM fiscal.cloture c WHERE c.perimetre = 'SOURCE' AND c.periode = 'J';
```

Remarques :
- La contrainte `UNIQUE (inc_source_id, inc_seq, niveau_englobant)` garantit qu'un Z n'est inclus qu'une fois dans une M-source et une fois dans une J-etab ; la cohérence de `niveau_englobant` avec la clôture englobante, la complétude et l'ordre sont garantis par le service et vérifiés par `tilo-verify` (la base n'est qu'une barrière supplémentaire).
- La base formation a **le même schéma** (`mode = 'FORMATION'` imposé par un `CHECK` propre à cette base).
- **Protection** : toutes ces tables relèvent de la catégorie A d'INA § 2.2 : `REVOKE UPDATE, DELETE, TRUNCATE, REFERENCES, TRIGGER` explicites sur chaque table et partition, triggers d'interdiction, event triggers DDL, empreinte de schéma (INA § 3.2-3.9). `referentiel.exercice_version` relève de la catégorie B (versions par ajout, trigger `referentiel.exiger_jet`).
- **Compteurs ajoutés par I-INA-22** : stockés dans `cloture_ventilation`, axe `COMPTEUR` (clés `CORRECTION.<type_correction>` avec `nb` et `ttc`, `PRIX_MODIFIE`, `REMISE_SEUIL`, `VENTE_ABANDONNEE` avec `ttc` indicatif, `RETOUR_EXCEDENTAIRE`) : aucune colonne nouvelle, l'axe `COMPTEUR` existe déjà.

### 14.2 SQLite (poste)

```sql
-- Table cloture du modèle (§ 3.7) complétée : niveaux J/M/A de la source uniquement
CREATE TABLE cloture (
  source_id TEXT NOT NULL, seq INTEGER NOT NULL,
  periode TEXT NOT NULL CHECK (periode IN ('J','M','A')),
  numero INTEGER NOT NULL,                       -- numero_niveau
  declenchement TEXT NOT NULL, exercice_id TEXT NOT NULL, moteur_v INTEGER NOT NULL,
  date_debut TEXT NOT NULL, date_fin TEXT NOT NULL,
  seq_debut INTEGER, seq_fin INTEGER, hash_fin BLOB, -- J seulement
  merkle_racine BLOB NOT NULL CHECK (length(merkle_racine) = 64),
  total_ht INTEGER NOT NULL, total_tva INTEGER NOT NULL, total_ttc INTEGER NOT NULL,
  total_encaisse_net INTEGER NOT NULL,
  cumul_mois_ttc INTEGER, cumul_exercice_ttc INTEGER,
  perpetuel_ttc INTEGER NOT NULL, perpetuel_ht INTEGER NOT NULL, perpetuel_tva INTEGER NOT NULL,
  perpetuel_abs_ttc INTEGER NOT NULL, perpetuel_ventes_ttc INTEGER NOT NULL,
  perpetuel_annulations_ttc INTEGER NOT NULL, perpetuel_retours_ttc INTEGER NOT NULL,
  perpetuel_nb_tickets INTEGER NOT NULL,
  precedente_seq INTEGER, precedente_hash BLOB,
  PRIMARY KEY (source_id, seq),
  UNIQUE (periode, date_debut),
  FOREIGN KEY (source_id, seq) REFERENCES enregistrement (source_id, seq),
  CHECK (total_ttc = total_ht + total_tva),
  CHECK (perpetuel_abs_ttc >= abs(perpetuel_ttc)),
  CHECK ((periode = 'J') = (seq_debut IS NOT NULL AND seq_fin IS NOT NULL AND hash_fin IS NOT NULL))
) STRICT;
CREATE TABLE cloture_ventilation (source_id TEXT NOT NULL, seq INTEGER NOT NULL, axe TEXT NOT NULL,
  cle TEXT NOT NULL, nb INTEGER NOT NULL, ht INTEGER, tva INTEGER, ttc INTEGER NOT NULL,
  encaisse INTEGER, rendu INTEGER,
  PRIMARY KEY (source_id, seq, axe, cle), FOREIGN KEY (source_id, seq) REFERENCES cloture) STRICT;
CREATE TABLE cloture_inclusion (source_id TEXT NOT NULL, seq INTEGER NOT NULL, rang INTEGER NOT NULL,
  inc_seq INTEGER NOT NULL, inc_hash BLOB NOT NULL CHECK (length(inc_hash) = 64),
  PRIMARY KEY (source_id, seq, rang), UNIQUE (inc_seq),       -- un Z dans une seule M, une M dans une seule A
  FOREIGN KEY (source_id, seq) REFERENCES cloture) STRICT;
CREATE TABLE cloture_plage (source_id TEXT NOT NULL, seq INTEGER NOT NULL, type_enr TEXT NOT NULL,
  num_de INTEGER NOT NULL, num_a INTEGER NOT NULL, PRIMARY KEY (source_id, seq, type_enr)) STRICT;
-- + triggers BEFORE UPDATE / BEFORE DELETE → RAISE(ABORT, 'append-only (LEG-INALT-01)') sur les 4 tables
-- + authorizer SQLite et empreinte sqlite_schema vérifiée au démarrage (INA § 3.11-3.13)
```

Le poste ne conserve localement que ses propres clôtures ; il reçoit en lecture (référentiel) les paramètres de coupure et d'exercice. Les segments par exercice (modele § 3.7) reportent la tête de chaîne **et** la dernière clôture de chaque niveau (pour `precedente` et les perpétuels).

---
## 15. API Rust

Répartition (modele § 12.1) : types et fonctions **pures** dans `tilo-domain` (montants) et `tilo-fiscal::totaux` / `tilo-fiscal::cloture` (sans I/O, partagés poste / serveur / `tilo-verify`) ; services avec I/O dans `apps/pos-*` (via `caisse-store-local`) et `apps/server-storage` (via `caisse-store-pg`). Calcul de dates : crate `jiff` (Unlicense OR MIT, base tz embarquée ou système) **[à vérifier : version, licence, mise à jour de tzdata]** derrière le trait `HorlogeMetier` (injectable pour les tests). Erreurs typées `thiserror`, pas de `unwrap` en production.

```rust
// ---------- tilo-domain ----------
/// Centimes signés ; arithmétique contrôlée uniquement (pas d'impl Add qui panique).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub struct Centimes(i64);
impl Centimes {
    pub fn checked_add(self, o: Self) -> Result<Self, MontantError>;   // + borne 2^53 − 1
    pub fn abs(self) -> Result<Self, MontantError>;
}
pub struct TauxBp(pub u16);

// ---------- tilo-fiscal::mode ----------
pub trait Mode: sealed::Sealed + 'static { const CANON: &'static str; }
pub enum Reel {}      impl Mode for Reel      { const CANON: &'static str = "REEL"; }
pub enum Formation {} impl Mode for Formation { const CANON: &'static str = "FORMATION"; }
/// Enregistrement vérifié (hash, signatures, politique) pour le mode M uniquement.
pub struct Verified<M: Mode> { rec: SealedRecord, _m: PhantomData<M> }

// ---------- tilo-fiscal::totaux (moteur unique, pur) ----------
pub struct MoteurV(pub u16);
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Agregats {
    pub ca: TotauxHtTvaTtc,
    pub tva: BTreeMap<TauxBp, LigneTva>,
    pub natures: BTreeMap<NatureTicket, TotauxNature>,
    pub reglements: BTreeMap<MoyenId, LigneMoyen>,   // encaisse, rendu, net, nb
    pub hors_ca: BTreeMap<RegimeLigne, TotalSimple>,
    pub especes: Especes,
    pub compteurs: Compteurs,
    pub abs_ttc: Centimes,                           // Σ |ttc ticket| de la période
}
impl Agregats {
    /// Additivité (INV-CLO-07) : fusion par clé, composante par composante.
    pub fn fusionner(&self, autre: &Self) -> Result<Self, MontantError>;
}
pub trait MoteurTotaux {
    fn version(&self) -> MoteurV;
    fn agreger<M: Mode>(&self, enrs: &[Verified<M>], periode: &PeriodeMetier) -> Result<Agregats, TotauxError>;
}
/// Registre de toutes les versions du moteur (le vérificateur recalcule avec moteur_v).
pub fn moteur(v: MoteurV) -> Option<&'static dyn MoteurTotauxDyn>;

// ---------- tilo-fiscal::cloture (pur) ----------
pub enum Niveau { J, M, A }
pub enum Perimetre { Source(SourceId), Etablissement(EtabId), Assujetti(Siren) }
pub enum Declenchement { Manuel(OperateurRef), AutoHeureFixe, Secours(Option<OperateurRef>),
                         Cascade, Serveur, Groupee(OperateurRef) }
pub struct Perpetuel<M: Mode> { pub ttc: Centimes, pub ht: Centimes, pub tva: Centimes, pub abs_ttc: Centimes,
    pub ventes_ttc: Centimes, pub annulations_ttc: Centimes, pub retours_ttc: Centimes,
    pub nb_tickets: u64, pub mise_en_service: NaiveDateMetier, _m: PhantomData<M> }
impl<M: Mode> Perpetuel<M> {
    /// Seule façon d'avancer un perpétuel : INV-CLO-04 par construction. Pas de reset().
    pub fn avancer(&self, periode: &Agregats) -> Result<Self, MontantError>;
}
pub struct ContexteCloture { pub niveau: Niveau, pub perimetre: Perimetre, pub periode: PeriodeMetier,
    pub exercice: Exercice, pub declenchement: Declenchement, pub parametres: ParametresCloture,
    pub horodatage: Horodatage, pub version_logicielle: VersionLogicielle, pub referentiel_hash: Option<Hash512> }
pub enum Couverture { Intervalle { seq_debut: u64, seq_fin: u64, prev_hash_debut: Hash512, hash_fin: Hash512,
                                   plages: Vec<PlageDoc>, merkle: Hash512 },
                      Inclusions { items: Vec<Inclusion>, merkle: Hash512 } }
/// Construit la charge canonique d'une clôture (aucune I/O, aucune signature).
pub fn cloturer<M: Mode>(precedente: Option<&ClotureCanonV1>, agregats: Agregats, couverture: Couverture,
                         ctx: &ContexteCloture, moteur: MoteurV) -> Result<ClotureCanonV1, ClotureError>;
/// Vérifie INV-CLO-01..16 (utilisé avant scellement, à l'ingestion et par tilo-verify).
pub fn verifier_cloture(c: &ClotureCanonV1, precedente: Option<&ClotureCanonV1>,
                        couverts: Couverts<'_>) -> Result<(), Vec<ViolationInvariant>>;

pub trait HorlogeMetier: Send + Sync {
    fn maintenant(&self) -> Horodatage;                                  // UTC ms + tz_min
    fn date_metier(&self, h: Horodatage, p: &ParametresCloture) -> NaiveDateMetier;
    /// Prochain instant de Z auto (gère heures inexistantes / ambiguës, § 5.3).
    fn prochaine_echeance_z(&self, apres: Horodatage, p: &ParametresCloture) -> Horodatage;
}

// ---------- services (I/O) ----------
pub struct RapportX { pub agregats: Agregats, pub seq_fin_couvert: u64, pub calcule_le: Horodatage }
/// État de journée (§ 6.1). Renommé le 2026-12-18 (anciennement EtatSource) pour ne pas entrer en conflit
/// avec EtatSource { Operationnelle, Bloquee } d'INA § 10.5 ; Bloquee prime sur tout état de journée.
pub enum EtatJournee { JourneeOuverte, SessionOuverte(SessionRef), ClotureEnCours, JourneeClose(NaiveDateMetier),
                       ZEnRetard(NaiveDateMetier), Formation }

/// Poste et poste virtuel web. Implémenté au-dessus de FiscalStore::begin_exclusive / FiscalTx
/// (allocate, append, commit), Sealer et Journal (INA § 10.2, § 10.5) : le Z, la cascade M/A et les
/// miroirs JET (SESSION_FERMEE, CLOTURE_EFFECTUEE) sont scellés dans une seule FiscalTx.
pub trait ClotureService<M: Mode> {
    fn etat(&self) -> Result<EtatJournee, ClotureError>;
    fn rapport_x(&self, filtre: FiltreX) -> Result<RapportX, ClotureError>;   // inscrit JET RAPPORT_X
    fn prerequis_z(&self) -> Result<(), Vec<PrerequisManquant>>;
    /// Z de la journée en cours ou en retard, + cascade M/A, en une transaction (§ 6.3).
    fn cloturer_journee(&mut self, d: Declenchement) -> Result<Vec<ClotureScellee>, ClotureError>;
    /// Rejoue une cascade M/A en attente (démarrage).
    fn rattraper_cascade(&mut self) -> Result<Vec<ClotureScellee>, ClotureError>;
}

/// Serveur : clôtures d'établissement et d'assujetti (HSM).
pub trait ClotureEtablissementService {
    fn sources_attendues(&self, etab: &EtabId, jour: NaiveDateMetier) -> Result<Vec<SourceId>, ClotureError>;
    fn cloturer_jour(&mut self, etab: &EtabId, jour: NaiveDateMetier, echeance_atteinte: bool)
        -> Result<Option<ClotureScellee>, ClotureError>;       // None : attente des Z
    fn cloturer_mois(&mut self, etab: &EtabId, mois: Mois) -> Result<ClotureScellee, ClotureError>;
    fn cloturer_exercice(&mut self, etab: &EtabId, ex: &ExerciceId) -> Result<ClotureScellee, ClotureError>;
    fn cloturer_exercice_assujetti(&mut self, ex: &ExerciceId) -> Result<ClotureScellee, ClotureError>;
    fn demander_cloture_groupee(&mut self, etab: &EtabId, op: OperateurRef) -> Result<RapportGroupe, ClotureError>;
}

/// Planificateur (poste et serveur) : déclenche Z auto, secours, cascades, échéances.
pub trait PlanificateurClotures {
    fn tick(&mut self, maintenant: Horodatage) -> Result<Vec<ActionCloture>, ClotureError>;
}

#[derive(thiserror::Error, Debug)]
pub enum ClotureError {
    #[error("vente ou paiement en cours")] VenteEnCours,
    #[error("source bloquée : JET non inscriptible ou anomalie (INA § 7.4)")] SourceBloquee,
    #[error("tentative de paiement non résolue {0:?} (INV-11)")] TentativeNonResolue(RecordRef),
    #[error("journée {0} déjà clôturée (LEG-CLOT-05)")] PeriodeDejaClose(NaiveDateMetier),
    #[error("clôture inférieure manquante : {0:?} (LEG-CLOT-01)")] InferieureManquante(Vec<String>),
    #[error("invariant violé : {0:?}")] Invariant(Vec<ViolationInvariant>),
    #[error("horloge incohérente")] Horloge(HorlogeError),
    #[error("mode incompatible")] ModeIncompatible,
    #[error("signature indisponible")] Signature(#[from] SignError),
    #[error("stockage")] Stockage(#[from] StoreError),
    #[error("montant")] Montant(#[from] MontantError),
}
```

Points de conception :
- **Aucune** méthode `rouvrir`, `recalculer`, `reset`, `supprimer` n'existe (absence vérifiée par un test d'API publique, ex. `cargo-public-api` **[à vérifier : licence]**).
- `cloturer` et `verifier_cloture` sont la même logique vue des deux côtés : le service appelle `verifier_cloture` sur le résultat de `cloturer` avant de signer.
- `RegimeFiscal::closure_rules()` (modele § 12.2) fournit les niveaux et règles d'impérativité ; `caisse-secu-fr` renvoie J/M/A impératives.

---

## 16. Impacts sur modele-stockage.md

Ajouts ou écarts à reporter dans [modele-stockage.md](modele-stockage.md) (PR dédiée, citant ce document) :

| # | § du modèle | Changement | Nature |
|---|---|---|---|
| I-01 | § 3.2, § 9, § 3.6 (`certificat.pki` inchangé) | Préfixe des sources formation **`F-`** au lieu de `E-` ; numéro imprimé `F-<etab>-<poste>-<num_doc>` ; valeur canonique `mode` = `FORMATION` au lieu de `ECOLE` (les étiquettes `FR-TILO-ECOLE/…`, les codes JET `ENTREE_ECOLE`/`SORTIE_ECOLE` et `POL-FR-ECOLE-*` restent) | écart (proposition, D-CLO-10) |
| I-02 | § 9 | Mentions : « FORMATION - NE PAS ENCAISSER » (tête et pied) + « SIMULATION – FACTICE » répété, sur **tous** les formats, remplace « SIMULATION — FACTICE — NE PAS REMETTRE AU CLIENT » | écart |
| I-03 | § 9, § 14.3 D-12 | Conservation des données formation : 10 ans proposés au lieu d'1 an (LEG-DATA-02) | écart (D-CLO-09) |
| I-04 | § 3.4.1, § 6.1 INV-05 | Signes imposés : `VENTE` ≥ 0, `ANNULATION`/`RETOUR` ≤ 0 ; échange = deux tickets ; moyens `AVOIR_EMIS` / `AVOIR_UTILISE` ; champ de ligne `regime` (si D-CLO-04) | ajout |
| I-05 | § 3.4.6 | Codes JET ajoutés : `CLOTURE_EFFECTUEE`, `CLOTURE_DIFFEREE`, `CLOTURE_ECHEC`, `CLOTURE_RAPPEL`, `RAPPORT_X`, `CLOTURE_ETAB_INCOMPLETE`, `CLOTURE_RATTRAPAGE`, `CLOTURE_GROUPEE_DEMANDEE`, `COMPTEURS_REPORT`, `EXERCICE_DEFINI` | ajout |
| I-06 | § 3.4.8, § 8.3 | Contenu canonique de `CLOTURE` détaillé (§ 8 ci-dessus) : `numero_niveau`, `declenchement`, `moteur_v`, `exercice`, `cumuls_a_date`, perpétuels détaillés (`tva`, par nature, `nb_tickets`), `inclusions`, `sources_manquantes`, `rattrapage`, `report`, `especes` | ajout |
| I-07 | § 3.6 | `fiscal.cloture` : colonnes et `CHECK` du § 14.1 ; `cloture_ventilation` : axes étendus et colonnes `encaisse`, `rendu`, `date_origine` ; nouvelles tables `cloture_inclusion`, `cloture_plage`, `cloture_source_manquante`, `referentiel.exercice_version` ; vues `v_gt_courant`, `v_controle_z` ; liste « jamais purgées » (§ 10.4) complétée par ces tables | ajout |
| I-08 | § 3.7 | Table `cloture` SQLite complétée, tables `cloture_ventilation`, `cloture_inclusion`, `cloture_plage` ; report de la dernière clôture de chaque niveau dans un nouveau segment | ajout |
| I-09 | § 6.1 INV-06 | Exemptions étendues : `JET`, `IMPRESSION` **et** `CLOTURE` (cascade M/A émise après le Z) ; précision : l'intervalle d'un Z couvre tous les types d'enregistrement | précision |
| I-10 | § 6.1 | Invariants INV-CLO-01 à 16 (§ 7) ajoutés à la liste vérifiée par l'ingestion et `tilo-verify` | ajout |
| I-11 | § 8.3 | Règles de déclenchement (§ 5), sources actives et échéance, M « vides », ordre d'inclusion des Z tardifs, interdiction pour le serveur de produire le Z d'un poste, clôture groupée | précision |
| I-12 | § 4.4 | Arbre de Merkle d'une J-etab : feuilles = hashes des Z inclus, ordre `(source_id, numero)` | précision |
| I-13 | § 9 / § 10.2 | Jeton RFC 3161 dédié pour chaque clôture A (en plus de l'ancrage quotidien) | ajout (proposition) |
| I-14 | § 3.6 `fiscal.archive` | `CHECK (periode_fin − periode_debut ≤ 371)` incompatible avec un premier exercice > 12 mois si l'archive doit couvrir l'exercice entier : borne à revoir (≤ exercice) ou archives multiples **[à vérifier LNE exig. 11]** | écart à arbitrer (D-CLO-08) |
| I-15 | § 8.5 | Mentions du Z imprimé détaillées (§ 10.1) et rapport X tracé (`RAPPORT_X`) | précision |
| I-16 | § 12.2 | Traits `MoteurTotaux`, `ClotureService`, `ClotureEtablissementService`, `PlanificateurClotures`, `HorlogeMetier` ; paramètre de type `Mode` | ajout |
| I-17 | § 12.5 | Crate `jiff` (calcul de dates locales) **[à vérifier]** ; éventuellement `qrcode` (MIT/Apache-2.0) pour le QR du Z **[à vérifier]** | ajout |
| I-18 | § 1.2 (matrice) | Le type de correction partielle s'appelle `RETOUR` (nature de ticket) et non `AVOIR` : harmoniser la ligne LEG-INALT-02 | coquille |

**Suivi au 2026-12-18.** Ces reports visent modele-stockage.md ; ils sont intégrés par la révision dédiée de ce document, hors du périmètre de la présente révision. Leurs effets sur les autres documents ont été reportés :
- I-01 (préfixe `F-`, valeur `FORMATION`) et I-03 (conservation 10 ans) : archivage.md § 4.3, inalterabilite-jet.md § 2.2, § 5.3 et § 5.11, avec la mention des décisions ouvertes D-CLO-09 / D-CLO-10 ;
- I-04 (signes, `AVOIR_EMIS` / `AVOIR_UTILISE`) : déjà repris par inalterabilite-jet.md § 4.2-4.3 ;
- I-05 (codes JET) : catalogue normatif inalterabilite-jet.md § 6.4.10 (I-INA-25) ;
- I-07 (tables `cloture_*`, liste « jamais purgées ») : archivage.md § 6.3 (CSV) et § 15 ;
- I-09 (exemptions INV-06) : inalterabilite-jet.md § 9.2 (INV-INALT-09) ;
- I-13 (jeton dédié des clôtures A) : archivage.md § 6.2 (`preuves/clotures_a/`), sous réserve de D-CLO-13 ;
- I-14 (borne de 371 jours) : archivage.md § 2, § 4.1 et DDL du § 22, borne maintenue tant que D-CLO-08 n'est pas tranchée ;
- I-18 : obligations-caisse.md TECH-STO-02.

Reports d'inalterabilite-jet.md § 11.2 intégrés dans ce document le 2026-12-18 : I-INA-21 (§ 6.3), I-INA-22 (§ 8.2, § 14.1), I-INA-23 (§ 3.1), I-INA-24 (§ 7), I-INA-25 (§ 13), I-INA-26 (§ 10.1).

---

## 17. Stratégie de tests

### 17.1 Tests de propriétés (`proptest`, `tilo-fiscal`)

Générateur : chaînes réalistes multi-postes, multi-jours, multi-taux, avec ventes, annulations (même jour et jours antérieurs), retours, échanges, avoirs, remboursements, paiements mixtes avec rendu, mouvements d'espèces, sessions forcées, JET, duplicatas, commandes ouvertes, sauts de coupure, changements d'heure.

| Propriété | Invariant |
|---|---|
| `agreger(A ++ B) = agreger(A).fusionner(agreger(B))` (additivité) et `fusionner` associative et commutative | INV-CLO-07 |
| Pour tout découpage d'une chaîne en Z : `Σ Z = agreger(chaîne)` ; `Σ Z du mois = M` ; `Σ M = A` ; `Σ J-etab = Σ Z` quel que soit l'ordre d'arrivée (rattrapages) | INV-CLO-01/07/09 |
| Perpétuel : récurrence, monotonie de `abs_ttc`, `abs_ttc ≥ \|ttc\|`, aucune séquence d'opérations ne le fait décroître ou revenir à 0 | INV-CLO-04/05 |
| Vente puis annulation : CA net nul, `abs_ttc` augmenté de 2 × montant | § 3.2 |
| `Σ moyens.net = ca.ttc + hors_ca` ; `ttc = ht + tva` à tous les niveaux | INV-CLO-05/06 |
| X puis Z sans enregistrement intermédiaire : agrégats identiques | INV-CLO-16 |
| **Isolation formation** : pour tout entrelacement de sessions réelles et formation, les clôtures réelles sont identiques à celles calculées sur la chaîne réelle seule ; un enregistrement formation injecté dans une chaîne réelle est rejeté | INV-CLO-13 |
| `date_metier` : pour tout instant et toute coupure valide, résultat dans {jour, veille} ; monotone ; journées de 23 h / 25 h correctes ; `prochaine_echeance_z` toujours dans le futur et unique par journée | § 5.3 |
| Canon : `canon(parse(c)) = c` pour `ClotureCanonV1` ; bornes 2^53 respectées ; refus des champs inconnus | modele § 4.1 |
| Dépassement : sommes proches de 2^53 → erreur typée, jamais de troncature | § 2 |

Mutation testing (`cargo-mutants` **[à vérifier]**) sur `totaux` et `cloture` : tout mutant doit tuer au moins un test.

### 17.2 Instantanés (`insta`)

Vecteurs figés : canon de Z / M / A / J-etab, cadre et hash, racine Merkle ; rendu ESC/POS et PDF du Z, du X, d'un ticket et d'un Z **formation** (présence de « FORMATION - NE PAS ENCAISSER » en tête et pied et de « SIMULATION – FACTICE » répété, préfixe `F-`, absence de mention de certification).

### 17.3 Scénarios fiscaux de bout en bout (complètent modele § 13.5)

1. Journée simple : ventes multi-taux, Z manuel ; recoupement ligne à ligne Z ↔ tickets.
2. Annulation le jour même ; annulation d'un ticket de la veille (dans le Z du jour, rubrique corrections antérieures).
3. Retour partiel remboursé en espèces ; avoir émis puis utilisé ; échange.
4. Paiement mixte CB + espèces avec rendu ; moyen personnalisé ; chèque (leçon TiBillet : chèque à zéro).
5. Z automatique à l'heure fixe avec session ouverte (fermeture forcée, `comptage_effectue = false`).
6. Z différé : paiement CB en cours à l'heure du Z ; tentative `INITIEE` après panne → réconciliation puis Z.
7. Oubli de Z : poste éteint, démarrage le lendemain → Z de secours avant toute vente ; tentative de vente bloquée.
8. Vente à 01:30 (coupure 04:00) rattachée à la veille ; vente à 04:10 sans Z → blocage.
9. Changement d'heure de mars et d'octobre avec Z auto à la coupure ; coupure refusée à 02:30.
10. Fin de mois : Z du 31 + M-source en cascade ; mois sans activité (M vides en rattrapage au redémarrage).
11. Exercice décalé (01/07–30/06) : A-source, A-etab, A-assujetti, déclenchement de l'archive ; changement de date de fin d'exercice en cours d'exercice (accepté) et après A (refusé).
12. Poste hors ligne 3 jours : Z locaux imprimés ; J-etab incomplètes (`CLOTURE_ETAB_INCOMPLETE`) ; resynchronisation ; Z tardifs en rattrapage ; INV-CLO-09.
13. Clôture groupée de 40 postes dont 3 injoignables.
14. Mise à jour logicielle entre deux Z : perpétuels conservés, `moteur_v` inchangé ou incrémenté, anciens Z toujours vérifiés.
15. Remplacement de poste : nouvelle source à 0, `report`, perpétuel d'établissement continu.
16. Formation : entrée/sortie tracées au JET réel, tickets `F-`, Z formation, GT réels inchangés à l'octet près, tiroir non ouvert, aucune donnée formation dans la base réelle ni dans l'archive réelle.
17. Purge d'un exercice archivé : Z/M/A et GT toujours consultables ; preuve Merkle d'un ticket depuis l'archive ; miroirs JET des sessions et contre-passations purgées toujours en ligne.
18. Correction de moyen de paiement (`CORRECTION_REGLEMENT` puis `REEMISSION`), prix modifié à la volée, remise au-delà du seuil, retour excédentaire inter-postes : compteurs `corrections_par_type`, `prix_modifies`, `remises_seuil`, `retours_excedentaires` ; aucun miroir JET compté dans les totaux.
19. Z avec session ouverte : `SESSION_FERMETURE` forcée, miroir `SESSION_FERMEE`, puis Z et `CLOTURE_EFFECTUEE` dans la même transaction ; échec d'écriture du JET simulé → aucun Z, source `BLOQUE`.

### 17.4 Suite « attaquant » (complète modele § 13.3)

Z modifié (un total, une ventilation, un perpétuel) ; Z supprimé ; deux Z pour la même journée ; Z couvrant un intervalle non contigu ; perpétuel remis à zéro ; M omettant un Z ; J-etab incluant deux fois un Z ; Z formation présenté au serveur réel ; Z signé par une clé école ; Z recalculé avec un autre `moteur_v` ; réouverture simulée par insertion d'un ticket daté d'une journée close ; miroir `CLOTURE_EFFECTUEE` supprimé (INV-INALT-04) ; voir aussi T-01 à T-24 d'INA § 9.4. **Chaque cas est détecté** par l'ingestion et/ou `tilo-verify`, avec l'identifiant d'invariant.

### 17.5 Chaos

`kill -9` à chaque étape de `cloturer_journee` (boucle) : jamais de Z sans M due après redémarrage, jamais de session forcée sans Z, jamais de Z partiellement écrit ; coupure pendant la cascade ; HSM indisponible pendant une J-etab (différée, puis émise).

---

## 18. Risques, points à vérifier, décisions ouvertes

### 18.1 Risques

| # | Risque | Mitigation |
|---|---|---|
| RC-1 | Le blocage « Z en retard » gêne l'exploitation (bar ouvert après la coupure) | coupure paramétrable, assistant de configuration, Z de secours en un geste ; jamais de contournement |
| RC-2 | Postes longtemps hors ligne : J-etab incomplètes, rattrapages fréquents, CA d'établissement par date de réception | ventilation `rattrapage` par date d'origine ; seuils D-05 ; tableau de bord des sources manquantes |
| RC-3 | Évolution du moteur de totaux sur 10 ans | `moteur_v` dans chaque clôture, registre de toutes les versions dans `tilo-verify`, corpus de compatibilité (modele § 13.6) |
| RC-4 | Référentiel de certification imposant un autre contenu de Z, un JET de clôture, ou une forme de GT (ex. GT par taux) | canon versionné ; champs déjà larges ; obtenir le référentiel avant de figer `canon_v = 1` (D-14) |
| RC-5 | Lignes hors CA mal qualifiées (TVA des bons et consignes) | D-CLO-04 tranchée avec l'expert-comptable ; par défaut tout est CA |
| RC-6 | Erreur de manipulation du mode formation (vente réelle saisie en formation) | bandeau, mentions, TPE de test, tiroir fermé ; la vente réelle doit être ressaisie en réel (pas de transfert de données formation → réel) |
| RC-7 | Charge serveur des recalculs à l'ingestion (Z de gros volumes) | recalcul incrémental par lot (agrégats partiels fusionnés), mesuré (`criterion`) |

### 18.2 Points [à vérifier]

1. Mise à jour du BOFiP (§ 155, § 250) et des référentiels LNE / NF525 sur la durée de 10 ans.
2. NF525 : exigence d'un GT en valeur absolue, d'entrées JET de clôture, de mentions précises sur le Z ; LNE v1.8 FR (version française non consultée).
3. Mentions légales obligatoires sur un ticket Z (n° de TVA intracommunautaire, SIRET) : aucune source primaire identifiée.
4. Traitement TVA des bons polyvalents (CGI art. 256 ter), consignes, recharges cashless : CA ou hors CA à l'encaissement.
5. LNE exig. 11 et premier exercice > 12 mois (archive « au plus un an ou un exercice »).
6. Durée de conservation exigée pour les données du mode école (BOI § 50).
7. Crates `jiff`, `qrcode`, `cargo-mutants`, `cargo-public-api` : versions et licences au moment de l'implémentation.
8. Acceptation par le certificateur d'un Z de secours émis au démarrage (horodatage réel postérieur à la journée close).

### 18.3 Décisions ouvertes

| ID | Décision | Proposition |
|---|---|---|
| D-CLO-01 | Heure de Z auto par défaut | = heure de coupure ; Z auto activé par défaut |
| D-CLO-02 | Échéance de la J-etab | J+1 12:00 locale |
| D-CLO-03 | Z de secours au démarrage : automatique ou confirmé | automatique si aucune session n'était ouverte ; sinon confirmation par un opérateur habilité |
| D-CLO-04 | Lignes hors CA (`regime`) | les introduire dès `canon_v = 1` (champ présent, valeur `CA` seule autorisée tant que non validé) |
| D-CLO-05 | Type `CORRECTION_REGLEMENT` | non au MVP : annulation + ré-émission |
| D-CLO-06 | Arrondi de caisse | non (France) |
| D-CLO-07 | Seuil de blocage pour dérive d'horloge hors ligne | blocage de l'ouverture de session au-delà de 10 min d'écart avec la dernière heure serveur connue, corrigée du temps écoulé |
| D-CLO-08 | Exercices à fin en milieu de mois ou > 12 mois | refus des fins en milieu de mois ; archive d'exercice autorisée jusqu'à 24 mois (assouplir le `CHECK`) sous réserve du point 18.2-5 |
| D-CLO-09 | Conservation des données formation | 10 ans, archives séparées (remplace D-12 « 1 an ») |
| D-CLO-10 | Préfixe des sources formation | `F-` (renommage de `E-` dans le modèle) |
| D-CLO-11 | Impression du Z | imprimé par défaut, désactivable au profit de l'affichage et de l'envoi électronique (tracés) |
| D-CLO-12 | Fichier compagnon `.sha256` pour un contrôleur | non par défaut (ADR 0001) ; à la demande, hors archive scellée, « informatif, non probant », avec dérogation écrite |
| D-CLO-13 | Jeton RFC 3161 dédié pour les clôtures A | oui |
| D-CLO-14 | Clôture hebdomadaire (comme TiBillet) | non (non exigée) ; un X hebdomadaire suffit |

Décisions d'autres documents dont dépend celui-ci (**non tranchées ici**) : **D-INA-01** (verrou de ligne `verrouiller_tete`, § 6.3 ; défaut proposé : oui) ; **D-INA-06** (seuils de `REMISE_SEUIL`, `PRIX_MODIFIE`, responsable du duplicata ; défaut proposé : remise > 20 %, responsable dès le 2ᵉ duplicata) ; **D-INA-07** (rang du duplicata par source émettrice) ; **D-INA-10** (numéros sur 8 chiffres, § 10.1) ; **D-A05** (même objet que D-CLO-12 : à trancher ensemble). D-CLO-05 conditionne seulement l'existence d'une nature dédiée à CA nul, pas la valeur `CORRECTION_REGLEMENT` de `type_correction` (§ 3.2).

---

## Sources

- Documents du projet : [CLAUDE.md](../../CLAUDE.md) ; [ADR 0001](../adr/0001-cryptographie-post-quantique.md) ; [inalterabilite-jet.md](inalterabilite-jet.md) (§ 2.2, 2.5, 4.2, 5.3, 5.5, 6.2-6.5, 7, 8.2, 9.2, 10.2, 10.5, 11.2) ; [archivage.md](archivage.md) (§ 4.3, 6.2-6.3, 9.3, 9.6, 12.3, 15, 22) ; [modele-stockage.md](modele-stockage.md) (§ 3, 4, 6, 7, 8, 9, 10, 12, 13, 14) ; [obligations-caisse.md](../legal/obligations-caisse.md) (§ 3.7, § 4.4-4.7, § 5.5, § 5.6, § 5.9, § 6.1, § 7).
- BOI-TVA-DECLA-30-10-30 § 50, § 90, § 150, § 155, § 170, § 180, § 190, § 220-260 (tels que formalisés dans obligations-caisse.md).
- LPF L. 102 B modifié par la loi n° 2026-534 art. 36 (via obligations-caisse.md § 3.7).
- Référentiel LNE v1.8, exig. 5, 6, 7, 9, 11, 15 (via obligations-caisse.md § 6.1).
- Études des solutions existantes : [dolibarr-takepos.md](../etudes/solutions-existantes/dolibarr-takepos.md) (clôture rouvrable sans trace, Z sans TVA, clôture calée sur le jour calendaire) ; [tibillet.md](../etudes/solutions-existantes/tibillet.md) (périmètres de rapport divergents, flottants, chèque à zéro, mode école désactivé, remise à zéro destructive, « tout clôturer quand même », clôture automatique globale, rattrapage limité) ; [pasteque.md](../etudes/solutions-existantes/pasteque.md) (astuce clôture/annulation pour contrôler la caisse, absence de M/A livrées) ; [odoo-pos.md](../etudes/solutions-existantes/odoo-pos.md) (clôtures fondées sur la comptabilité, pas de mode école) ; [autres-solutions-libres.md](../etudes/solutions-existantes/autres-solutions-libres.md) (clôture par intervalle de séquences, aucun GT perpétuel dans le panorama).

---

## Historique des révisions

| Date | Révision | Contenu |
|---|---|---|
| 2026-12-18 | 1.0 | Version initiale (proposition) |
| 2026-12-18 | 1.1 | Intégration des reports croisés (détail ci-dessous) |

### Révision 1.1 du 2026-12-18 — reports intégrés

| Report | Origine | Section(s) modifiée(s) |
|---|---|---|
| I-INA-21 | inalterabilite-jet.md § 11.2 | § 6.3 (pseudo-code : miroir `SESSION_FERMEE`, allocation ; transaction serveur sous `verrouiller_tete` au lieu de `pg_advisory_xact_lock`, D-INA-01) |
| I-INA-22 | inalterabilite-jet.md § 11.2 | § 8.2 (compteurs `corrections_par_type`, `prix_modifies`, `remises_seuil`, `ventes_abandonnees_ttc`, `retours_excedentaires`) ; § 14.1 (stockage axe `COMPTEUR`) ; § 3.1 (colonne Compteurs) |
| I-INA-23 | inalterabilite-jet.md § 11.2 | § 3.1 (`PRIX_MODIFIE`, `REMISE_SEUIL` ; miroirs JET hors totaux ; `RETOUR_EXCEDENTAIRE`) |
| I-INA-24 | inalterabilite-jet.md § 11.2 | § 7 (INV-CLO-12 : exemption des miroirs ; renvoi aux INV-INALT) |
| I-INA-25 | inalterabilite-jet.md § 11.2 | § 13 (renvoi au catalogue normatif d'INA § 6.4, codes du catalogue utilisés, champs communs retirés de `details`) |
| I-INA-26 | inalterabilite-jet.md § 11.2 | § 10.1 (réimpression d'un Z selon INA § 8.2 ; identifiant affiché `…-Z<n>`, D-INA-10) |
| I-INA-30 | inalterabilite-jet.md § 11.3 (reflet) | § 11 point 5 (miroirs JET en ligne après purge) |
| I-INA-31 | inalterabilite-jet.md § 11.3 (reflet) | § 11 point 5 (`tete_chaine` / `tete_compteur`, `cloture_source_manquante`, `exercice_version` jamais purgées) |
| I-INA-16 | inalterabilite-jet.md § 11.1 (reflet des noms de traits) | § 15 (`FiscalTx`, `Sealer`, `Journal` ; `EtatSource` renommé `EtatJournee` ; erreur `SourceBloquee`) |
| I-INA-13 (reflet) | inalterabilite-jet.md § 7 | § 6.2 (prérequis 3 et 5 : `VERIFICATION_INTEGRITE`, état `BLOQUE`, échec du JET bloquant) |
| J-09, J-10 | inalterabilite-jet.md § 6.5 | § 12.3 (libellés « mode formation ») ; § 5.3 (`HORLOGE_ANOMALIE {BLOCAGE}`) |
| § 22 / § 9.3 (AR) | archivage.md | § 1 (compagnons `.sha512`, `.sig`, `.tsr`) ; § 11 point 6 (rétention AR § 12.3) |
| D-A05 ↔ D-CLO-12 | archivage.md § 21.3 | § 1 et § 18.3 (même décision ; formulation la plus stricte retenue) |
| I-01 à I-18 | ce document § 16 (vers modele-stockage.md) | § 16 (suivi : hors périmètre, reflets dans AR, INA, OC) ; § 2, § 12.1, § 12.4 (renvois D-CLO-09 / D-CLO-10) |
| Harmonisation | inalterabilite-jet.md § 4.2 | § 3.2 point 6 (`type_correction = CORRECTION_REGLEMENT` vs nature dédiée D-CLO-05) |
| Tests | inalterabilite-jet.md § 9.4 | § 17.3 (scénarios 17 à 19), § 17.4 |

**Conflits résolus** : (1) verrou serveur : la règle d'INA (registre monotone, plus récente et plus stricte) remplace `pg_advisory_xact_lock`, sous réserve de D-INA-01 ; (2) `.sha256` : D-CLO-12 et D-A05 alignées sur la formulation la plus stricte (amendement préalable de l'ADR 0001) ; (3) conservation des données formation : 10 ans (option par défaut de D-CLO-09) appliqués aussi dans AR § 4.3, au lieu de « 1 an, si activée » ; (4) détails JET : l'opérateur passe dans le champ commun (catalogue d'INA) ; (5) nom de type `EtatSource` en double : renommé `EtatJournee` ici. Aucune décision D-* n'a été tranchée.
