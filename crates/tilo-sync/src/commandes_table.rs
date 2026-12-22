// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Client des **commandes à table** (F-RES-12, ADR 0005) : le poste lit la file de son
//! établissement (commandes passées sur les bornes de table, appels et demandes d'addition) et y
//! **ajoute** des états (prise en charge, préparation, service, encaissement avec la référence du
//! ticket scellé, TECH-RES-02). Ces données ne sont pas fiscales (TECH-RES-01) : aucune preuve
//! n'est attendue du transport ; la vente reste celle du poste.

use reqwest::StatusCode;
use tilo_api_types::RefusDto;
use tilo_api_types::commandes_table::{ChangementEtatDto, CommandeTableDto, FileCommandesTableDto};
use tilo_api_types::web::{ActionRetraitDto, FileRetraitsDto};

use crate::{ClientSync, ErreurSync, erreur_complete};

impl ClientSync {
    /// File des commandes à table de `etablissement` (mTLS : poste réel de l'établissement).
    pub async fn file_commandes_table(
        &self,
        etablissement: &str,
    ) -> Result<FileCommandesTableDto, ErreurSync> {
        let url = format!(
            "{}/v1/etablissements/{etablissement}/commandes-table",
            self.config.url_serveur
        );
        let corps = self.requete_table(self.http.get(url)).await?;
        serde_json::from_slice(&corps)
            .map_err(|e| ErreurSync::Protocole(format!("réponse illisible : {e}")))
    }

    /// Ajoute un état à une commande de l'établissement ; rend la commande mise à jour.
    pub async fn changer_etat_commande_table(
        &self,
        etablissement: &str,
        commande_id: &str,
        changement: &ChangementEtatDto,
    ) -> Result<CommandeTableDto, ErreurSync> {
        let url = format!(
            "{}/v1/etablissements/{etablissement}/commandes-table/{commande_id}/etats",
            self.config.url_serveur
        );
        let corps =
            serde_json::to_vec(changement).map_err(|e| ErreurSync::Protocole(e.to_string()))?;
        let reponse = self
            .requete_table(
                self.http
                    .post(url)
                    .header("content-type", "application/json")
                    .body(corps),
            )
            .await?;
        serde_json::from_slice(&reponse)
            .map_err(|e| ErreurSync::Protocole(format!("réponse illisible : {e}")))
    }

    /// Inscrit le traitement d'une demande (appel, addition).
    pub async fn traiter_demande_table(
        &self,
        etablissement: &str,
        demande_id: i64,
    ) -> Result<(), ErreurSync> {
        let url = format!(
            "{}/v1/etablissements/{etablissement}/demandes-table/{demande_id}/traitee",
            self.config.url_serveur
        );
        self.requete_table(self.http.post(url)).await.map(|_| ())
    }

    /// Commandes du site à remettre au comptoir de `etablissement` (F-WEB-03).
    pub async fn file_retraits(&self, etablissement: &str) -> Result<FileRetraitsDto, ErreurSync> {
        let url = format!(
            "{}/v1/etablissements/{etablissement}/commandes-retrait",
            self.config.url_serveur
        );
        let corps = self.requete_table(self.http.get(url)).await?;
        serde_json::from_slice(&corps)
            .map_err(|e| ErreurSync::Protocole(format!("réponse illisible : {e}")))
    }

    /// Agit sur une commande du site : réservation, encaissement, remise (idempotent).
    pub async fn agir_sur_retrait(
        &self,
        etablissement: &str,
        commande_id: &str,
        action: &ActionRetraitDto,
    ) -> Result<(), ErreurSync> {
        let url = format!(
            "{}/v1/etablissements/{etablissement}/commandes-retrait/{commande_id}/actions",
            self.config.url_serveur
        );
        let corps = serde_json::to_vec(action).map_err(|e| ErreurSync::Protocole(e.to_string()))?;
        self.requete_table(
            self.http
                .post(url)
                .header("content-type", "application/json")
                .body(corps),
        )
        .await
        .map(|_| ())
    }

    /// Transmet des bons de préparation (cuisine, bar ; F-RES-02) à l'écran de cuisine du serveur
    /// (idempotent) ; rend le nombre de bons nouveaux.
    pub async fn envoyer_bons_preparation(
        &self,
        etablissement: &str,
        bons: &[tilo_api_types::restauration::BonPreparationDto],
    ) -> Result<u64, ErreurSync> {
        let url = format!(
            "{}/v1/etablissements/{etablissement}/bons-preparation",
            self.config.url_serveur
        );
        let corps = serde_json::to_vec(bons).map_err(|e| ErreurSync::Protocole(e.to_string()))?;
        let reponse = self
            .requete_table(
                self.http
                    .post(url)
                    .header("content-type", "application/json")
                    .body(corps),
            )
            .await?;
        let v: serde_json::Value = serde_json::from_slice(&reponse)
            .map_err(|e| ErreurSync::Protocole(format!("réponse illisible : {e}")))?;
        Ok(v.get("nouveaux")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0))
    }

    /// Envoie une requête sans nouvelle tentative (la file est relue au cycle suivant) et rend
    /// le corps d'une réponse 2xx.
    async fn requete_table(&self, requete: reqwest::RequestBuilder) -> Result<Vec<u8>, ErreurSync> {
        let reponse = requete.send().await.map_err(|e| ErreurSync::Reseau {
            tentatives: 1,
            derniere: erreur_complete(&e),
        })?;
        let statut = reponse.status();
        let corps = reponse
            .bytes()
            .await
            .map_err(|e| ErreurSync::Protocole(e.to_string()))?
            .to_vec();
        if statut.is_success() {
            return Ok(corps);
        }
        let motif = serde_json::from_slice::<RefusDto>(&corps).map_or_else(
            |_| String::from_utf8_lossy(&corps).into_owned(),
            |r| format!("{} : {}", r.code, r.motif),
        );
        match statut {
            StatusCode::FORBIDDEN => Err(ErreurSync::IdentiteRefusee(motif)),
            autre => Err(ErreurSync::Protocole(format!("statut {autre} : {motif}"))),
        }
    }
}
