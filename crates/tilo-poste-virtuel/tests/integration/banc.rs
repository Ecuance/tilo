// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Banc : base neuve, chaîne serveur, catalogue publié pour le site, poste virtuel ouvert.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use tilo_carte::calcul::{CatalogueVente, InstantVente, MOYEN_EN_LIGNE};
use tilo_carte::fuseau::Fuseau;
use tilo_domain::catalogue::Canal;
use tilo_domain::catalogue::{RegimeConsommation, TerritoireTva};
use tilo_domain::commandes_table::{LigneCommandeTableDto, LigneDemandeeDto, RefTicketDto};
use tilo_domain::reglement::ReglementSaisi;
use tilo_domain::valeurs::{Code, Montant};
use tilo_domain::vente::TicketValide;
use tilo_fiscal::auteur::{AuteurAction, OrigineAction};
use tilo_fiscal::chaine::EnregistrementScelle;
use tilo_fiscal::cloture::{ClotureScellee, Exercice, ParametresCloture};
use tilo_fiscal::jet::{EvenementJet, RefOperateur, VersionLogicielle};
use tilo_fiscal::numerotation::{Siren, SourceId, TypeEnr};
use tilo_fiscal::paiement::{PhaseTentative, TerminalRef};
use tilo_fiscal::signature::{SignataireEcdsaP384, SignataireMlDsa87};
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_fiscal::ticket::Etablissement;
use tilo_poste_virtuel::{
    ClesPosteVirtuel, ErreurPosteVirtuel, IssuePaiement, PaiementInitie, PosteVirtuel,
    ReglagesPosteVirtuel,
};
use tilo_referentiel::exemple::CATALOGUE_TEST_JSON;
use tilo_referentiel::import::FichierCatalogue;
use tilo_referentiel::{JeuCatalogue, ParametresVente};
use tilo_scellement::moteur::ParametresMoteur;
use tilo_store_pg::vente_en_ligne::{
    CleCommandeWeb, ClientWeb, CommandeWeb, DefinitionSite, ModePaiementWeb, NouvelleCommandeWeb,
    ReceptionCommandeWeb, RegleCreneau,
};
use tilo_store_pg::{ChaineServeur, DepotPg};

static COMPTEUR: AtomicU32 = AtomicU32::new(0);
static VERROU: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub const SOURCE: &str = "WEB-SHOP1";
/// Lundi 2027-01-04, 09:00 à Paris.
pub const OUVERTURE: &str = "2027-01-04T08:00:00.000Z";

pub fn h(texte: &str) -> Horodatage {
    Horodatage::depuis_rfc3339(texte).unwrap()
}

pub fn jour(a: u16, m: u8, j: u8) -> DateMetier {
    DateMetier::nouvelle(a, m, j).unwrap()
}

pub fn version(build: &str) -> VersionLogicielle {
    VersionLogicielle::nouvelle(&format!("0.1.0+{}", build.repeat(64))).unwrap()
}

pub fn responsable() -> RefOperateur {
    RefOperateur {
        id: "RESP-1".to_owned(),
        nom_affiche: "Responsable".to_owned(),
    }
}

async fn base_neuve() -> Option<(DepotPg, String)> {
    let url = tilo_essais_pg::url_de_test()?;
    let _garde = VERROU.lock().await;
    let nom = format!(
        "tilo_t_{}_{}",
        std::process::id(),
        COMPTEUR.fetch_add(1, Ordering::SeqCst)
    );
    let mut cluster = tilo_essais_pg::verrou_cluster().await.unwrap();
    cluster.creer_base_neuve(&nom).await.unwrap();
    let (base, _) = url.rsplit_once('/').unwrap();
    let url = format!("{base}/{nom}");
    let depot = DepotPg::connecter(&url).await.unwrap();
    depot.migrer().await.unwrap();
    Some((depot, url))
}

pub struct Banc {
    pub depot: Arc<DepotPg>,
    pub url: String,
    pub srv: ChaineServeur,
    pub pv: PosteVirtuel,
    pub versions: Vec<tilo_referentiel::VersionScellee>,
    pub cles: (Vec<u8>, Vec<u8>),
    numero: AtomicU32,
}

