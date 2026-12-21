// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Poste simulé : un vrai `PosteNoyau` ouvert sur le dossier de démonstration d'un poste
//! enrôlé (`tilo-poste.json`, clés `cles-developpement/`, certificat mTLS, clés publiques du
//! serveur), avec une horloge manuelle et un relais réseau propre (coupure possible).

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rustls::RootCertStore;
use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use tilo_domain::catalogue::{Canal, RegimeConsommation, TerritoireTva};
use tilo_domain::reglement::{FamilleMoyen, MoyenPaiement, MoyensPaiement};
use tilo_domain::valeurs::{Code, Libelle};
use tilo_enrolement::{ConfigPosteFichier, DossierPoste, SyncFichier};
use tilo_fiscal::cloture::{Exercice, ParametresCloture};
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::jet::{EvenementJet, VersionLogicielle};
use tilo_fiscal::numerotation::{Seq, Siren, SourceId, TypeEnr};
use tilo_fiscal::signature::AlgId;
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_fiscal::ticket::Etablissement;
use tilo_fiscal::trousseau::{CleVerification, Trousseau};
use tilo_poste_noyau::ipc::EtatPoste;
use tilo_poste_noyau::{
    AuthentificateurMemoire, CatalogueReferentiel, ConfigPoste, HorlogeManuelle, InstantPoste,
    Operateur, OrigineClotureAuto, PosteNoyau, RoleOperateur, Services, SignatairesLogiciels,
    TacheSync,
};
use tilo_referentiel::ParametresVente;
use tilo_store_local::{FileEnvoi as _, OptionsOuverture, StoreLocal, nom_fichier};
use tilo_store_pg::organisation::PosteEnregistre;
use tilo_sync::{ClientSync, ConfigSync};

use crate::ErreurSimulation;
use crate::relais::Relais;
use crate::serveur::ServeurSimule;

/// Opérateur caissier du simulateur.
pub const CAISSIER: (&str, &str) = ("SIM-CAISSE", "1234");
/// Responsable du simulateur.
pub const RESPONSABLE: (&str, &str) = ("SIM-RESP", "9999");

/// Rôle du poste dans la salle (fiche d'organisation, REF § 13.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profil {
    /// Caisse de salle : tables servies sur place.
    Salle,
    /// Comptoir : vente à emporter, quelques clients au comptoir.
    Comptoir,
    /// Bar : boissons, apéritifs, cafés.
    Bar,
}

impl Profil {
    /// Profil d'après son code (`SALLE`, `COMPTOIR`, `BAR`).
    #[must_use]
    pub fn depuis_code(code: &str) -> Option<Self> {
        match code {
            "SALLE" => Some(Profil::Salle),
            "COMPTOIR" => Some(Profil::Comptoir),
            "BAR" => Some(Profil::Bar),
            _ => None,
        }
    }

    /// Code du profil.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Profil::Salle => "SALLE",
            Profil::Comptoir => "COMPTOIR",
            Profil::Bar => "BAR",
        }
    }
}

fn conf(e: impl core::fmt::Display) -> ErreurSimulation {
    ErreurSimulation::Configuration(e.to_string())
}

/// Version logicielle du simulateur : semver + SHA-512 du binaire (CLAUDE.md règle 10).
pub fn version_logicielle() -> Result<VersionLogicielle, ErreurSimulation> {
    tilo_version::version_binaire(env!("CARGO_PKG_VERSION")).map_err(conf)
}

/// Instant du poste à `minutes` (+ `secondes`) après minuit, heure locale de la journée `date`
/// (décalage fixe `tz_min`, comme `HorlogeSysteme`).
pub fn instant_local(
    date: DateMetier,
    minutes: u32,
    secondes: u32,
    tz_min: i16,
) -> Result<InstantPoste, ErreurSimulation> {
    let minuit = Horodatage::depuis_rfc3339(&format!("{}T00:00:00.000Z", date.en_texte()))
        .map_err(conf)?
        .ms_unix();
    let local = i64::from(minutes) * 60_000 + i64::from(secondes) * 1_000;
    let ms = minuit + local - i64::from(tz_min) * 60_000;
    Ok(InstantPoste {
        horodatage: Horodatage::depuis_ms_unix(ms).map_err(conf)?,
        tz_min,
        date_metier: date,
    })
}

