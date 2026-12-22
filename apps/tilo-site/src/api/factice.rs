// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Serveur factice en mémoire, pour les tests rapides : même contrat, aucune règle fiscale. Jamais
//! enregistré par l'application ([`crate::testing`] le met à la place du client réel).

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tilo_api_types::commandes_table::{LigneCommandeTableDto, LigneDemandeeDto};
use tilo_api_types::web::{
    ArticleCarteDto, CarteDto, CarteSiteDto, CategorieCarteDto, CommandeCreeeDto,
    CommandeSuivieDto, CreneauDto, CreneauxDto, DemandePanierDto, EtatCommandeDto, IssueSimuleeDto,
    ModePaiementDto, NouvelleCommandeDto, PaiementAOuvrirDto, PanierCalculeDto, PrixQuantiteDto,
    TextesSiteDto, TicketEnLigneDto,
};

use super::{ApiVente, ErreurApi, Notification, Reponse, codes};

/// Commande enregistrée par le serveur factice.
#[derive(Clone, Debug)]
pub struct CommandeFactice {
    /// Demande reçue.
    pub demande: NouvelleCommandeDto,
    /// Vue rendue au client.
    pub vue: CommandeSuivieDto,
    /// Secret de suivi.
    pub secret: String,
    /// Tickets remis.
    pub remises: u32,
}

#[derive(Default)]
struct Etat {
    appels: Vec<&'static str>,
    pannes: BTreeMap<&'static str, ErreurApi>,
    delais: BTreeMap<&'static str, Duration>,
    prix_cafe: Option<i64>,
    /// Réponse perdue : la prochaine commande est enregistrée, mais le site ne le sait pas.
    reponse_perdue: bool,
    retires: Vec<String>,
    version: u8,
    url_paiement: Option<String>,
    commandes: Vec<CommandeFactice>,
    notifications: Vec<Notification>,
}

/// Serveur factice.
#[derive(Default)]
pub struct ApiFactice(Mutex<Etat>);

const ARTICLES: [(&str, &str, &str, i64); 3] = [
    ("CAFE", "Café", "BOISSONS", 180),
    ("JUS", "Jus de pomme", "BOISSONS", 350),
    ("CROISSANT", "Croissant", "VIENNOISERIES", 120),
];

fn refus(code: &str, motif: &str) -> ErreurApi {
    ErreurApi::Refus {
        code: code.to_owned(),
        motif: motif.to_owned(),
    }
}

impl ApiFactice {
    fn etat(&self) -> MutexGuard<'_, Etat> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Note l'appel et rend la panne programmée pour lui.
    fn appel(&self, nom: &'static str) -> Result<MutexGuard<'_, Etat>, ErreurApi> {
        let mut e = self.etat();
        e.appels.push(nom);
        match e.pannes.get(nom) {
            Some(p) => Err(p.clone()),
            None => Ok(e),
        }
    }

    /// Fait échouer tous les appels `nom` jusqu'à [`Self::reparer`].
    pub fn casser(&self, nom: &'static str, erreur: ErreurApi) {
        self.etat().pannes.insert(nom, erreur);
    }

    /// Fait attendre les réponses de `nom` ; la demande, elle, est traitée aussitôt.
    pub fn ralentir(&self, nom: &'static str, delai: Duration) {
        self.etat().delais.insert(nom, delai);
    }

    fn rendre<'a, T: Send + 'a>(
        &self,
        nom: &'static str,
        r: Result<T, ErreurApi>,
    ) -> Reponse<'a, T> {
        let delai = self.etat().delais.get(nom).copied();
        Box::pin(async move {
            if let Some(d) = delai {
                tokio::time::sleep(d).await;
            }
            r
        })
    }

    /// Lève les pannes.
    pub fn reparer(&self) {
        self.etat().pannes.clear();
    }

    /// Enregistre la prochaine commande sans rendre de réponse.
    pub fn perdre_la_reponse(&self) {
        self.etat().reponse_perdue = true;
    }