impl Banc {
    pub async fn nouveau() -> Option<Self> {
        let (depot, url) = base_neuve().await?;
        let depot = Arc::new(depot);
        let srv = ChaineServeur::nouvelle(
            SourceId::nouveau("SRV-E01").unwrap(),
            "Serveur de test",
            Siren::nouveau("123456789").unwrap(),
            SignataireMlDsa87::generer().unwrap(),
            SignataireEcdsaP384::generer().unwrap(),
            version("ab"),
        )
        .unwrap();
        depot.enroler_serveur(&srv).await.unwrap();
        let auteur =
            AuteurAction::nouveau("RESP-1", "RESPONSABLE", OrigineAction::Cli, false).unwrap();
        let versions = FichierCatalogue::depuis_json(CATALOGUE_TEST_JSON.as_bytes())
            .unwrap()
            .versions_scellees()
            .unwrap();
        depot
            .importer_catalogue(
                &srv,
                &versions,
                &auteur,
                &["RESP-1".to_owned(), "RESP-2".to_owned()],
                h(OUVERTURE),
            )
            .await
            .unwrap();
        // Ouvert tous les jours, à toute heure : les tests portent sur la chaîne fiscale.
        let creneaux = (1..=7)
            .map(|jour_semaine| RegleCreneau {
                jour_semaine,
                debut_min: 0,
                fin_min: 1440,
                duree_min: 60,
                capacite: 100,
                delai_min: 0,
            })
            .collect();
        depot
            .definir_site(
                &srv,
                &DefinitionSite {
                    site: "SHOP1".to_owned(),
                    etablissement: "E01".to_owned(),
                    libelle: "Commande en ligne".to_owned(),
                    actif: true,
                    creneaux,
                },
                &auteur,
                h(OUVERTURE),
            )
            .await
            .unwrap();
        let cles = Self::cles_neuves();
        let pv = ouvrir(&depot, &srv, &cles, "ab", OUVERTURE).await;
        let banc = Banc {
            depot,
            url,
            srv,
            pv,
            versions,
            cles,
            numero: AtomicU32::new(1),
        };
        banc.publier(OUVERTURE).await;
        Some(banc)
    }

    /// Paire de clés PKCS#8 neuve.
    pub fn cles_neuves() -> (Vec<u8>, Vec<u8>) {
        (
            SignataireMlDsa87::generer()
                .unwrap()
                .vers_pkcs8()
                .unwrap()
                .octets()
                .to_vec(),
            SignataireEcdsaP384::generer()
                .unwrap()
                .vers_pkcs8()
                .unwrap()
                .octets()
                .to_vec(),
        )
    }

    /// Autre instance du poste virtuel (redémarrage, second processus) : même source, mêmes clés,
    /// connexions distinctes.
    pub async fn autre_instance(&self, build: &str, maintenant: &str) -> PosteVirtuel {
        let depot = Arc::new(DepotPg::connecter(&self.url).await.unwrap());
        ouvrir(&depot, &self.srv, &self.cles, build, maintenant).await
    }

    /// Instance dont les exercices 2028 et 2029 sont réglés.
    pub async fn instance_jusqu_en_2029(&self, maintenant: &str) -> PosteVirtuel {
        PosteVirtuel::ouvrir(
            Arc::clone(&self.depot),
            &self.srv,
            cles(&self.cles),
            parametres("00:00"),
            reglages("ab", vec![exercice(2028), exercice(2029)]),
            h(maintenant),
        )
        .await
        .unwrap()
    }

    pub async fn publier(&self, maintenant: &str) {
        let auteur =
            AuteurAction::nouveau("RESP-1", "RESPONSABLE", OrigineAction::Cli, false).unwrap();
        self.depot
            .publier_catalogue(&self.srv, "SITE", h(maintenant), None, &auteur)
            .await
            .unwrap();
    }