/// Date et heure (ms) du dernier événement JET de la chaîne réelle d'un poste, lues dans sa base
/// locale (vérifiée à l'ouverture) ; `None` pour un poste jamais démarré.
pub fn derniere_activite(
    dossier: &DossierPoste,
    source: &SourceId,
) -> Result<Option<(DateMetier, i64)>, ErreurSimulation> {
    let chemin = dossier.repertoire.join(nom_fichier(source));
    if !chemin.exists() {
        return Ok(None);
    }
    let store = StoreLocal::ouvrir(&chemin, Mode::Reel, OptionsOuverture::default())
        .map_err(|e| poste_err(source, e))?;
    let debut = Seq::depuis_lecture(1).map_err(|e| poste_err(source, e))?;
    let chaine = store
        .lire_chaine(source, debut, usize::MAX)
        .map_err(|e| poste_err(source, e))?;
    Ok(chaine
        .iter()
        .rev()
        .filter(|e| e.en_tete.type_enr == TypeEnr::JET)
        .find_map(|e| EvenementJet::depuis_canon(&e.canon).ok())
        .map(|ev| (ev.date_metier, ev.horodatage.ms_unix())))
}

/// Vrai si la base locale du poste contient un enregistrement acquitté par un serveur (le poste
/// est alors lié à cette chaîne serveur : accusés signés par elle).
fn deja_acquitte(dossier: &DossierPoste, source: &SourceId) -> Result<bool, ErreurSimulation> {
    let chemin = dossier.repertoire.join(nom_fichier(source));
    if !chemin.exists() {
        return Ok(false);
    }
    let store = StoreLocal::ouvrir(&chemin, Mode::Reel, OptionsOuverture::default())
        .map_err(|e| poste_err(source, e))?;
    Ok(store
        .dernier_acquitte(source)
        .map_err(|e| poste_err(source, e))?
        .is_some())
}

fn poste_err(source: &SourceId, e: impl core::fmt::Display) -> ErreurSimulation {
    ErreurSimulation::Poste {
        source_id: source.as_str().to_owned(),
        detail: e.to_string(),
    }
}

fn lire(chemin: &str) -> Result<Vec<u8>, ErreurSimulation> {
    std::fs::read(chemin).map_err(|e| conf(format!("{chemin} : {e}")))
}

/// Clés publiques du serveur (ML-DSA-87 et ECDSA P-384, SPKI DER du dossier) et trousseau.
pub fn trousseau_serveur(
    sync: &SyncFichier,
) -> Result<(Trousseau, Vec<CleVerification>), ErreurSimulation> {
    let id = SourceId::nouveau(&sync.serveur_id).map_err(conf)?;
    let mut t = Trousseau::new();
    let mut cles = Vec::new();
    for (alg, chemin) in [
        (AlgId::ML_DSA_87, &sync.cle_serveur_ml_dsa_87),
        (AlgId::ECDSA_P384_SHA384, &sync.cle_serveur_ecdsa_p384),
    ] {
        let cle = CleVerification::nouvelle(alg, lire(chemin)?, Some(id.clone()));
        cles.push(cle.clone());
        t.ajouter(cle).map_err(conf)?;
    }
    Ok((t, cles))
}

