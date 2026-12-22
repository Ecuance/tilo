// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Protocole de démonstration **TILO-TPE-SIM/1** : un message JSON par ligne (UTF-8, `\n`) sur
//! TCP, une requête par connexion. Il sert à brancher le [simulateur](crate::simulateur) au poste
//! **comme un vrai terminal réseau** (démonstration, tests de bout en bout, banc de coupure). Ce
//! n'est **pas** un protocole de TPE du marché : un vrai terminal se branche par l'adaptateur de
//! son protocole (Caisse-AP après achat de la spécification, D-INT-01).
//!
//! Requête : `{"proto":"TILO-TPE-SIM/1","message":{"op":"PAYER","demande":{…}}}` (`op` :
//! `DESCRIPTION`, `PAYER`, `INTERROGER`, `ANNULER`). Réponse :
//! `{"proto":"TILO-TPE-SIM/1","message":{"statut":"REPONSE","reponse":{…}}}` (`statut` :
//! `DESCRIPTION`, `REPONSE`, `ETAT`, `ERREUR`). Une coupure simulée ferme la connexion sans
//! réponse : le client conclut à une issue **incertaine** et interroge (MS § 6.4).
//!
//! Erreurs côté client : connexion impossible ⇒ [`ErreurTpe::Injoignable`] (rien n'a été
//! envoyé) ; toute rupture après l'envoi ⇒ [`ErreurTpe::Coupure`] ou
//! [`ErreurTpe::DelaiDepasse`] (issue incertaine).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::terminal::{
    DemandeTpe, DescriptionTerminal, ErreurTpe, EtatTransaction, ReponseTpe, TerminalPaiement,
};

/// Identifiant du protocole.
pub const PROTOCOLE: &str = "TILO-TPE-SIM/1";

/// Taille maximale d'une ligne (64 Kio).
const LIGNE_MAX: u64 = 64 * 1024;

/// Requête.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RequeteSim {
    /// Description du terminal.
    Description,
    /// Paiement.
    Payer {
        /// Demande.
        demande: DemandeTpe,
    },
    /// Interrogation d'une transaction.
    Interroger {
        /// Transaction.
        transaction_id: String,
    },
    /// Annulation d'une transaction acceptée.
    Annuler {
        /// Transaction.
        transaction_id: String,
    },
}

/// Réponse.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "statut", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ReponseSim {
    /// Description.
    Description {
        /// Description.
        description: DescriptionTerminal,
    },
    /// Réponse définitive à un paiement ou une annulation.
    Reponse {
        /// Réponse.
        reponse: ReponseTpe,
    },
    /// État d'une transaction.
    Etat {
        /// État.
        etat: EtatTransaction,
    },
    /// Erreur.
    Erreur {
        /// Erreur.
        erreur: ErreurTpe,
    },
}

#[derive(Debug, Serialize, Deserialize)]
struct Enveloppe<T> {
    proto: String,
    message: T,
}

fn lire_ligne(flux: &TcpStream) -> std::io::Result<Option<String>> {
    let mut lecteur = BufReader::new(flux.take(LIGNE_MAX));
    let mut ligne = String::new();
    let n = lecteur.read_line(&mut ligne)?;
    Ok((n > 0 && ligne.ends_with('\n')).then_some(ligne))
}

fn ecrire<T: Serialize>(mut flux: &TcpStream, message: T) -> std::io::Result<()> {
    let env = Enveloppe {
        proto: PROTOCOLE.to_owned(),
        message,
    };
    let mut octets = serde_json::to_vec(&env).map_err(std::io::Error::other)?;
    octets.push(b'\n');
    flux.write_all(&octets)?;
    flux.flush()
}

/// Traite une requête ; `None` = coupure simulée (fermeture sans réponse).
fn traiter(terminal: &dyn TerminalPaiement, r: RequeteSim) -> Option<ReponseSim> {
    let reponse = match r {
        RequeteSim::Description => Ok(ReponseSim::Description {
            description: terminal.description(),
        }),
        RequeteSim::Payer { demande } => terminal
            .payer(&demande)
            .map(|reponse| ReponseSim::Reponse { reponse }),
        RequeteSim::Interroger { transaction_id } => terminal
            .interroger(&transaction_id)
            .map(|etat| ReponseSim::Etat { etat }),
        RequeteSim::Annuler { transaction_id } => terminal
            .annuler(&transaction_id)
            .map(|reponse| ReponseSim::Reponse { reponse }),
    };
    match reponse {
        Ok(r) => Some(r),
        Err(ErreurTpe::Coupure(_) | ErreurTpe::DelaiDepasse | ErreurTpe::Injoignable(_)) => None,
        Err(erreur) => Some(ReponseSim::Erreur { erreur }),
    }
}

