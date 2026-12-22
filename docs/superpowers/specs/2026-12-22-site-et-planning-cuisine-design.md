# Conception : site de vente en ligne et planning de préparation

Date : 2026-12-22. Approche acceptée par l'utilisateur le 2026-12-22 ; les choix marqués
**[choix]** sont ceux du concepteur et peuvent être corrigés.

## But

1. Le client commande et paie sur un site ; chaque vente en ligne est enregistrée comme sur une
   caisse (F-WEB-01 à F-WEB-04, D-FON-03, LEG-CHAMP-04).
2. Les cuisiniers et préparateurs savent quoi faire, à quel poste et à partir de quand, pour
   toutes les commandes (caisse, borne, site) et pour le travail d'avance.

Réussite : une commande du site arrive en cuisine sans ressaisie et sort à l'heure promise ; la
chaîne `WEB-<site>` passe `tilo-verify` comme celle d'un poste.

**Hors périmètre** : livraison, compte client, prestataire de paiement réel (à choisir), envoi de
courriels, stock, recettes, plannings de présence du personnel, vente d'alcool en ligne.
**À ne jamais faire** : modifier ou supprimer une vente, vendre deux fois un paiement, présenter un
bon de cuisine ou une commande non payée comme un justificatif.

## Approches étudiées

| Sujet | Retenu | Écarté |
|---|---|---|
| Scellement des ventes du site | le **serveur fiscal** scelle, le site n'a ni clé ni accès à la base (MS § 7.6) | clés dans le site : un serveur public compromis pourrait signer |
| Application du site | Laravel Rust (ADR 0004, D-IHM-04) | axum + PWA comme la borne : contredit la décision prise |
| Planning | même service que l'écran de cuisine (D-RES-05), nouvelle page React | binaire séparé : jetons, catalogue et bons dupliqués |
| Calcul du planning | **à rebours** depuis l'heure promise, recalculé à chaque lecture | planning figé en base : faux dès qu'une tâche glisse |

## Partie 1 : le site

### Parcours

Carte (prix du moteur commun, canal `Web`, régime `A_EMPORTER`) → panier → créneau de retrait →
nom, téléphone → paiement en ligne ou au retrait → page de suivi (lien secret) avec le ticket.

### Commande

- États en ajout seul : `EN_PAIEMENT → PAYEE → EN_PREPARATION → PRETE → RETIREE`, ou
  `PAYEE_A_RETIRER → EN_PREPARATION → PRETE → RETIREE` ; `EXPIREE` et `ANNULEE`.
- Le contenu est recalculé par le serveur ; les montants du navigateur ne sont jamais lus. Prix et
  taux sont figés à la commande, avec `jeu_hash`. Une clé d'idempotence évite les doublons.
- Nom et téléphone vivent dans une table à part, effaçable (RGPD) : effacés 30 jours après le
  retrait **[choix]**. Ils ne figurent jamais dans un enregistrement scellé.

### Paiement en ligne

- Trait `PrestatairePaiement`, avec un prestataire **simulé** refusé en production (D-FON-09).
- `PAIEMENT_TENTATIVE` `INITIEE` scellée avant la redirection ; l'issue est lue auprès du
  prestataire ou reçue par notification authentifiée. Le retour du navigateur ne prouve rien.
- Paiement accepté : ticket scellé **une seule fois**, dans la même transaction que l'état `PAYEE`.
- Une commande expire 15 minutes après l'ouverture du paiement et libère son créneau **[choix]**.
  Un paiement accepté plus tard est quand même scellé et honoré, avec une alerte de surcharge.
- Le montant accepté doit égaler le total ; sinon rien n'est scellé, une alerte est levée.

### Paiement au retrait

Aucun enregistrement en ligne. La commande apparaît dans la file du poste, comme une commande à
table ; le poste l'encaisse par son chemin de vente normal (D-FON-03 b).

### Poste virtuel

- Source `WEB-<site>` : clés propres détenues par le serveur, genèse, compteur et JET propres.
- Écriture sous le verrou de tête (ADR 0002), par `MoteurCloture` et `ticket_canon`, comme un poste.
- Z automatique à la coupure ; M et A en cascade ; clôtures dues rattrapées avant toute vente datée.
- `REFERENTIEL_APPLIQUE` scellé avant le premier usage d'un jeu (CAT § 11).
- Annulation d'une vente payée : `ANNULATION` inverse exacte sur `WEB-<site>` et remboursement par
  le prestataire. Décidée au back-office ou par le MCP, avec motif et auteur.

### Créneaux

Par établissement : jours et heures d'ouverture, durée d'un créneau, commandes par créneau, délai
minimal. Réservation atomique. Un créneau est aussi fermé quand le planning le juge plein (partie 2).

### Ouverture du site

Refusée tant qu'il manque : mentions légales, conditions de vente, information sur les allergènes
(à fournir **avant** l'achat à distance ; le référentiel ne les porte pas encore, D-BOR-06).
Articles alcoolisés absents du site **[choix]**. Le bouton final exprime l'obligation de payer.
Ces règles entrent d'abord dans `docs/legal/obligations-caisse.md`, avec leur source vérifiée.

## Partie 2 : le planning

### Données

- **Temps par article** : durée fixe et durée par unité (secondes), poste venant du plan de salle ;
  à défaut, un temps par poste. Versionné comme le plan de salle, JET `PARAM_MODIFIE`.
- **Capacité par poste** : nombre de tâches menées de front.
- **Tâche** : issue d'une ligne de bon ou d'une commande du site, ou **tâche d'avance** saisie à la
  main (libellé, quantité, poste, échéance ; répétition par jours de la semaine).
- **États en ajout seul** : `A_FAIRE → EN_COURS → TERMINEE`, `ANNULEE`, avec l'affectation.
- **Préparateur** : prénom ou code, établissement, actif ou non. Aucune mesure de performance
  individuelle n'est affichée ni calculée **[choix, données de salariés]**.

### Calcul

Fonction pure et déterministe. Entrées : tâches, capacités, instant. Pour chaque tâche : début au
plus tard = heure promise − durée ; sans heure promise (salle, caisse), à faire dès réception.
Placement par urgence selon la capacité du poste. Sortie : ordre, début conseillé, fin prévue,
retard. Les lignes d'une même commande visent la même fin.

### Écrans

- **Préparateur** : « Maintenant », « Ensuite », « Tâches d'avance » ; prendre, terminer, rendre.
- **Responsable** : charge par poste et par créneau, retards, réaffectation, tâches d'avance.

```
FOUR                              12:04   2 en retard
▶ MAINTENANT   3 × Pizza reine      Site n°41 · pour 12:15   [Prendre]
  ENSUITE 12:08 1 × Lasagnes        Table 4                  [Prendre]
  D'AVANCE      20 × Pâtons         avant 17:00   Sam        [Terminer]
```

Terminer toutes les tâches d'un bon le passe à `PRET` ; l'écran de cuisine actuel reste utilisable
et les deux restent cohérents. Rien n'est fiscal, aucun prix n'est affiché.

## Contraintes

Règles de `CLAUDE.md`. Le périmètre fiscal change (nouvelle crate de scellement, source `WEB-`) :
noyau **3.0.0** et nouvelle justification à évaluer (règle 10).

## Reste à décider par l'utilisateur, sans bloquer le développement

Prestataire de paiement ; textes légaux et allergènes ; durée de conservation des coordonnées.