/// Client de synchronisation du poste vers `url` (relais), mTLS avec le certificat du dossier.
fn client(
    sync: &SyncFichier,
    url: &str,
    trousseau: Trousseau,
) -> Result<ClientSync, ErreurSimulation> {
    let mut racines = RootCertStore::empty();
    for c in CertificateDer::pem_slice_iter(&lire(&sync.ca_serveur)?) {
        racines.add(c.map_err(conf)?).map_err(conf)?;
    }
    let chaine = CertificateDer::pem_slice_iter(&lire(&sync.certificat_poste)?)
        .collect::<Result<Vec<_>, _>>()
        .map_err(conf)?;
    let cle = PrivateKeyDer::from_pem_slice(&lire(&sync.cle_poste)?).map_err(conf)?;
    let tls = tilo_tls::config_client(racines, chaine, cle).map_err(conf)?;
    let mut config = ConfigSync::nouvelle(
        url,
        SourceId::nouveau(&sync.serveur_id).map_err(conf)?,
        trousseau,
    );
    config.tentatives_max = 1;
    config.delai_initial = Duration::from_millis(50);
    config.delai_max = Duration::from_millis(500);
    config.delai_requete = Duration::from_secs(15);
    ClientSync::nouveau(config, tls).map_err(conf)
}

fn moyens() -> Result<MoyensPaiement, ErreurSimulation> {
    let mp = |c: &str, l: &str, famille: FamilleMoyen, rendu: bool| {
        Ok::<_, ErreurSimulation>(MoyenPaiement {
            code: Code::nouveau(c).map_err(conf)?,
            libelle: Libelle::nouveau(l).map_err(conf)?,
            famille,
            rendu_autorise: rendu,
            remboursement_autorise: true,
            actif: true,
        })
    };
    MoyensPaiement::nouveau(vec![
        mp("ESPECES", "Espèces", FamilleMoyen::Especes, true)?,
        mp("CB", "Carte bancaire", FamilleMoyen::Electronique, false)?,
    ])
    .map_err(conf)
}

fn authentificateur() -> AuthentificateurMemoire {
    AuthentificateurMemoire::nouveau()
        .avec(
            Operateur {
                id: CAISSIER.0.to_owned(),
                nom_affiche: "Caissier (simulation)".to_owned(),
                role: RoleOperateur::Caissier,
            },
            CAISSIER.1,
        )
        .avec(
            Operateur {
                id: RESPONSABLE.0.to_owned(),
                nom_affiche: "Responsable (simulation)".to_owned(),
                role: RoleOperateur::Responsable,
            },
            RESPONSABLE.1,
        )
}

fn date(texte: &str) -> Result<DateMetier, ErreurSimulation> {
    DateMetier::depuis_texte(texte).map_err(conf)
}

fn territoire(code: &str) -> Result<TerritoireTva, ErreurSimulation> {
    Ok(match code {
        "METROPOLE" => TerritoireTva::Metropole,
        "CORSE" => TerritoireTva::Corse,
        "DOM_GMR" => TerritoireTva::DomGmr,
        "DOM_GM" => TerritoireTva::DomGm,
        autre => return Err(conf(format!("territoire {autre} inconnu"))),
    })
}

fn regime(code: &str) -> Result<RegimeConsommation, ErreurSimulation> {
    Ok(match code {
        "SUR_PLACE" => RegimeConsommation::SurPlace,
        "A_EMPORTER" => RegimeConsommation::AEmporter,
        "LIVRAISON" => RegimeConsommation::Livraison,
        "SANS_OBJET" => RegimeConsommation::SansObjet,
        autre => return Err(conf(format!("régime {autre} inconnu"))),
    })
}