    /// Catalogue du site tel que publié à `maintenant`.
    pub fn catalogue(&self, maintenant: &str) -> CatalogueVente {
        let t = h(maintenant).ms_unix();
        let instant = instant(maintenant);
        CatalogueVente::nouveau(
            JeuCatalogue::construire(self.versions.clone())
                .unwrap()
                .pour_etablissement("E01", t, instant.date_metier().unwrap())
                .unwrap(),
            ParametresVente {
                etablissement: "E01".to_owned(),
                territoire: TerritoireTva::Metropole,
                regime_defaut: RegimeConsommation::AEmporter,
                canal: Canal::Web,
            },
        )
    }

    /// Commande en ligne de cafés, calculée avec le catalogue publié à [`OUVERTURE`].
    pub async fn commander(&self, cafes: i64, maintenant: &str) -> CommandeWeb {
        self.commander_avec(&self.catalogue(OUVERTURE), cafes, maintenant)
            .await
    }

    /// Nouveau nom du café, importé et publié pour le site.
    pub async fn renommer_cafe(&mut self, maintenant: &str) {
        let mut v: serde_json::Value = serde_json::from_str(CATALOGUE_TEST_JSON).unwrap();
        let cafe = v["versions"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|x| x["contenu"]["article"]["code"] == "CAFE")
            .unwrap();
        cafe["version"] = 2.into();
        cafe["valide_depuis"] = maintenant.into();
        cafe["effet"] = maintenant[..10].into();
        cafe["contenu"]["article"]["libelle"] = "Café allongé".into();
        let toutes = FichierCatalogue::depuis_json(v.to_string().as_bytes())
            .unwrap()
            .versions_scellees()
            .unwrap();
        let nouvelle: Vec<_> = toutes
            .into_iter()
            .filter(|x| x.cle().1.ends_with("401") && x.cle().2 == 2)
            .collect();
        let auteur =
            AuteurAction::nouveau("RESP-1", "RESPONSABLE", OrigineAction::Cli, false).unwrap();
        self.depot
            .importer_catalogue(
                &self.srv,
                &nouvelle,
                &auteur,
                &["RESP-1".to_owned(), "RESP-2".to_owned()],
                h(maintenant),
            )
            .await
            .unwrap();
        self.versions.extend(nouvelle);
        self.publier(maintenant).await;
    }

    /// Commande qui cite un jeu jamais publié pour le site.
    pub async fn commander_fausse_racine(&self, maintenant: &str) -> CommandeWeb {
        let c = CatalogueVente::nouveau(
            JeuCatalogue::construire(self.versions[..self.versions.len() - 1].to_vec()).unwrap(),
            self.catalogue(OUVERTURE).parametres().clone(),
        );
        self.commander_avec(&c, 1, maintenant).await
    }

    pub async fn commander_avec(
        &self,
        catalogue: &CatalogueVente,
        cafes: i64,
        maintenant: &str,
    ) -> CommandeWeb {
        let demandes = demandes(cafes);
        let panier = catalogue.calculer(&demandes, instant(maintenant)).unwrap();
        let n = self.numero.fetch_add(1, Ordering::SeqCst);
        // Heure pleine suivante.
        let heure = 3_600_000;
        let creneau =
            Horodatage::depuis_ms_unix((h(maintenant).ms_unix() / heure + 2) * heure).unwrap();
        let demande = NouvelleCommandeWeb {
            site: "SHOP1".to_owned(),
            cle: CleCommandeWeb::nouvelle(
                &format!("00000000-0000-4000-8000-{n:012}"),
                &demandes,
                creneau,
                ModePaiementWeb::EnLigne,
            )
            .unwrap(),
            mode: ModePaiementWeb::EnLigne,
            lignes: panier
                .lignes
                .iter()
                .map(|l| LigneCommandeTableDto {
                    code_article: l.code_article.clone(),
                    libelle: l.libelle.clone(),
                    quantite_milli: l.quantite_milli,
                    pu_ttc: l.pu_ttc,
                    total_ttc: l.total_ttc,
                    taux_bp: l.taux_bp,
                })
                .collect(),
            total_ttc: panier.total_ttc,
            jeu_hash: panier.jeu_hash,
            creneau_debut: creneau,
            client: ClientWeb {
                nom: "Camille Durand".to_owned(),
                telephone: "0600000000".to_owned(),
            },
            recue_le: h(maintenant),
            tz_min: 60,
        };
        match self.depot.creer_commande_web(&demande).await.unwrap() {
            ReceptionCommandeWeb::Nouvelle(c) => c,
            autre => panic!("commande attendue : {autre:?}"),
        }
    }