    /// Retire un article de la carte.
    pub fn retirer_article(&self, code: &str) {
        self.etat().retires.push(code.to_owned());
    }

    /// Publie une autre carte.
    pub fn changer_carte(&self) {
        self.etat().version += 1;
    }

    /// Fait passer le café à `centimes` sans publier d'autre carte (prix programmé, happy hour).
    pub fn changer_prix_du_cafe(&self, centimes: i64) {
        self.etat().prix_cafe = Some(centimes);
    }

    /// Adresse rendue pour les paiements, à la place du prestataire simulé.
    pub fn url_paiement(&self, url: &str) {
        self.etat().url_paiement = Some(url.to_owned());
    }

    /// Appels reçus sous ce nom.
    pub fn appels(&self, nom: &str) -> usize {
        self.etat().appels.iter().filter(|a| **a == nom).count()
    }

    /// Commandes enregistrées.
    pub fn commandes(&self) -> Vec<CommandeFactice> {
        self.etat().commandes.clone()
    }

    /// Notifications relayées.
    pub fn notifications(&self) -> Vec<Notification> {
        self.etat().notifications.clone()
    }

    /// Change l'état d'une commande.
    pub fn passer_a(&self, id: &str, etat: EtatCommandeDto) {
        for c in &mut self.etat().commandes {
            if c.vue.commande_id == id {
                c.vue.etat = etat;
                c.vue.ticket_disponible =
                    c.vue.mode == ModePaiementDto::EnLigne && etat == EtatCommandeDto::Payee;
            }
        }
    }
}

impl Etat {
    fn prix(&self, code: &str, pu_ttc: i64) -> i64 {
        self.prix_cafe.filter(|_| code == "CAFE").unwrap_or(pu_ttc)
    }

    fn jeu_hash(&self) -> String {
        format!("{:0128x}", self.version)
    }

    fn calculer(&self, demandees: &[LigneDemandeeDto]) -> Result<PanierCalculeDto, ErreurApi> {
        let mut lignes = Vec::new();
        for d in demandees {
            let (code, libelle, _, pu_ttc) = ARTICLES
                .iter()
                .find(|a| a.0 == d.code_article && !self.retires.contains(&d.code_article))
                .ok_or_else(|| {
                    refus(
                        codes::SAISIE,
                        &format!("article {} inconnu", d.code_article),
                    )
                })?;
            let pu_ttc = &self.prix(code, *pu_ttc);
            lignes.push(LigneCommandeTableDto {
                code_article: (*code).to_owned(),
                libelle: (*libelle).to_owned(),
                quantite_milli: d.quantite_milli,
                pu_ttc: *pu_ttc,
                total_ttc: pu_ttc * d.quantite_milli / 1000,
                taux_bp: Some(550),
            });
        }
        let total_ttc: i64 = lignes.iter().map(|l| l.total_ttc).sum();
        let total_ht = total_ttc * 10_000 / 10_550;
        Ok(PanierCalculeDto {
            lignes,
            total_ht,
            total_tva: total_ttc - total_ht,
            total_ttc,
            jeu_hash: self.jeu_hash(),
            mention: "NOTE NON VALANT TICKET".to_owned(),
        })
    }

    fn suivie(&mut self, id: &str, secret: &str) -> Result<&mut CommandeFactice, ErreurApi> {
        self.commandes
            .iter_mut()
            .find(|c| c.vue.commande_id == id && c.secret == secret)
            .ok_or_else(|| refus(codes::COMMANDE_INCONNUE, "commande inconnue"))
    }

    fn paiement(&self, id: &str) -> PaiementAOuvrirDto {
        let transaction_id = format!("TX-{id}");
        PaiementAOuvrirDto {
            url: self
                .url_paiement
                .clone()
                .unwrap_or_else(|| format!("simule:{transaction_id}")),
            transaction_id,
        }
    }