/// Configuration du noyau d'après `tilo-poste.json` (mêmes règles que le poste Tauri).
fn config_poste(
    repertoire: &Path,
    f: &ConfigPosteFichier,
    version: VersionLogicielle,
) -> Result<ConfigPoste, ErreurSimulation> {
    let exercice = |e: &tilo_enrolement::ExerciceFichier| {
        Ok::<_, ErreurSimulation>(Exercice {
            id: e.id.clone(),
            debut: date(&e.debut)?,
            fin: date(&e.fin)?,
        })
    };
    Ok(ConfigPoste {
        repertoire: repertoire.to_path_buf(),
        source: SourceId::nouveau(&format!("P-{}-{}", f.etab_id, f.poste)).map_err(conf)?,
        source_formation: SourceId::nouveau(&format!("F-{}-{}", f.etab_id, f.poste))
            .map_err(conf)?,
        libelle_poste: f.libelle_poste.clone(),
        etab_id: f.etab_id.clone(),
        etablissement: Etablissement {
            siren: Siren::nouveau(&f.etablissement.siren).map_err(conf)?,
            siret: f.etablissement.siret.clone(),
            nom: f.etablissement.nom.clone(),
            adresse: f.etablissement.adresse.clone(),
        },
        exercice: exercice(&f.exercice)?,
        exercices_suivants: f
            .exercices_suivants
            .iter()
            .map(exercice)
            .collect::<Result<_, _>>()?,
        mise_en_service: date(&f.mise_en_service)?,
        parametres_cloture: ParametresCloture {
            fuseau: f.fuseau.clone(),
            heure_coupure: f.heure_coupure.clone(),
            version_param: 1,
        },
        version,
        justification_version: f.justification_version.clone(),
        moyens: moyens()?,
        seuil_ecart: f.seuil_ecart,
    })
}

/// Poste en cours de simulation.
pub struct PosteSimule {
    /// Fiche d'organisation (serveur).
    pub fiche: PosteEnregistre,
    /// Profil.
    pub profil: Profil,
    /// Source réelle.
    pub source: SourceId,
    /// Dossier de démonstration.
    pub dossier: DossierPoste,
    /// Configuration lue.
    pub config: ConfigPosteFichier,
    /// Noyau du poste.
    pub noyau: PosteNoyau,
    /// Catalogue (référentiel du serveur).
    pub catalogue: Arc<CatalogueReferentiel>,
    /// Horloge manuelle.
    pub horloge: Arc<HorlogeManuelle>,
    /// Signataires de la chaîne réelle.
    pub signataires: Arc<SignatairesLogiciels>,
    /// Trousseau du serveur.
    pub trousseau: Trousseau,
    /// Clés publiques du serveur.
    pub cles_serveur: Vec<CleVerification>,
    /// Relais réseau.
    pub relais: Relais,
    client_referentiel: ClientSync,
    tache: Option<TacheSync>,
    dernier_ms: i64,
}

impl core::fmt::Debug for PosteSimule {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("PosteSimule")
            .field("source", &self.source)
            .field("profil", &self.profil)
            .finish_non_exhaustive()
    }
}