    /// Ticket de la commande, réglé par ce paiement.
    pub fn ticket(&self, c: &CommandeWeb, p: &PaiementInitie) -> TicketValide {
        self.ticket_avec(&self.catalogue(OUVERTURE), c, p)
    }

    pub fn ticket_avec(
        &self,
        catalogue: &CatalogueVente,
        c: &CommandeWeb,
        p: &PaiementInitie,
    ) -> TicketValide {
        let demandes: Vec<_> = c
            .lignes
            .iter()
            .map(|l| LigneDemandeeDto {
                code_article: l.code_article.clone(),
                quantite_milli: l.quantite_milli,
            })
            .collect();
        catalogue
            .ticket(
                &demandes,
                &[ReglementSaisi {
                    moyen: Code::nouveau(MOYEN_EN_LIGNE).unwrap(),
                    montant: Montant::depuis_centimes(c.total_ttc).unwrap(),
                    ref_externe: Some(p.reference_reglement("A123")),
                }],
                InstantVente {
                    ms_unix: c.recue_le.ms_unix(),
                    tz_min: c.tz_min,
                },
            )
            .unwrap()
    }

    /// Commande payée et vendue d'un bout à l'autre au même instant.
    pub async fn vendre(&self, cafes: i64, maintenant: &str) -> (CommandeWeb, RefTicketDto) {
        let c = self.commander(cafes, maintenant).await;
        let p = self
            .pv
            .initier_paiement(&c.commande_id, h(maintenant))
            .await
            .unwrap();
        let t = self.ticket(&c, &p);
        let r = self
            .pv
            .sceller_vente_payee(&c.commande_id, &t, &acceptee(&p), h(maintenant))
            .await
            .unwrap();
        (c, r)
    }

    pub async fn commande(&self, id: &str) -> CommandeWeb {
        self.depot.commande_web("SHOP1", id).await.unwrap().unwrap()
    }

    /// Toute la chaîne du site, relue en base.
    pub async fn chaine(&self) -> Vec<EnregistrementScelle> {
        let source = SourceId::nouveau(SOURCE).unwrap();
        let mut e = self.depot.ecrire_source(&source).await.unwrap();
        let mut tout = Vec::new();
        loop {
            let page = e.lire_apres(tout.len() as u64).await.unwrap();
            if page.is_empty() {
                return tout;
            }
            tout.extend(page);
        }
    }

    /// Suite lisible de la chaîne : type, ou code pour un JET, ou niveau et date pour une clôture.
    pub async fn suite(&self) -> Vec<String> {
        self.chaine().await.iter().map(resume).collect()
    }
}

pub fn resume(e: &EnregistrementScelle) -> String {
    match e.en_tete.type_enr.as_str() {
        "JET" => EvenementJet::depuis_canon(&e.canon)
            .unwrap()
            .code
            .nom()
            .to_owned(),
        "CLOTURE" => {
            let c = ClotureScellee::depuis_enregistrement(e).unwrap().cloture;
            format!("{} {}", c.niveau.code(), c.date_fin.en_texte())
        }
        "PAIEMENT_TENTATIVE" => format!(
            "PAIEMENT {}",
            tilo_fiscal::paiement::PaiementTentativeCanonV1::depuis_enregistrement(e)
                .unwrap()
                .phase
                .code()
        ),
        autre => autre.to_owned(),
    }
}

pub fn de_type(chaine: &[EnregistrementScelle], t: &TypeEnr) -> Vec<EnregistrementScelle> {
    chaine
        .iter()
        .filter(|e| e.en_tete.type_enr == *t)
        .cloned()
        .collect()
}

