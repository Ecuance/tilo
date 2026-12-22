// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Rapport de simulation : volumes par poste et par journée (tickets, annulations, retours,
//! tickets hors ligne), chiffre d'affaires et TVA par taux (rapport X pris juste avant le Z),
//! clôtures Z (numéro, grand total perpétuel), têtes synchronisées et contrôles `tilo-verify`.
//! Montants en centimes (entiers, CLAUDE.md règle 9).

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::Serialize;

use crate::borne::RapportBorne;
use crate::controle::ControlePoste;
use crate::salle::RapportSalle;

/// Montants HT / TVA / TTC (centimes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Montants {
    /// Hors taxes.
    pub ht: i64,
    /// TVA.
    pub tva: i64,
    /// Toutes taxes comprises.
    pub ttc: i64,
}

impl Montants {
    fn ajouter(&mut self, autre: Montants) {
        self.ht += autre.ht;
        self.tva += autre.tva;
        self.ttc += autre.ttc;
    }
}

/// Ventilation d'un taux de TVA.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct TvaTaux {
    /// Taux en points de base (1000 = 10 %).
    pub taux_bp: u32,
    /// Montants.
    pub montants: Montants,
}

/// Journée d'un poste.
#[derive(Clone, Debug, Serialize)]
pub struct JourneePoste {
    /// Source.
    pub source: String,
    /// Profil (`SALLE`, `COMPTOIR`, `BAR`).
    pub profil: String,
    /// Journée commerciale.
    pub date: String,
    /// Tickets de vente validés (y compris ceux annulés ensuite).
    pub ventes: u32,
    /// Annulations (contre-passations).
    pub annulations: u32,
    /// Retours (avoirs remboursés).
    pub retours: u32,
    /// Tickets émis hors ligne (rapport X).
    pub hors_ligne: i64,
    /// Chiffre d'affaires de la journée (Z).
    pub ca: Montants,
    /// TVA par taux.
    pub tva: Vec<TvaTaux>,
    /// Encaissé net en espèces.
    pub especes: i64,
    /// Encaissé net par carte.
    pub cb: i64,
    /// Numéro du Z.
    pub z_numero: u64,
    /// Grand total perpétuel TTC après le Z.
    pub perpetuel_ttc: i64,
    /// Clôtures produites (`J`, puis `M`/`A` en cascade).
    pub clotures: Vec<String>,
}

/// Tête d'une chaîne de poste, côté poste et côté serveur.
#[derive(Clone, Debug, Serialize)]
pub struct TeteSynchronisee {
    /// Source.
    pub source: String,
    /// Position locale.
    pub locale: u64,
    /// Position acceptée par le serveur.
    pub serveur: u64,
}

/// Rapport complet.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Rapport {
    /// Établissement.
    pub etablissement: String,
    /// Graine de l'aléa.
    pub graine: u64,
    /// Journées simulées.
    pub journees: Vec<String>,
    /// Détail par poste et par journée.
    pub postes: Vec<JourneePoste>,
    /// Têtes synchronisées.
    pub tetes: Vec<TeteSynchronisee>,
    /// Contrôles d'intégrité.
    pub controles: Vec<ControlePoste>,
    /// Scénario « service à table » (commandes de la borne encaissées par la caisse).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub borne: Option<RapportBorne>,
    /// Scénario « service à table au poste » (plan, envoi en cuisine, additions partagées).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub salle: Option<RapportSalle>,
}

fn euros(c: i64) -> String {
    let signe = if c < 0 { "-" } else { "" };
    let a = c.unsigned_abs();
    format!("{signe}{},{:02} €", a / 100, a % 100)
}

fn taux(bp: u32) -> String {
    format!("{},{:02} %", bp / 100, bp % 100)
}

impl Rapport {
    /// Chiffre d'affaires total.
    #[must_use]
    pub fn ca(&self) -> Montants {
        let mut m = Montants::default();
        for j in &self.postes {
            m.ajouter(j.ca);
        }
        m
    }

    /// TVA agrégée par taux.
    #[must_use]
    pub fn tva(&self) -> Vec<TvaTaux> {
        let mut par: BTreeMap<u32, Montants> = BTreeMap::new();
        for t in self.postes.iter().flat_map(|j| j.tva.iter()) {
            par.entry(t.taux_bp).or_default().ajouter(t.montants);
        }
        par.into_iter()
            .map(|(taux_bp, montants)| TvaTaux { taux_bp, montants })
            .collect()
    }

    /// Totaux de tickets : (ventes, annulations, retours, hors ligne).
    #[must_use]
    pub fn tickets(&self) -> (u32, u32, u32, i64) {
        self.postes.iter().fold((0, 0, 0, 0), |(v, a, r, h), j| {
            (
                v + j.ventes,
                a + j.annulations,
                r + j.retours,
                h + j.hors_ligne,
            )
        })
    }

