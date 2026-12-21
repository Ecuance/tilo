// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! # tilo-e2e — tests de bout en bout (aucun code livré)
//!
//! Scénarios qui assemblent des binaires (`tilo-serveur`, `tilo-borne`, `tilo-backoffice`) et
//! des bibliothèques du poste (`tilo-sync`, `tilo-poste-noyau`) : synchronisation mTLS
//! ML-KEM-1024 et accusés signés (TECH-SYNC), référentiel publié lu par un poste, commandes à
//! table (F-RES-12), édition du catalogue au back-office. Les tests sont dans `tests/` ; ceux
//! marqués `_pg` exigent `TILO_TEST_DATABASE_URL`.