pub fn demandes(cafes: i64) -> Vec<LigneDemandeeDto> {
    vec![
        LigneDemandeeDto {
            code_article: "CAFE".to_owned(),
            quantite_milli: cafes * 1000,
        },
        LigneDemandeeDto {
            code_article: "MUG".to_owned(),
            quantite_milli: 1000,
        },
    ]
}

pub fn instant(texte: &str) -> InstantVente {
    let ms_unix = h(texte).ms_unix();
    InstantVente {
        ms_unix,
        tz_min: Fuseau::Paris.decalage_min(ms_unix),
    }
}

pub fn acceptee(p: &PaiementInitie) -> IssuePaiement {
    IssuePaiement {
        transaction_id: p.transaction_id.clone(),
        phase: PhaseTentative::Acceptee,
        montant: p.montant,
        autorisation: Some("A123".to_owned()),
        code_reponse: None,
        motif: None,
        carte: None,
    }
}

pub fn abandonnee(p: &PaiementInitie) -> IssuePaiement {
    IssuePaiement {
        phase: PhaseTentative::Abandonnee,
        autorisation: None,
        motif: Some("Session de paiement expirée".to_owned()),
        ..acceptee(p)
    }
}

fn exercice(annee: u16) -> Exercice {
    Exercice {
        id: annee.to_string(),
        debut: jour(annee, 1, 1),
        fin: jour(annee, 12, 31),
    }
}

pub fn parametres(coupure: &str) -> ParametresMoteur {
    ParametresMoteur {
        etablissement: Etablissement {
            siren: Siren::nouveau("123456789").unwrap(),
            siret: "12345678900017".to_owned(),
            nom: "Épicerie du Port".to_owned(),
            adresse: "2 quai du Port, 13002 Marseille".to_owned(),
        },
        exercice: exercice(2027),
        mise_en_service: jour(2027, 1, 4),
        parametres: ParametresCloture {
            fuseau: "Europe/Paris".to_owned(),
            heure_coupure: coupure.to_owned(),
            version_param: 1,
        },
    }
}

pub fn cles(pkcs8: &(Vec<u8>, Vec<u8>)) -> ClesPosteVirtuel {
    ClesPosteVirtuel {
        source: SourceId::nouveau(SOURCE).unwrap(),
        pq: SignataireMlDsa87::depuis_pkcs8(&pkcs8.0).unwrap(),
        cl: SignataireEcdsaP384::depuis_pkcs8(&pkcs8.1).unwrap(),
    }
}

fn reglages(build: &str, exercices_suivants: Vec<Exercice>) -> ReglagesPosteVirtuel {
    ReglagesPosteVirtuel {
        libelle: "Commande en ligne".to_owned(),
        fuseau: Fuseau::Paris,
        exercices_suivants,
        prestataire: TerminalRef {
            code: "PRESTATAIRE-1".to_owned(),
            protocole: "SIMULE".to_owned(),
            mode_test: true,
        },
        version: version(build),
        justification_version: None,
    }
}

pub async fn essayer_ouvrir(
    depot: &Arc<DepotPg>,
    srv: &ChaineServeur,
    pkcs8: &(Vec<u8>, Vec<u8>),
    (build, coupure): (&str, &str),
    maintenant: &str,
) -> Result<PosteVirtuel, ErreurPosteVirtuel> {
    PosteVirtuel::ouvrir(
        Arc::clone(depot),
        srv,
        cles(pkcs8),
        parametres(coupure),
        reglages(build, vec![exercice(2028)]),
        h(maintenant),
    )
    .await
}

async fn ouvrir(
    depot: &Arc<DepotPg>,
    srv: &ChaineServeur,
    pkcs8: &(Vec<u8>, Vec<u8>),
    build: &str,
    maintenant: &str,
) -> PosteVirtuel {
    essayer_ouvrir(depot, srv, pkcs8, (build, "00:00"), maintenant)
        .await
        .unwrap()
}