    /// Rendu texte en français.
    #[must_use]
    pub fn en_texte(&self) -> String {
        let mut s = String::new();
        let _ = writeln!(
            s,
            "SIMULATION TILO — établissement {} — journées {} — graine {}",
            self.etablissement,
            self.journees.join(", "),
            self.graine
        );
        for j in &self.postes {
            let _ = writeln!(
                s,
                "  {} {:8} {} : {} ventes, {} annulations, {} retours, {} hors ligne ; CA {} TTC \
                 (CB {}, espèces {}) ; Z n° {} (perpétuel {}) [{}]",
                j.date,
                j.profil,
                j.source,
                j.ventes,
                j.annulations,
                j.retours,
                j.hors_ligne,
                euros(j.ca.ttc),
                euros(j.cb),
                euros(j.especes),
                j.z_numero,
                euros(j.perpetuel_ttc),
                j.clotures.join("+")
            );
        }
        let (v, a, r, h) = self.tickets();
        let ca = self.ca();
        let _ = writeln!(
            s,
            "TOTAL : {v} ventes, {a} annulations, {r} retours, {h} hors ligne ; CA {} TTC, {} HT, \
             TVA {}",
            euros(ca.ttc),
            euros(ca.ht),
            euros(ca.tva)
        );
        for t in self.tva() {
            let _ = writeln!(
                s,
                "  TVA {:>8} : base HT {}, TVA {}, TTC {}",
                taux(t.taux_bp),
                euros(t.montants.ht),
                euros(t.montants.tva),
                euros(t.montants.ttc)
            );
        }
        if let Some(b) = &self.borne {
            b.en_texte(&mut s);
        }
        if let Some(t) = &self.salle {
            t.en_texte(&mut s);
        }
        for t in &self.tetes {
            let _ = writeln!(
                s,
                "  synchronisation {} : tête locale {}, tête serveur {}",
                t.source, t.locale, t.serveur
            );
        }
        for c in &self.controles {
            let _ = writeln!(
                s,
                "  tilo-verify {} : code {} ({} enregistrements, {} anomalie(s)) — {}",
                c.source, c.code_verify, c.enregistrements, c.anomalies, c.export
            );
        }
        s
    }
}

impl RapportBorne {
    /// Section « service à table » du rapport texte.
    pub fn en_texte(&self, s: &mut String) {
        let _ = writeln!(
            s,
            "SERVICE À TABLE — borne {} — caisse {} — carte : {} catégories ({}), {} articles",
            self.url,
            self.poste,
            self.categories.len(),
            self.categories.join(", "),
            self.articles
        );
        for c in &self.commandes {
            let _ = writeln!(
                s,
                "  table {:6} commande n° {:4} : {} ligne(s), {} TTC (caisse : {}) ; {} ; ticket {}{}",
                c.table,
                c.numero,
                c.lignes,
                euros(c.total_borne),
                c.total_caisse
                    .map_or_else(|| "non reprise".to_owned(), euros),
                c.etats.join(" → "),
                c.ticket.as_deref().unwrap_or("aucun"),
                c.paiement
                    .as_deref()
                    .map(|p| format!(" ({p})"))
                    .unwrap_or_default()
            );
        }
        let encaissees = self.encaissees();
        let total: i64 = encaissees.iter().filter_map(|c| c.total_caisse).sum();
        let _ = writeln!(
            s,
            "  commandes : {} passées, {} encaissées ({} TTC), {} annulée(s) sans ticket ; \
             {} demande(s) traitée(s) ; {} borne(s) de démonstration enregistrée(s) puis \
             révoquée(s) : {}",
            self.commandes.len(),
            encaissees.len(),
            euros(total),
            self.annulees().len(),
            self.demandes_traitees,
            self.bornes.len(),
            self.revoquees
        );
    }
}

impl RapportSalle {
    /// Section « service à table au poste » du rapport texte.
    pub fn en_texte(&self, s: &mut String) {
        let _ = writeln!(
            s,
            "SALLE — caisse {} — plan de salle v{} (JET serveur {}) — {} bon(s) de préparation \
             ({} imprimé(s), postes {}), {} relu(s) au registre pour la table S1",
            self.poste,
            self.plan_version,
            self.plan_jet
                .map_or_else(|| "inchangé".to_owned(), |j| format!("n° {j}")),
            self.bons_emis,
            self.bons_imprimes,
            self.postes_preparation.join(", "),
            self.bons_serveur
        );
        for e in &self.journal {
            let _ = writeln!(s, "  journal de service : {e}");
        }
        for t in &self.tickets {
            let _ = writeln!(
                s,
                "  table {:4} {:12} : ticket {} — {} TTC en {} règlement(s)",
                t.table,
                t.mode,
                t.numero,
                euros(t.ttc),
                t.reglements
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{euros, taux};

    #[test]
    fn formats_francais() {
        assert_eq!(euros(123_456), "1234,56 €");
        assert_eq!(euros(-5), "-0,05 €");
        assert_eq!(taux(550), "5,50 %");
        assert_eq!(taux(2000), "20,00 %");
    }
}
