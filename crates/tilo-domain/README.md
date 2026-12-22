# tilo-domain

Modèle métier de Tilo et calculs normatifs (jalon J1). Crate **sans I/O** : ni réseau, ni base de
données, ni IHM, ni fichier, ni horloge (l'instant est passé en paramètre). Partagée par le poste,
le serveur (revalidation à l'ingestion) et `tilo-verify`. Références : `docs/conception/modele-donnees-metier.md`
(MET § 4), `docs/conception/schema-catalogue-prix.md` (§ 7, I-CAT), `docs/decisions-ouvertes.md`.

## Périmètre

| Module | Contenu |
|---|---|
| `valeurs`, `temps`, `identifiants` | `Montant` (centimes `i64` bornés à 2^53 − 1, arithmétique vérifiée, `Neg`), `Quantite` (millièmes), `TauxTva` (points de base), `Devise::Eur`, `Code`, `Libelle` (NFC), dates civile / métier, identifiants typés |
| `fuseau` | heure locale : règle **unique** du passage à l'heure d'été (directive 2000/84/CE), jour local, instant d'une heure murale les jours de changement d'heure |
| `calcul` | arrondi **unique** (demi s'éloignant de zéro, symétrique : D-MET-21), brut, TVA base TTC (HT extrait, TVA par différence) ou HT, plus fort reste, ventilation des menus, prix de référence 30 jours |
| `catalogue` | instantané validé (I-CAT-05, 06, 08, 10, 15, 17, 19, 20, 23), lecture des séries datées, résolution du prix (7 niveaux de listes, paliers) et du taux (matrice classe × régime × territoire, « fail closed »), promotions (prix fixe, %, montant, créneaux, prix barré), menus |
| `vente` | `Panier` (mutable) → `TicketValide` (immuable, invariants I-VEN vérifiés), remises de ligne et de ticket (plus fort reste, part recopiée : D-MET-09), options (profondeur ≤ 3), prix modifié, annulation (inverse exact), retour partiel au prorata du restant |
| `reglement` | moyens de paiement, multi-règlement, rendu en espèces uniquement, pas d'arrondi de caisse (D-CLO-06), surplus sans rendu refusé (D-MET-10) |

Hypothèses de travail appliquées (registre, recommandations) : D-MET-21 a, D-MET-09 a, D-MET-06 c
(prorata par défaut), D-MET-03 a, D-MET-10 a, D-CLO-06 a, D-CLO-04 a, D-INA-04 a, D-CLO-05 a,
D-CAT-12 (BASE TTC), D-CAT-17 a, D-CAT-25 a, D-CAT-30 a, D-MET-08 a. Elles sont marquées dans le code.

## Tests

`cargo test -p tilo-domain` : tests unitaires, propriétés `proptest` (symétrie de l'arrondi,
HT + TVA = TTC par ligne / taux / total, conservation du plus fort reste, annulation et retour
total = négatif exact, totalité de la matrice, refus des chevauchements, indépendance de l'ordre de
chargement) et instantanés `insta` (`tests/integration/snapshots/`).

## Reste à faire

- Règles `N_ACHETES_M_OFFERTS`, `LOT_PRIX`, `PALIER_QUANTITE` (à l'échelle du panier) ; coupons ;
  promotions sur les menus ; remise de ligne sur un menu répartie sur ses composants.
- Décodage des codes-barres (GTIN, codes de balance), pesée (`PeseeStable`), contributions
  (éco-participation), consignes, options gratuites (`OPTION_GRATUITE`), produits / axes.
- Prix de référence propre à chaque établissement et canal (aujourd'hui, le minimum : `tilo-referentiel`) ; contrôle I-CAT-18 (taux couvrant chaque entrée),
  I-CAT-11 à 14, 16, 21, 22 ; I-VEN-10 (exige la recopie des suppléments) ; I-VEN-14 (formation).
- Typestate plus fin du panier (`Saisie` / `ProvisoireEmis` / `Paiement`), mode formation (`Reel` / `Formation`).
- Retours : la TVA de retours partiels successifs est recalculée par ligne ; la somme des TTC est
  exacte, l'écart de HT éventuel d'un centime est à valider ; I-VEN-02 n'est pas contrôlé sur un
  retour partiel (brut au plus fort reste du restant).
- Ordre de départage au niveau 2 (liste du poste, puis de l'établissement) : simplifié en priorité puis code.
