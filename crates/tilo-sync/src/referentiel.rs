// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Téléchargement du référentiel (catalogue) publié par le serveur (schema-catalogue-prix § 6.4) :
//! tête de publication, manifeste du jeu, canons des versions manquantes.
//!
//! La publication `REFERENTIEL_PUBLIE` est vérifiée ici, **avant** tout autre téléchargement,
//! contre le trousseau du serveur ([`verifier_publication`] : chaîne `SRV-<etab>`, politique,
//! double signature ML-DSA-87 + ECDSA P-384) ; le manifeste doit avoir la racine annoncée. Les
//! canons ne sont que transportés : le poste en revérifie le SHA-512 et la racine du jeu
//! (`tilo_referentiel::JeuCatalogue::recu`) avant de l'appliquer (TECH-STO-03, LEG-SECU-01).

use std::collections::{BTreeMap, BTreeSet};

use reqwest::StatusCode;
use tilo_api_types::RefusDto;
use tilo_api_types::referentiel::{
    CLES_MAX_PAR_DEMANDE, CleVersionDto, DemandeVersionsDto, ManifesteDto, PublicationDto,
    VersionsDto,
};
use tilo_fiscal::chaine::{ContexteVerification, EnregistrementScelle};
use tilo_fiscal::hachage::Empreinte512;
use tilo_fiscal::referentiel::{
    ErreurReferentiel, PublicationJeu, decoder_manifeste, racine_jeu, verifier_publication,
};
use tilo_fiscal::signature::Verificateur;

use crate::{ClientSync, ErreurSync, erreur_complete};

/// Clé d'une version : (domaine, objet, version).
pub type CleVersion = (String, String, u32);

/// Jeu téléchargé : publication vérifiée, manifeste à la racine annoncée, canons manquants.
#[derive(Clone, Debug)]
pub struct JeuTelecharge {
    /// Enregistrement `REFERENTIEL_PUBLIE` (signatures vérifiées).
    pub publication: EnregistrementScelle,
    /// Détails de la publication.
    pub details: PublicationJeu,
    /// Manifeste canonique du jeu.
    pub manifeste: Vec<u8>,
    /// Canons des versions qui n'étaient pas déjà connues du poste (non encore revérifiés).
    pub canons: BTreeMap<CleVersion, Vec<u8>>,
}

impl ClientSync {
    /// Trousseau du serveur de confiance (vérification des publications relues du cache).
    #[must_use]
    pub fn trousseau_serveur(&self) -> &tilo_fiscal::trousseau::Trousseau {
        &self.config.trousseau_serveur
    }

    /// Télécharge le jeu publié pour `etablissement` (périmètre `POSTE`). `Ok(None)` si le jeu
    /// courant est déjà `connu` ou si rien n'est publié ; seules les versions absentes de
    /// `deja_connues` sont téléchargées.
    pub async fn telecharger_referentiel(
        &self,
        etablissement: &str,
        connu: Option<&Empreinte512>,
        deja_connues: &BTreeSet<CleVersion>,
    ) -> Result<Option<JeuTelecharge>, ErreurSync> {
        let base = format!(
            "{}/v1/etablissements/{etablissement}/referentiel",
            self.config.url_serveur
        );
        let mut url = format!("{base}/tete?perimetre=POSTE");
        if let Some(h) = connu {
            url.push_str("&connu=");
            url.push_str(&h.en_hex());
        }
        let Some(dto) = self.obtenir::<PublicationDto>(self.http.get(&url)).await? else {
            return Ok(None);
        };
        let publication = EnregistrementScelle::try_from(&dto.publication)
            .map_err(|e| ErreurSync::Protocole(e.to_string()))?;
        let verificateurs: Vec<&dyn Verificateur> = self
            .verificateurs
            .iter()
            .map(|v| v as &dyn Verificateur)
            .collect();
        let ctx = ContexteVerification {
            politiques: &self.politiques,
            trousseau: &self.config.trousseau_serveur,
            verificateurs: &verificateurs,
        };
        let (_, details) = verifier_publication(&publication, etablissement, "POSTE", &ctx)?;
        if connu == Some(&details.jeu_hash) {
            return Ok(None);
        }
        let hex = details.jeu_hash.en_hex();
        let manifeste = self
            .obtenir::<ManifesteDto>(self.http.get(format!("{base}/jeux/{hex}/manifeste")))
            .await?
            .ok_or_else(|| ErreurSync::Protocole("manifeste absent".to_owned()))?
            .octets()
            .map_err(|e| ErreurSync::Protocole(e.to_string()))?;
        let membres = decoder_manifeste(&manifeste)?;
        let racine = racine_jeu(&membres);
        if racine != details.jeu_hash {
            let court = |h: &Empreinte512| h.en_hex().chars().take(16).collect::<String>();
            return Err(ErreurReferentiel::RacineDifferente {
                calculee: court(&racine),
                publiee: court(&details.jeu_hash),
            }
            .into());
        }
        let manquantes: Vec<CleVersionDto> = membres
            .iter()
            .filter(|m| !deja_connues.contains(&(m.domaine.clone(), m.objet_id.clone(), m.version)))
            .map(|m| CleVersionDto {
                domaine: m.domaine.clone(),
                objet_id: m.objet_id.clone(),
                version: m.version,
            })
            .collect();
        let mut canons = BTreeMap::new();
        for paquet in manquantes.chunks(CLES_MAX_PAR_DEMANDE) {
            let corps = serde_json::to_vec(&DemandeVersionsDto {
                cles: paquet.to_vec(),
            })
            .map_err(|e| ErreurSync::Protocole(e.to_string()))?;
            let requete = self
                .http
                .post(format!("{base}/jeux/{hex}/versions"))
                .header("content-type", "application/json")
                .body(corps);
            let recues = self
                .obtenir::<VersionsDto>(requete)
                .await?
                .ok_or_else(|| ErreurSync::Protocole("versions absentes".to_owned()))?;
            for v in recues.versions {
                let canon = v
                    .canon()
                    .map_err(|e| ErreurSync::Protocole(e.to_string()))?;
                canons.insert((v.domaine, v.objet_id, v.version), canon);
            }
        }
        Ok(Some(JeuTelecharge {
            publication,
            details,
            manifeste,
            canons,
        }))
    }

    /// Envoie une requête (sans nouvelle tentative : la synchronisation descendante est relancée
    /// au cycle suivant). `Ok(None)` sur 304 ou 404 (rien de nouveau, rien de publié).
    async fn obtenir<T: serde::de::DeserializeOwned>(
        &self,
        requete: reqwest::RequestBuilder,
    ) -> Result<Option<T>, ErreurSync> {
        let reponse = requete.send().await.map_err(|e| ErreurSync::Reseau {
            tentatives: 1,
            derniere: erreur_complete(&e),
        })?;
        let statut = reponse.status();
        if statut == StatusCode::NOT_MODIFIED || statut == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        let corps = reponse
            .bytes()
            .await
            .map_err(|e| ErreurSync::Protocole(e.to_string()))?;
        if statut == StatusCode::OK {
            return serde_json::from_slice(&corps)
                .map(Some)
                .map_err(|e| ErreurSync::Protocole(format!("réponse illisible : {e}")));
        }
        let motif = serde_json::from_slice::<RefusDto>(&corps).map_or_else(
            |_| String::from_utf8_lossy(&corps).into_owned(),
            |r| r.motif,
        );
        match statut {
            StatusCode::FORBIDDEN => Err(ErreurSync::IdentiteRefusee(motif)),
            autre => Err(ErreurSync::Protocole(format!("statut {autre} : {motif}"))),
        }
    }
}