    fn enregistrer(&mut self, demande: NouvelleCommandeDto) -> Result<CommandeCreeeDto, ErreurApi> {
        let connue = self.commandes.iter().find(|c| c.demande.cle == demande.cle);
        let commande = match connue {
            Some(c)
                if c.demande.lignes == demande.lignes
                    && c.demande.creneau_debut == demande.creneau_debut
                    && c.demande.mode == demande.mode =>
            {
                c.clone()
            }
            Some(_) => return Err(refus(codes::CLE_REUTILISEE, "clé déjà employée")),
            None => {
                if demande.jeu_hash != self.jeu_hash() {
                    return Err(refus(codes::CARTE_CHANGEE, "la carte a changé"));
                }
                let calcule = self.calculer(&demande.lignes)?;
                if demande
                    .total_affiche
                    .is_some_and(|t| t != calcule.total_ttc)
                {
                    return Err(refus(codes::CARTE_CHANGEE, "le total a changé"));
                }
                let n = self.commandes.len() + 1;
                let en_ligne = demande.mode == ModePaiementDto::EnLigne;
                let c = CommandeFactice {
                    vue: CommandeSuivieDto {
                        commande_id: format!("00000000-0000-4000-8000-{n:012}"),
                        numero: i64::try_from(n).unwrap_or(i64::MAX),
                        etat: if en_ligne {
                            EtatCommandeDto::EnPaiement
                        } else {
                            EtatCommandeDto::PayeeARetirer
                        },
                        mode: demande.mode,
                        lignes: calcule.lignes,
                        total_ttc: calcule.total_ttc,
                        recue_le: "2027-01-04T10:00:00.000Z".to_owned(),
                        creneau: creneau(&demande.creneau_debut),
                        ticket_disponible: false,
                        mention: calcule.mention,
                    },
                    secret: format!("secret-{n}"),
                    remises: 0,
                    demande,
                };
                self.commandes.push(c.clone());
                c
            }
        };
        if std::mem::take(&mut self.reponse_perdue) {
            return Err(ErreurApi::Injoignable("réponse perdue".to_owned()));
        }
        let paiement = (commande.vue.etat == EtatCommandeDto::EnPaiement)
            .then(|| self.paiement(&commande.vue.commande_id));
        Ok(CommandeCreeeDto {
            commande: commande.vue,
            secret: Some(commande.secret),
            paiement,
        })
    }
}

fn creneau(debut: &str) -> CreneauDto {
    CreneauDto {
        debut: debut.to_owned(),
        fin: debut.replace(":00:00.000Z", ":15:00.000Z"),
    }
}

