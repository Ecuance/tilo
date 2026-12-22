# ADR 0006 — Site de vente en ligne : poste virtuel tenu par le serveur

- **Statut** : **proposé (2026-12-22)**. Déjà appliqué au code à titre provisoire ; l'acceptation revient à l'utilisateur.
- **Fonctionnalités** : F-WEB-01 à F-WEB-04, F-RES-07 ([fonctionnalites.md](../specifications/fonctionnalites.md)).
- **Exigences** : LEG-CHAMP-04, LEG-CHAMP-05, LEG-INALT-02, LEG-INALT-05, LEG-CLOT-01, LEG-WEB-01 à 03 ([obligations-caisse.md](../legal/obligations-caisse.md) § 5.12), TECH-JET-01, TECH-PAI-01.
- **Décisions du registre** : D-FON-03, D-FON-09, D-FON-16 à D-FON-21 ([decisions-ouvertes.md](../decisions-ouvertes.md)).
- **Documents liés** : [ADR 0001](0001-cryptographie-post-quantique.md), [ADR 0002](0002-allocation-sequences-et-verrous.md), [ADR 0005](0005-borne-commande-table.md), [modele-stockage.md](../conception/modele-stockage.md) § 7.6.

## Contexte

Un commerce veut vendre sur son site, avec paiement en ligne ou au retrait. Un système de caisse accessible en ligne est dans le champ de l'obligation (BOI-TVA-DECLA-30-10-30 § 30). La dispense par tempérament (§ 35 et § 37) suppose que **tous** les paiements passent par un établissement soumis au droit de communication : un magasin qui encaisse aussi des espèces n'y a pas droit. Tilo ne présume donc jamais la dispense.

Un site est exposé à Internet : il ne doit détenir ni clé de signature fiscale, ni accès à la base, ni pouvoir fixer un prix.

## Décision

1. **Une chaîne par site, tenue par le serveur.** Chaque site est une source fiscale `WEB-<site>`, avec ses propres clés ML-DSA-87 et ECDSA P-384, son JET et ses clôtures J, M et A. `tilo-poste-virtuel` écrit dans cette chaîne sous le verrou de tête (ADR 0002), avec les contrôles de contenu appliqués aux postes. Aucun lot n'est accepté pour cette source.
2. **Le site n'est qu'un client.** Il appelle `/v1/web/{site}/…` en mTLS avec un certificat `WEB-<site>`, qui n'ouvre que ses propres routes. Le serveur calcule prix, TVA et totaux par `tilo-carte`, comme la borne.
3. **Qui scelle la vente** (D-FON-03) : payée en ligne, la chaîne du site, dans la même transaction que l'état `PAYEE` ; payée au retrait, la chaîne du poste qui encaisse, après une réservation accordée par le serveur.
4. **Paiement** : la tentative est scellée avant l'envoi du client chez le prestataire, l'issue ensuite. Le prestataire est derrière un trait ; seul un prestataire simulé existe, refusé en production (D-FON-09).
5. **Annulation d'une vente payée** : le back-office, sans clé `WEB`, inscrit une demande en ajout seul (motif, auteur, second facteur). La tâche périodique du serveur l'exécute : remboursement idempotent, puis ticket inverse exact au nom de l'auteur. Le ticket d'origine n'est jamais touché.
6. **Commandes non fiscales** : commandes, créneaux, alertes, réservations et planning de cuisine sont en ajout seul, hors chaîne. Une commande à payer au retrait que personne ne vient chercher se clôt seule, sans écriture fiscale (D-FON-20).
7. **Site fermé par défaut** : aucune vente sans mentions légales, conditions de vente et information sur les allergènes saisies par l'exploitant. Tilo n'en propose aucun texte.

## Conséquences

- Critères touchés : **inaltérabilité** et **sécurisation** (nouvelle source scellée par le serveur). À couvrir par la justification initiale (règle 10) ; canon et catalogue du JET inchangés. Noyau fiscal 3.0.0 ([CHANGELOG-FISCAL.md](../../CHANGELOG-FISCAL.md)).
- Le serveur détient les clés de chaque site : sa compromission permettrait de sceller de fausses ventes, sans pouvoir réécrire celles déjà ancrées. Les clés sont des fichiers en attendant un HSM (MS § 5.2).
- Sans serveur, le site ne vend pas. Un poste hors ligne encaisse encore une commande déjà réservée.
- Lever la réservation d'un poste hors ligne expose à un double encaissement : l'action est réservée au responsable, avec avertissement et acceptation explicite du risque.
- L'annulation partielle d'une commande en ligne n'est pas prise en charge.

## Historique

| Date | Événement |
|---|---|
| 2026-12-22 | Rédaction, statut « proposé » |
