# tilo-referentiel

Jeu de catalogue Tilo, **sans I/O**, partagé par le serveur (import, publication) et le poste
(vérification, application) — `docs/conception/schema-catalogue-prix.md` § 4 à § 7, D-CAT-20.

- `modele` : versions datées en ajout seul (catégories, classes fiscales, articles, séries de taux,
  matrice classe × régime × territoire, listes `BASE` et d'établissement, séries de prix,
  promotions simples), canon `REF_VERSION` et `hash_contenu` SHA-512 ; libellé et ordre des
  catégories, libellé des listes (CAT § 5) facultatifs et omis du canon quand ils sont absents ;
- `jeu` : jeu d'un établissement (versions en vigueur et futures), manifeste et racine de Merkle
  (`tilo_fiscal::referentiel`), réception **vérifiée** d'un jeu (I-CAT-25) ;
- `instantane` : sélection à l'instant d'ajout de la ligne (bascules programmées appliquées hors
  ligne), `InstantaneCatalogue` de `tilo-domain` et résolution prix + taux ;
- `edition` : nouvelles versions saisies au back-office. Réductions annoncées (LEG-CAT-11, I-CAT-23) :
  `prix_reference_30j` (plus bas prix des 30 jours, tous établissements, au poste et sur le site),
  `verifier_reduction_annoncee` (à la saisie : le prix obtenu doit être sous la référence) et
  `references_en_baisse` (avant publication : références devenues trop hautes avant le début) ;
- `import` / `exemple` : fichier JSON importé par `tilo-catalogue` et catalogue de test
  (`exemples/catalogue-test.json`).

Chaîne complète : `tilo-catalogue importer` (JET serveur `PARAM_MODIFIE` /
`PARAM_FISCAL_MODIFIE`) → `tilo-catalogue publier --auteur <compte>` (JET `REFERENTIEL_PUBLIE` doublement signé, avec son auteur)
→ `GET /v1/etablissements/{etab}/referentiel/…` (mTLS) → `tilo-sync` → `PosteNoyau::
appliquer_referentiel` (JET poste `REFERENTIEL_APPLIQUE`, cache `referentiel-<source>.db`).

Montants en centimes, quantités en millièmes, taux en points de base : aucun flottant.
Licence : `LicenseRef-Tilo-Proprietaire`.