fn servir_connexion(terminal: &dyn TerminalPaiement, flux: &TcpStream) -> std::io::Result<()> {
    flux.set_read_timeout(Some(Duration::from_secs(30)))?;
    let Some(ligne) = lire_ligne(flux)? else {
        return Ok(());
    };
    let reponse = match serde_json::from_str::<Enveloppe<RequeteSim>>(&ligne) {
        Ok(env) if env.proto == PROTOCOLE => traiter(terminal, env.message),
        Ok(env) => Some(ReponseSim::Erreur {
            erreur: ErreurTpe::Protocole(format!("protocole {} non pris en charge", env.proto)),
        }),
        Err(e) => Some(ReponseSim::Erreur {
            erreur: ErreurTpe::Protocole(format!("requête illisible : {e}")),
        }),
    };
    match reponse {
        Some(r) => ecrire(flux, r),
        None => Ok(()),
    }
}

/// Sert `terminal` sur `ecouteur` jusqu'à ce que `arret` passe à vrai (vérifié à chaque
/// connexion). Une connexion = une requête, traitée dans son propre fil.
pub fn servir(ecouteur: &TcpListener, terminal: Arc<dyn TerminalPaiement>, arret: &AtomicBool) {
    for flux in ecouteur.incoming() {
        if arret.load(Ordering::SeqCst) {
            break;
        }
        match flux {
            Ok(flux) => {
                let t = Arc::clone(&terminal);
                std::thread::spawn(move || {
                    if let Err(e) = servir_connexion(&*t, &flux) {
                        tracing::warn!(erreur = %e, "TPE simulé : connexion interrompue");
                    }
                });
            }
            Err(e) => tracing::warn!(erreur = %e, "TPE simulé : connexion refusée"),
        }
    }
}

/// Client TILO-TPE-SIM/1 : terminal réseau vu par le poste.
#[derive(Clone, Debug)]
pub struct TpeReseau {
    adresse: String,
    code: String,
    delai_connexion: Duration,
    delai_reponse: Duration,
}

impl TpeReseau {
    /// Client vers `adresse` (`hôte:port`) ; `delai_reponse` borne l'attente de la carte.
    #[must_use]
    pub fn nouveau(adresse: &str, code: &str, delai_reponse: Duration) -> Self {
        TpeReseau {
            adresse: adresse.to_owned(),
            code: code.to_owned(),
            delai_connexion: Duration::from_secs(3),
            delai_reponse,
        }
    }

    fn connecter(&self) -> Result<TcpStream, ErreurTpe> {
        let adresses = self
            .adresse
            .to_socket_addrs()
            .map_err(|e| ErreurTpe::Injoignable(format!("{} : {e}", self.adresse)))?;
        let mut derniere = format!("{} : adresse non résolue", self.adresse);
        for a in adresses {
            match TcpStream::connect_timeout(&a, self.delai_connexion) {
                Ok(f) => return Ok(f),
                Err(e) => derniere = format!("{a} : {e}"),
            }
        }
        Err(ErreurTpe::Injoignable(derniere))
    }

    fn echanger(&self, requete: RequeteSim) -> Result<ReponseSim, ErreurTpe> {
        let flux = self.connecter()?;
        let reglage = flux
            .set_read_timeout(Some(self.delai_reponse))
            .and_then(|()| flux.set_write_timeout(Some(self.delai_connexion)));
        if let Err(e) = reglage {
            return Err(ErreurTpe::Injoignable(e.to_string()));
        }
        // À partir d'ici la demande a pu être reçue : toute rupture rend l'issue incertaine.
        ecrire(&flux, requete).map_err(|e| ErreurTpe::Coupure(e.to_string()))?;
        let ligne = match lire_ligne(&flux) {
            Ok(Some(l)) => l,
            Ok(None) => {
                return Err(ErreurTpe::Coupure(
                    "connexion fermée sans réponse".to_owned(),
                ));
            }
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                return Err(ErreurTpe::DelaiDepasse);
            }
            Err(e) => return Err(ErreurTpe::Coupure(e.to_string())),
        };
        let env: Enveloppe<ReponseSim> = serde_json::from_str(&ligne)
            .map_err(|e| ErreurTpe::Protocole(format!("réponse illisible : {e}")))?;
        if env.proto != PROTOCOLE {
            return Err(ErreurTpe::Protocole(format!("protocole {}", env.proto)));
        }
        match env.message {
            ReponseSim::Erreur { erreur } => Err(erreur),
            r => Ok(r),
        }
    }
}