impl PosteSimule {
    /// Ouvre le poste `fiche` à l'instant `depart` : démarrage vérifié du noyau, Z de secours si
    /// une journée antérieure n'est pas close, contrôle de la tête du serveur (jamais en avance
    /// sur la base locale : sinon dossier local périmé, refus), référentiel relu puis
    /// synchronisé, synchronisation montante en tâche de fond.
    pub async fn ouvrir(
        fiche: PosteEnregistre,
        racine: &Path,
        serveur: &ServeurSimule,
        depart: InstantPoste,
    ) -> Result<Self, ErreurSimulation> {
        let source = SourceId::nouveau(&fiche.source).map_err(conf)?;
        let profil = Profil::depuis_code(&fiche.profil)
            .ok_or_else(|| conf(format!("profil {} inconnu", fiche.profil)))?;
        let dossier = DossierPoste::nouveau(racine, source.as_str());
        // Poste jamais démarré préparé pour une autre chaîne serveur : rattaché à la chaîne de
        // son établissement (configuration seulement) ; refusé s'il a déjà une base locale.
        let base_locale = deja_acquitte(&dossier, &source)?;
        let (spki_pq, spki_cl) = serveur.serveur.spki_publics();
        if dossier
            .rattacher_serveur(
                serveur.serveur.source_id().as_str(),
                &spki_pq,
                &spki_cl,
                base_locale,
            )
            .map_err(conf)?
        {
            tracing::warn!(%source, serveur = %serveur.serveur.source_id(), "poste rattaché à la chaîne de son établissement");
        }
        let config = dossier.lire_config().map_err(conf)?;
        let pe = |e: tilo_enrolement::ErreurPki| poste_err(&source, e);
        let (pq, cl) = dossier.charger_cles("reel").map_err(pe)?;
        let (fpq, fcl) = dossier.charger_cles("formation").map_err(pe)?;
        let signataires = Arc::new(SignatairesLogiciels::depuis(pq, cl));
        let horloge = Arc::new(HorlogeManuelle::nouvelle(depart));
        let dernier_ms = depart.horodatage.ms_unix();
        let parametres = ParametresVente {
            etablissement: config.etab_id.clone(),
            territoire: territoire(&config.vente.territoire)?,
            regime_defaut: regime(&config.vente.regime_defaut)?,
            canal: Canal::Caisse,
        };
        let regimes = config
            .vente
            .regimes_proposes
            .iter()
            .map(|r| regime(r))
            .collect::<Result<Vec<_>, _>>()?;
        let catalogue = Arc::new(CatalogueReferentiel::nouveau(parametres).avec_regimes(regimes));
        let services = Services {
            horloge: horloge.clone(),
            authentificateur: Arc::new(authentificateur()),
            catalogue: catalogue.clone(),
            signataires: signataires.clone(),
            signataires_formation: Arc::new(SignatairesLogiciels::depuis(fpq, fcl)),
        };
        let cfg = config_poste(&dossier.repertoire, &config, version_logicielle()?)?;
        let noyau = PosteNoyau::demarrer(cfg, services).map_err(|e| poste_err(&source, e))?;
        noyau
            .cloture_automatique(OrigineClotureAuto::Demarrage)
            .map_err(|e| poste_err(&source, e))?;

        // Tête du serveur : jamais en avance sur la base locale (sinon fourche, refus).
        let local = noyau
            .etat()
            .map_err(|e| poste_err(&source, e))?
            .reel
            .tete
            .seq;
        let tete = serveur.depot.tete(&source).await?.ok_or_else(|| {
            conf(format!(
                "{source} n'est pas enrôlé auprès du serveur (poste_enroler)"
            ))
        })?;
        if tete.bloquee {
            return Err(ErreurSimulation::Synchronisation(format!(
                "{source} est bloqué par le serveur (divergence inscrite au JET)"
            )));
        }
        if tete.dernier_seq > local {
            return Err(ErreurSimulation::Synchronisation(format!(
                "{source} : le serveur connaît la position {} mais la base locale s'arrête à {local} \
                 (dossier local remplacé ou restauré) : refus de créer une fourche",
                tete.dernier_seq
            )));
        }

        let relais = Relais::demarrer(serveur.adresse)
            .await
            .map_err(|e| ErreurSimulation::Serveur(e.to_string()))?;
        let url = format!("https://{}", relais.adresse());
        let (trousseau, cles_serveur) = trousseau_serveur(&config.synchronisation)?;
        let client_referentiel = client(&config.synchronisation, &url, trousseau.clone())?;
        let client_sync = client(&config.synchronisation, &url, trousseau.clone())?;
        noyau
            .charger_referentiel(&catalogue, &trousseau)
            .map_err(|e| poste_err(&source, e))?;
        noyau
            .synchroniser_referentiel(&client_referentiel, &catalogue)
            .await
            .map_err(|e| poste_err(&source, e))?;
        if catalogue
            .jeu_courant()
            .map_err(|e| poste_err(&source, e))?
            .is_none()
        {
            return Err(conf(format!(
                "aucun catalogue publié pour l'établissement {} (catalogue_publier)",
                config.etab_id
            )));
        }
        let tache = noyau.demarrer_synchronisation(client_sync, Duration::from_millis(300));
        Ok(PosteSimule {
            fiche,
            profil,
            source,
            dossier,
            config,
            noyau,
            catalogue,
            horloge,
            signataires,
            trousseau,
            cles_serveur,
            relais,
            client_referentiel,
            tache: Some(tache),
            dernier_ms,
        })
    }

