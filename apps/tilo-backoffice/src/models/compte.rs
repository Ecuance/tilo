// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Compte d'un utilisateur du back-office. Mot de passe : chaîne PHC Argon2id (jamais bcrypt,
//! jamais en clair) ; 2FA WebAuthn plus tard (D-REF-06).

use laravel::auth::{Authenticatable, RememberToken};
use laravel::hash::PasswordHash;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

/// Compte back-office.
#[model]
#[derive(Authenticatable)]
pub struct Compte {
    /// Clé.
    pub id: u64,
    /// Identifiant de connexion (pseudonyme inscrit au JET comme auteur ou validateur).
    #[auth(username)]
    pub identifiant: String,
    /// Nom affiché.
    pub nom: String,
    /// Rôle (`ADMIN`, `GESTIONNAIRE`, `COMPTABLE`, `CONTROLEUR`, `LECTEUR`).
    pub role: String,
    /// Compte actif.
    pub actif: bool,
    /// Empreinte Argon2id (PHC).
    #[serde(skip)]
    pub password: PasswordHash,
    /// Jeton « se souvenir de moi ».
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    /// Création.
    pub created_at: Timestamp,
    /// Dernière modification.
    pub updated_at: Timestamp,
}

/// Droits du back-office : sous-ensemble du catalogue des droits du référentiel
/// (`droit_constante`, REF § 9.1, `catalogue_v = 1`), mêmes codes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Droit {
    /// `BACKOFFICE_ACCES` : connexion au back-office.
    BackofficeAcces,
    /// `LECTURE_FISCALE` (F) : consultation des enregistrements fiscaux et du JET.
    LectureFiscale,
    /// `EXPORT_CONTROLE` (F) : exports de contrôle (F-FIS-13, TECH-ACCES-01).
    ExportControle,
    /// `CATALOGUE_GERER` : gestion du catalogue.
    CatalogueGerer,
    /// `PRIX_GERER` : gestion des prix.
    PrixGerer,
    /// `PARAM_FISCAL_PROPOSER` (F) : proposer un paramètre fiscal.
    ParamFiscalProposer,
    /// `PARAM_FISCAL_VALIDER` (F) : valider un paramètre fiscal (double validation).
    ParamFiscalValider,
    /// `ARCHIVE_GERER` (F) : gestion des archives.
    ArchiveGerer,
    /// `UTILISATEUR_GERER` (F) : gestion des comptes (REF § 9.1).
    UtilisateurGerer,
    /// `DROITS_GERER` (F) : attribution des rôles (REF § 9.1).
    DroitsGerer,
    /// `FACTURE_EMETTRE` (F) : émettre une facture sur demande depuis des tickets (F-DOC-01,
    /// REF § 9.2 : GER, CPT).
    FactureEmettre,
    /// `FACTURE_AVOIR` (F) : émettre l'avoir d'une facture (F-DOC-02, REF § 9.2 : GER, CPT).
    FactureAvoir,
    /// `CORRECTION` (F, S) : annuler une vente, ici une vente en ligne (REF § 9.2 : GER).
    Correction,
    /// `RESPONSABLE` (F) : lever la réservation d'un poste, traiter une alerte (REF § 9.2 : GER).
    Responsable,
}

impl Droit {
    /// Code du catalogue des droits.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Droit::BackofficeAcces => "BACKOFFICE_ACCES",
            Droit::LectureFiscale => "LECTURE_FISCALE",
            Droit::ExportControle => "EXPORT_CONTROLE",
            Droit::CatalogueGerer => "CATALOGUE_GERER",
            Droit::PrixGerer => "PRIX_GERER",
            Droit::ParamFiscalProposer => "PARAM_FISCAL_PROPOSER",
            Droit::ParamFiscalValider => "PARAM_FISCAL_VALIDER",
            Droit::ArchiveGerer => "ARCHIVE_GERER",
            Droit::UtilisateurGerer => "UTILISATEUR_GERER",
            Droit::DroitsGerer => "DROITS_GERER",
            Droit::FactureEmettre => "FACTURE_EMETTRE",
            Droit::FactureAvoir => "FACTURE_AVOIR",
            Droit::Correction => "CORRECTION",
            Droit::Responsable => "RESPONSABLE",
        }
    }

    /// Droit exercé par une personne au back-office seulement, jamais porté par un jeton d'agent :
    /// il engage un remboursement ou une vérification sur place.
    #[must_use]
    pub const fn reserve_a_une_personne(self) -> bool {
        matches!(self, Droit::Correction | Droit::Responsable)
    }

    /// Tous les droits du back-office.
    pub const TOUS: [Droit; 14] = [
        Droit::BackofficeAcces,
        Droit::LectureFiscale,
        Droit::ExportControle,
        Droit::CatalogueGerer,
        Droit::PrixGerer,
        Droit::ParamFiscalProposer,
        Droit::ParamFiscalValider,
        Droit::ArchiveGerer,
        Droit::UtilisateurGerer,
        Droit::DroitsGerer,
        Droit::FactureEmettre,
        Droit::FactureAvoir,
        Droit::Correction,
        Droit::Responsable,
    ];
}

