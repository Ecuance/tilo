# ADR 0005 — Borne de commande à table

- **Statut** : **accepté (2026-12-21)**, par délégation (« enchaîne mes demandes et prends les décisions pour ne pas interrompre les tâches »). Décisions détaillées D-BOR-01 à D-BOR-07 au [registre](../decisions-ouvertes.md).
- **Fonctionnalité** : F-RES-12 ([fonctionnalites.md](../specifications/fonctionnalites.md)).
- **Exigences** : TECH-RES-01 à 03 ([obligations-caisse.md](../legal/obligations-caisse.md) § 7.2), LEG-DATA-03, LEG-CHAMP-04, TECH-JET-01.
- **Documents liés** : [ADR 0001](0001-cryptographie-post-quantique.md), [ADR 0004](0004-stack-ihm-et-acces-donnees.md), [inalterabilite-jet.md](../conception/inalterabilite-jet.md) § 2.4.

## Contexte

Un restaurateur veut que le client commande depuis sa table, sans ressaisie par le personnel. La commande ne doit ni contourner la caisse ni créer de données fiscales hors d'une source enrôlée. Le pilotage par l'IA impose que l'équipement des tables (jetons, QR codes, révocation) se fasse sans manipulation manuelle.

## Décision

1. **Application `apps/tilo-borne`** (propriétaire) : PWA React 19 + Astryx (bun, Vite) servie par un backend axum. Le backend lit le référentiel publié (même jeu revérifié que les postes) et calcule prix, TVA et totaux par `tilo-domain` / `tilo-referentiel` (canal `CAISSE`, régime `SUR_PLACE`). React n'affiche que (ADR 0004, décision 1).
2. **Une borne par table** : jeton aléatoire `tilo_borne_<16 hex>_<64 hex>` (aléa `aws-lc-rs`), conservé en **empreinte SHA-512**, remis une seule fois dans le fragment d'URL du QR code (`#jeton=`, jamais envoyé dans une URL ni un Referer), puis présenté en `Authorization: Bearer`. La table est déduite du jeton.
3. **Commande non fiscale** (TECH-RES-01) : catégorie C, schéma `borne` en **ajout seul** (triggers), numéro d'affichage non fiscal. États `RECUE → PRISE_EN_CHARGE → EN_PREPARATION → SERVIE → ENCAISSEE | ANNULEE`, en avant seulement ; `ENCAISSEE` cite le ticket (TECH-RES-02).
4. **Encaissement par un poste** : file en lecture sur `tilo-serveur` (mTLS, postes réels de l'établissement seulement), lue par `tilo-sync` ; le poste reprend la commande dans un panier vide en **rejouant** les lignes sur son catalogue (TECH-RES-03), puis encaisse normalement : ticket chaîné et doublement signé. Reprise interdite en mode formation.
5. **Administration par l'IA** : outils MCP `borne_enregistrer` (une borne par table, jeton, URL, QR SVG), `bornes_lister`, `borne_revoquer` (`confirmer = true`) ; droit `CATALOGUE_GERER` ; JET `PARAM_MODIFIE` (table `borne.borne`) dans la même transaction.
6. **Transport** : HTTPS natif TLS 1.3 avec les seuls groupes ML-KEM-1024 et AES-256-GCM (crate `tilo-tls`). HTTP clair seulement en boucle locale (développement).
7. **Paiement à table : V2**. Une borne avec fonction de règlement entre dans le champ (LEG-CHAMP-04) : elle sera un poste virtuel enrôlé (chaîne, clés, JET), F-ENC-19.

## Conséquences

- Aucune nouvelle donnée fiscale hors des postes : la justification fiscale (règle 10) n'est **pas** touchée par la borne elle-même. Le poste gagne une reprise de panier qui passe par le chemin de vente existant (ajout de lignes résolues, validation) : pas de nouveau canon ni de nouveau code JET.
- Le JET serveur reçoit des `PARAM_MODIFIE` supplémentaires (enregistrements et révocations de bornes).
- Compatibilité navigateur de ML-KEM-1024 seul : non garantie sur tous les téléphones (D-BOR-03) ; repli prévu par un mandataire TLS conforme à l'ADR 0001, comme le back-office.
- Les changements d'état saisis au poste sont conservés sur disque et renvoyés après un redémarrage. Une commande déjà encaissée est reconnue par la table locale `encaissement`, écrite avec le ticket : elle ne peut pas être encaissée deux fois (précision du 2026-12-22).