    /// Erreur rattachée à ce poste.
    pub fn erreur(&self, e: impl core::fmt::Display) -> ErreurSimulation {
        poste_err(&self.source, e)
    }

    /// Règle l'horloge à `minutes` (heure locale) de la journée `date`, en garantissant un temps
    /// strictement croissant sur le poste (une seconde de plus si nécessaire).
    pub fn regler(&mut self, date: DateMetier, minutes: u32) -> Result<(), ErreurSimulation> {
        let mut inst = instant_local(date, minutes, 0, self.config.decalage_minutes)?;
        if inst.horodatage.ms_unix() <= self.dernier_ms {
            inst.horodatage = Horodatage::depuis_ms_unix(self.dernier_ms + 1_000).map_err(conf)?;
        }
        self.dernier_ms = inst.horodatage.ms_unix();
        self.horloge.regler(inst).map_err(|e| self.erreur(e))
    }

    /// Synchronisation descendante du référentiel (nouvelle publication éventuelle).
    pub async fn rafraichir_referentiel(&self) -> Result<(), ErreurSimulation> {
        self.noyau
            .synchroniser_referentiel(&self.client_referentiel, &self.catalogue)
            .await
            .map(|_| ())
            .map_err(|e| self.erreur(e))
    }

    /// Cycle de synchronisation des commandes à table (mTLS) : changements d'état en attente
    /// envoyés, puis file `commandes-table` de l'établissement relue.
    pub async fn synchroniser_commandes_table(&self) -> Result<usize, ErreurSimulation> {
        self.noyau
            .synchroniser_commandes_table(&self.client_referentiel)
            .await
            .map_err(|e| self.erreur(e))
    }

    /// Déclenche un cycle de synchronisation montante.
    pub fn synchroniser(&self) {
        if let Some(t) = &self.tache {
            t.declencher();
        }
    }

    /// Attend une condition sur l'état du poste (la tâche de fond travaille en parallèle).
    pub async fn attendre(
        &self,
        quoi: &str,
        delai: Duration,
        cond: impl Fn(&EtatPoste) -> bool,
    ) -> Result<EtatPoste, ErreurSimulation> {
        let debut = Instant::now();
        loop {
            let e = self.noyau.etat().map_err(|e| self.erreur(e))?;
            if cond(&e) {
                return Ok(e);
            }
            if debut.elapsed() > delai {
                return Err(ErreurSimulation::Synchronisation(format!(
                    "{} : délai dépassé ({quoi}) ; en attente : {}, dernière erreur : {}",
                    self.source,
                    e.en_attente_sync,
                    e.derniere_erreur_sync.unwrap_or_default()
                )));
            }
            self.synchroniser();
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    /// Arrête la synchronisation et le noyau (base fermée : export possible).
    pub async fn arreter(mut self) -> Result<PosteArrete, ErreurSimulation> {
        if let Some(t) = self.tache.take() {
            t.arreter().await;
        }
        self.noyau
            .arreter()
            .map_err(|e| poste_err(&self.source, e))?;
        Ok(PosteArrete {
            source: self.source,
            dossier: self.dossier,
            signataires: self.signataires,
            cles_serveur: self.cles_serveur,
        })
    }
}

/// Poste arrêté, prêt pour l'export de contrôle.
#[derive(Debug)]
pub struct PosteArrete {
    /// Source réelle.
    pub source: SourceId,
    /// Dossier.
    pub dossier: DossierPoste,
    /// Signataires de la chaîne réelle (clés publiques de l'ancre).
    pub signataires: Arc<SignatairesLogiciels>,
    /// Clés publiques du serveur (accusés, publications).
    pub cles_serveur: Vec<CleVerification>,
}