impl ApiVente for ApiFactice {
    fn carte(&self) -> Reponse<'_, CarteSiteDto> {
        self.rendre(
            "carte",
            self.appel("carte").map(|e| CarteSiteDto {
                libelle: "Commande en ligne".to_owned(),
                carte: CarteDto {
                    jeu_hash: e.jeu_hash(),
                    categories: [("BOISSONS", "Boissons"), ("VIENNOISERIES", "Viennoiseries")]
                        .iter()
                        .zip(1_u16..)
                        .map(|((code, libelle), ordre)| CategorieCarteDto {
                            code: (*code).to_owned(),
                            libelle: (*libelle).to_owned(),
                            ordre,
                        })
                        .collect(),
                    articles: ARTICLES
                        .iter()
                        .filter(|a| !e.retires.iter().any(|r| r == a.0))
                        .map(|(code, libelle, categorie, pu_ttc)| ArticleCarteDto {
                            code: (*code).to_owned(),
                            libelle: (*libelle).to_owned(),
                            categorie: (*categorie).to_owned(),
                            pu_ttc: e.prix(code, *pu_ttc),
                            prix_barre: (*code == "CROISSANT").then_some(150),
                            taux_bp: Some(550),
                            prix_par_quantite: if *code == "CROISSANT" {
                                vec![PrixQuantiteDto {
                                    quantite_min_milli: 3000,
                                    total_ttc: 300,
                                }]
                            } else {
                                Vec::new()
                            },
                        })
                        .collect(),
                    mention_allergenes: "Allergènes : demandez la liste.".to_owned(),
                },
                textes: TextesSiteDto {
                    mentions_legales: "Épicerie du Port, Marseille".to_owned(),
                    conditions_vente: "Retrait au créneau choisi".to_owned(),
                    information_allergenes: "Croissant : gluten, lait".to_owned(),
                },
                modes_paiement: vec![ModePaiementDto::EnLigne, ModePaiementDto::AuRetrait],
            }),
        )
    }

    fn panier(&self, demande: DemandePanierDto) -> Reponse<'_, PanierCalculeDto> {
        self.rendre(
            "panier",
            self.appel("panier")
                .and_then(|e| e.calculer(&demande.lignes)),
        )
    }

    fn creneaux(&self, jour: String) -> Reponse<'_, CreneauxDto> {
        self.rendre(
            "creneaux",
            self.appel("creneaux").map(|_| CreneauxDto {
                creneaux: ["11", "12"]
                    .iter()
                    .map(|h| creneau(&format!("{jour}T{h}:00:00.000Z")))
                    .collect(),
                jour,
            }),
        )
    }

    fn commander(&self, commande: NouvelleCommandeDto) -> Reponse<'_, CommandeCreeeDto> {
        self.rendre(
            "commander",
            self.appel("commander")
                .and_then(|mut e| e.enregistrer(commande)),
        )
    }

    fn suivre<'a>(&'a self, id: &'a str, secret: &'a str) -> Reponse<'a, CommandeSuivieDto> {
        self.rendre(
            "suivre",
            self.appel("suivre")
                .and_then(|mut e| e.suivie(id, secret).map(|c| c.vue.clone())),
        )
    }

    fn payer<'a>(&'a self, id: &'a str, secret: &'a str) -> Reponse<'a, PaiementAOuvrirDto> {
        self.rendre(
            "payer",
            self.appel("payer").and_then(|mut e| {
                let etat = e.suivie(id, secret)?.vue.etat;
                if etat != EtatCommandeDto::EnPaiement {
                    return Err(refus(codes::PAIEMENT_REFUSE, "commande déjà payée"));
                }
                Ok(e.paiement(id))
            }),
        )
    }

    fn ticket<'a>(&'a self, id: &'a str, secret: &'a str) -> Reponse<'a, TicketEnLigneDto> {
        self.rendre(
            "ticket",
            self.appel("ticket").and_then(|mut e| {
                let c = e.suivie(id, secret)?;
                if !c.vue.ticket_disponible {
                    return Err(refus(codes::TICKET_ABSENT, "pas de ticket"));
                }
                if c.remises >= 2 {
                    return Err(refus(codes::DUPLICATA_RESPONSABLE, "déjà dupliqué"));
                }
                c.remises += 1;
                Ok(TicketEnLigneDto {
                    numero: "E01-SHOP1-1".to_owned(),
                    texte: "ÉPICERIE DU PORT\nCafé      x2    3,60".to_owned(),
                    duplicata: (c.remises == 2).then_some(1),
                })
            }),
        )
    }

    fn notifier(&self, notification: Notification) -> Reponse<'_, ()> {
        self.rendre(
            "notifier",
            self.appel("notifier").and_then(|mut e| {
                let signee = notification.signature.as_deref() == Some("bonne");
                e.notifications.push(notification);
                if signee {
                    Ok(())
                } else {
                    Err(refus(codes::NOTIFICATION, "signature invalide"))
                }
            }),
        )
    }

    fn simuler(&self, transaction_id: String, issue: IssueSimuleeDto) -> Reponse<'_, ()> {
        let r = self.appel("simuler").map(|_| ());
        if r.is_ok() && issue == IssueSimuleeDto::Accepter {
            self.passer_a(
                transaction_id.trim_start_matches("TX-"),
                EtatCommandeDto::Payee,
            );
        }
        self.rendre("simuler", r)
    }
}