fn inattendue(r: &ReponseSim) -> ErreurTpe {
    ErreurTpe::Protocole(format!("réponse inattendue : {r:?}"))
}

impl TerminalPaiement for TpeReseau {
    fn description(&self) -> DescriptionTerminal {
        DescriptionTerminal {
            code: self.code.clone(),
            protocole: "TILO_SIM".to_owned(),
            mode_test: true,
        }
    }

    fn payer(&self, demande: &DemandeTpe) -> Result<ReponseTpe, ErreurTpe> {
        demande.valider()?;
        match self.echanger(RequeteSim::Payer {
            demande: demande.clone(),
        })? {
            ReponseSim::Reponse { reponse } => Ok(reponse),
            r => Err(inattendue(&r)),
        }
    }

    fn interroger(&self, transaction_id: &str) -> Result<EtatTransaction, ErreurTpe> {
        match self.echanger(RequeteSim::Interroger {
            transaction_id: transaction_id.to_owned(),
        }) {
            Ok(ReponseSim::Etat { etat }) => Ok(etat),
            Ok(r) => Err(inattendue(&r)),
            // Interrogation : une rupture n'a aucun effet, le TPE est simplement muet.
            Err(ErreurTpe::Coupure(m)) => Err(ErreurTpe::Injoignable(m)),
            Err(ErreurTpe::DelaiDepasse) => Err(ErreurTpe::Injoignable("délai dépassé".to_owned())),
            Err(e) => Err(e),
        }
    }

    fn annuler(&self, transaction_id: &str) -> Result<ReponseTpe, ErreurTpe> {
        match self.echanger(RequeteSim::Annuler {
            transaction_id: transaction_id.to_owned(),
        })? {
            ReponseSim::Reponse { reponse } => Ok(reponse),
            r => Err(inattendue(&r)),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::pilote::{Issue, ReglagesReprise, payer_avec_reprise};
    use crate::simulateur::{Scenario, TpeSimule};
    use crate::terminal::{DEVISE, SensTpe};

    fn demarrer(tpe: Arc<TpeSimule>) -> String {
        let ecouteur = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("{e}"));
        let adresse = ecouteur
            .local_addr()
            .map(|a| a.to_string())
            .unwrap_or_default();
        std::thread::spawn(move || {
            let arret = AtomicBool::new(false);
            servir(&ecouteur, tpe, &arret);
        });
        adresse
    }

    fn d(id: &str, montant: i64) -> DemandeTpe {
        DemandeTpe {
            transaction_id: id.to_owned(),
            sens: SensTpe::Debit,
            montant,
            devise: DEVISE.to_owned(),
            caisse: "01".to_owned(),
        }
    }

    #[test]
    #[allow(clippy::panic)]
    fn bout_en_bout_par_tcp() {
        let tpe = Arc::new(TpeSimule::nouveau("TPE-DEMO"));
        let adresse = demarrer(Arc::clone(&tpe));
        let client = TpeReseau::nouveau(&adresse, "TPE-DEMO", Duration::from_secs(5));
        let vite = ReglagesReprise {
            interrogations: 3,
            pause: Duration::from_millis(10),
        };
        // Acceptation.
        let i = payer_avec_reprise(&client, &d("R1", 1250), vite);
        assert!(
            matches!(i, Issue::Reponse(ReponseTpe::Acceptee { .. })),
            "{i:?}"
        );
        // Refus (règle de montant : centimes 13).
        let i = payer_avec_reprise(&client, &d("R2", 1013), vite);
        assert!(
            matches!(i, Issue::Reponse(ReponseTpe::Refusee { .. })),
            "{i:?}"
        );
        // Coupure après débit : retrouvée par interrogation, un seul débit.
        tpe.programmer(Scenario::CoupureApresDebit);
        let i = payer_avec_reprise(&client, &d("R3", 800), vite);
        assert!(
            matches!(i, Issue::Reponse(ReponseTpe::Acceptee { .. })),
            "{i:?}"
        );
        assert_eq!(tpe.debits().len(), 2);
        // Annulation.
        assert!(matches!(
            client.annuler("R1"),
            Ok(ReponseTpe::Annulee { .. })
        ));
        assert!(client.annuler("R1").is_err());
    }

    #[test]
    fn port_ferme_injoignable() {
        let ecouteur = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("{e}"));
        let adresse = ecouteur
            .local_addr()
            .map(|a| a.to_string())
            .unwrap_or_default();
        drop(ecouteur);
        let client = TpeReseau::nouveau(&adresse, "X", Duration::from_secs(1));
        assert!(matches!(
            client.payer(&d("Z", 100)),
            Err(ErreurTpe::Injoignable(_))
        ));
    }
}