/// Rôles du back-office, alignés sur les rôles modèles du référentiel (REF § 9.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Administrateur (ADM) : catalogue, paramètres fiscaux, consultation, exports, archives,
    /// comptes et rôles.
    Admin,
    /// Gérant (GER) : catalogue, paramètres fiscaux, consultation, exports de contrôle.
    Gestionnaire,
    /// Comptable (CPT) : consultation fiscale et exports de contrôle.
    Comptable,
    /// Contrôleur de l'administration (CTL) : lecture seule et exports de contrôle, aucune
    /// écriture (F-SEC-05, TECH-ACCES-01 ; rôle `SYS_CONTROLEUR` du référentiel).
    Controleur,
    /// Consultation seule (responsable : LECTURE_FISCALE).
    Lecteur,
}

impl Role {
    /// Tous les rôles.
    pub const TOUS: [Role; 5] = [
        Role::Admin,
        Role::Gestionnaire,
        Role::Comptable,
        Role::Controleur,
        Role::Lecteur,
    ];

    /// Code stocké.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Role::Admin => "ADMIN",
            Role::Gestionnaire => "GESTIONNAIRE",
            Role::Comptable => "COMPTABLE",
            Role::Controleur => "CONTROLEUR",
            Role::Lecteur => "LECTEUR",
        }
    }

    /// Lit un code.
    #[must_use]
    pub fn depuis_code(code: &str) -> Option<Self> {
        Self::TOUS.into_iter().find(|r| r.code() == code)
    }

    /// Droits accordés (matrice REF § 9.2, restreinte aux fonctions du back-office).
    #[must_use]
    pub const fn droits(self) -> &'static [Droit] {
        use Droit::{
            ArchiveGerer, BackofficeAcces, CatalogueGerer, Correction, DroitsGerer, ExportControle,
            FactureAvoir, FactureEmettre, LectureFiscale, ParamFiscalProposer, ParamFiscalValider,
            PrixGerer, Responsable, UtilisateurGerer,
        };
        match self {
            Role::Admin => &[
                BackofficeAcces,
                LectureFiscale,
                ExportControle,
                CatalogueGerer,
                PrixGerer,
                ParamFiscalProposer,
                ParamFiscalValider,
                ArchiveGerer,
                UtilisateurGerer,
                DroitsGerer,
                FactureEmettre,
                FactureAvoir,
            ],
            Role::Gestionnaire => &[
                BackofficeAcces,
                LectureFiscale,
                ExportControle,
                CatalogueGerer,
                PrixGerer,
                ParamFiscalProposer,
                ParamFiscalValider,
                FactureEmettre,
                FactureAvoir,
                Correction,
                Responsable,
            ],
            Role::Comptable => &[
                BackofficeAcces,
                LectureFiscale,
                ExportControle,
                FactureEmettre,
                FactureAvoir,
            ],
            Role::Controleur => &[BackofficeAcces, LectureFiscale, ExportControle],
            Role::Lecteur => &[BackofficeAcces, LectureFiscale],
        }
    }
}

impl Compte {
    /// Rôle du compte (un code inconnu vaut lecture seule).
    #[must_use]
    pub fn droits(&self) -> Role {
        Role::depuis_code(&self.role).unwrap_or(Role::Lecteur)
    }

    /// Vrai si le compte, actif, détient le droit (un compte inactif n'en a aucun).
    #[must_use]
    pub fn a_droit(&self, droit: Droit) -> bool {
        self.actif && self.droits().droits().contains(&droit)
    }

    /// Codes des droits détenus (affichage).
    #[must_use]
    pub fn codes_droits(&self) -> Vec<&'static str> {
        if !self.actif {
            return Vec::new();
        }
        self.droits().droits().iter().map(|d| d.code()).collect()
    }

    /// Vrai si le compte peut gérer le catalogue et valider un paramètre fiscal.
    #[must_use]
    pub fn peut_gerer_catalogue(&self) -> bool {
        self.a_droit(Droit::CatalogueGerer) && self.a_droit(Droit::ParamFiscalValider)
    }
}

/// Fabrique de comptes pour les tests. Mot de passe par défaut : `MOT_DE_PASSE_TEST`, haché en
/// Argon2id.
#[factory(Compte)]
pub struct CompteFactory;

/// Mot de passe des comptes créés par la fabrique.
pub const MOT_DE_PASSE_TEST: &str = "motdepasse-de-test";

impl CompteFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Compte> {
        let hache =
            crate::services::mots_de_passe::hacher_sync(MOT_DE_PASSE_TEST).unwrap_or_default();
        create!(Compte {
            identifiant: fake.unique().user_name(),
            nom: fake.name(),
            role: Role::Lecteur.code(),
            actif: true,
            password: PasswordHash::from(hache),
        })
    }

    /// Compte gestionnaire du catalogue.
    pub fn gestionnaire(self) -> Self {
        self.state(|compte, _| compte.role(Role::Gestionnaire.code()))
    }

    /// Compte administrateur.
    pub fn administrateur(self) -> Self {
        self.state(|compte, _| compte.role(Role::Admin.code()))
    }

    /// Compte contrôleur de l'administration (lecture seule et exports de contrôle).
    pub fn controleur(self) -> Self {
        self.state(|compte, _| compte.role(Role::Controleur.code()))
    }

    /// Compte désactivé.
    pub fn inactif(self) -> Self {
        self.state(|compte, _| compte.actif(false))
    }
}
