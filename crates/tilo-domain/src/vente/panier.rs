// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Panier : vente en cours, seul objet mutable du flux de vente (MET § 2.6.1).

use serde::Serialize;

use super::ticket::{
    DescriptionLigne, EvenementVente, LigneSource, NatureTicket, TicketValide, assembler,
};
use crate::calcul::{self, MOTEUR_V, MontantsLigne, pourcentage};
use crate::catalogue::{
    CompositionResolue, LigneResolue, OrigineRemise, RegimeLigne, RemiseAppliquee, RoleLigne,
};
use crate::erreurs::{ErreurCalcul, ErreurVente};
use crate::reglement::{MoyensPaiement, ReglementSaisi, calculer_rendu};
use crate::valeurs::{BasePrix, Code, Devise, Libelle, Montant};

/// Type de remise manuelle de ligne (MET § 2.6.4).
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TypeRemiseLigne {
    /// Pourcentage en points de base, arrondi une fois.
    Pourcent(u16),
    /// Montant total sur la ligne.
    Montant(Montant),
    /// Offert (100 %, F-TAR-06).
    Offert,
}

/// Remise manuelle de ligne, appliquée après les promotions sur le net restant.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct RemiseManuelle {
    /// Type.
    pub type_remise: TypeRemiseLigne,
    /// Libellé imprimé.
    pub libelle: Libelle,
    /// Motif.
    pub motif: Option<Code>,
}

/// Type de remise de ticket.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TypeRemiseTicket {
    /// Pourcentage de la base éligible, arrondi une fois.
    Pourcent(u16),
    /// Montant.
    Montant(Montant),
}

/// Remise de ticket, répartie sur les lignes éligibles au plus fort reste (MET § 4.4).
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct RemiseTicket {
    /// Type.
    pub type_remise: TypeRemiseTicket,
    /// Libellé.
    pub libelle: Libelle,
    /// Motif.
    pub motif: Option<Code>,
}

/// Ligne de panier : valeurs figées à l'ajout (leçon [AUT] : jamais relues du catalogue).
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct LignePanier {
    /// Numéro (jamais réutilisé dans le panier).
    pub num: u32,
    /// Parent.
    pub parent: Option<u32>,
    /// Valeurs résolues.
    pub ligne: LigneResolue,
    /// Remise manuelle.
    pub remise_manuelle: Option<RemiseManuelle>,
    /// Prix du référentiel si le prix a été modifié.
    pub prix_reference: Option<Montant>,
    /// Motif de la modification de prix.
    pub motif_prix: Option<Code>,
    /// Éligible aux remises de ticket.
    pub eligible_remise_ticket: bool,
}

/// Panier modifiable. Consommé par [`Panier::valider`] (typestate : aucune modification après).
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct Panier {
    base: BasePrix,
    lignes: Vec<LignePanier>,
    prochain: u32,
    remises_ticket: Vec<RemiseTicket>,
    evenements: Vec<EvenementVente>,
}

/// État des lignes avant une opération, restauré si elle est refusée.
struct Instantane {
    lignes: Vec<LignePanier>,
    prochain: u32,
}

/// Brut, remises et net calculés d'une ligne de panier.
struct Calculee {
    brut: Montant,
    remises: Vec<RemiseAppliquee>,
    net: Montant,
}

fn calculer_ligne(l: &LignePanier) -> Result<Calculee, ErreurVente> {
    let brut = calcul::brut(l.ligne.prix.pu, l.ligne.quantite)?;
    let mut remises = l.ligne.remises.clone();
    let mut net = brut.checked_sub(Montant::somme(remises.iter().map(|r| r.montant))?)?;
    if net.est_negatif() {
        return Err(ErreurCalcul::RemiseSuperieureAuBrut.into());
    }
    if let Some(r) = &l.remise_manuelle {
        let m = match r.type_remise {
            TypeRemiseLigne::Pourcent(bp) if bp <= 10_000 => pourcentage(net, bp)?,
            TypeRemiseLigne::Pourcent(_) => return Err(ErreurCalcul::RemiseSuperieureAuBrut.into()),
            TypeRemiseLigne::Montant(m) => m,
            TypeRemiseLigne::Offert => net,
        };
        if m.est_negatif() || m > net {
            return Err(ErreurCalcul::RemiseSuperieureAuBrut.into());
        }
        net = net.checked_sub(m)?;
        remises.push(RemiseAppliquee {
            origine: OrigineRemise::Manuelle {
                motif: r.motif.clone(),
            },
            libelle: r.libelle.clone(),
            montant: m,
        });
    }
    Ok(Calculee { brut, remises, net })
}

impl Panier {
    /// Panier vide dans la base donnée (TTC en B2C).
    pub fn nouveau(base: BasePrix) -> Self {
        Self {
            base,
            lignes: Vec::new(),
            prochain: 1,
            remises_ticket: Vec::new(),
            evenements: Vec::new(),
        }
    }

    /// Lignes du panier.
    pub fn lignes(&self) -> &[LignePanier] {
        &self.lignes
    }

    /// Remises de ticket saisies.
    pub fn remises_ticket(&self) -> &[RemiseTicket] {
        &self.remises_ticket
    }

    /// Base du panier.
    pub fn base(&self) -> BasePrix {
        self.base
    }

    fn controler(&self, l: &LigneResolue) -> Result<(), ErreurVente> {
        if l.prix.base != self.base {
            return Err(ErreurVente::BaseIncompatible);
        }
        if !l.quantite.est_positive() || l.prix.pu.est_negatif() {
            return Err(ErreurVente::OperationInterdite(
                "quantité ou prix invalide".to_owned(),
            ));
        }
        Ok(())
    }

    fn pousser(&mut self, parent: Option<u32>, ligne: LigneResolue) -> Result<u32, ErreurVente> {
        let num = self.prochain;
        self.prochain = self
            .prochain
            .checked_add(1)
            .ok_or(ErreurCalcul::Depassement)?;
        let l = LignePanier {
            num,
            parent,
            ligne,
            remise_manuelle: None,
            prix_reference: None,
            motif_prix: None,
            eligible_remise_ticket: true,
        };
        calculer_ligne(&l)?;
        self.lignes.push(l);
        Ok(num)
    }

    /// Contrôle qu'après une opération le panier entier reste calculable (remises de ticket
    /// comprises) ; sinon restaure les lignes d'avant et renvoie l'erreur. Règle commune à toute
    /// opération qui modifie les lignes : un panier accepté à la saisie est toujours validable
    /// et se rejoue à l'identique (F-ENC-09, TECH-STO-05 : valeurs élémentaires conservées et
    /// recalculables). Un panier vide n'a rien à calculer.
    fn verifier_ou_restaurer(&mut self, avant: Instantane) -> Result<(), ErreurVente> {
        if self.lignes.is_empty() {
            return Ok(());
        }
        if let Err(e) = self.calculer() {
            self.restaurer(avant);
            return Err(e);
        }
        Ok(())
    }

    /// Lignes et prochain numéro, pour annuler une opération refusée.
    fn instantane(&self) -> Instantane {
        Instantane {
            lignes: self.lignes.clone(),
            prochain: self.prochain,
        }
    }

    fn restaurer(&mut self, avant: Instantane) {
        self.lignes = avant.lignes;
        self.prochain = avant.prochain;
    }

    fn ligne(&self, num: u32) -> Result<&LignePanier, ErreurVente> {
        self.lignes
            .iter()
            .find(|l| l.num == num)
            .ok_or(ErreurVente::LigneInconnue(num))
    }

    fn ligne_mut(&mut self, num: u32) -> Result<&mut LignePanier, ErreurVente> {
        self.lignes
            .iter_mut()
            .find(|l| l.num == num)
            .ok_or(ErreurVente::LigneInconnue(num))
    }

    /// Ajoute une ligne simple (rôle `ARTICLE`). Retourne son numéro.
    pub fn ajouter(&mut self, l: LigneResolue) -> Result<u32, ErreurVente> {
        if l.role != RoleLigne::Article || l.taux.is_none() {
            return Err(ErreurVente::OperationInterdite(
                "ligne simple attendue".to_owned(),
            ));
        }
        self.controler(&l)?;
        let avant = self.instantane();
        let num = self.pousser(None, l)?;
        self.verifier_ou_restaurer(avant)?;
        Ok(num)
    }

    /// Ajoute un menu résolu : ligne `COMPOSITION` puis ses composants. Retourne le numéro du menu.
    pub fn ajouter_composition(&mut self, c: CompositionResolue) -> Result<u32, ErreurVente> {
        if c.menu.role != RoleLigne::Composition
            || c.composants.is_empty()
            || c.composants
                .iter()
                .any(|x| x.role != RoleLigne::Composant || x.taux.is_none())
        {
            return Err(ErreurVente::OperationInterdite("menu mal formé".to_owned()));
        }
        self.controler(&c.menu)?;
        for x in &c.composants {
            self.controler(x)?;
        }
        // Ajout atomique : un composant refusé n'en laisse aucun dans le panier.
        let avant = self.instantane();
        let ajout = || -> Result<u32, ErreurVente> {
            let parent = self.pousser(None, c.menu)?;
            for x in c.composants {
                self.pousser(Some(parent), x)?;
            }
            self.calculer()?;
            Ok(parent)
        };
        let resultat = ajout();
        if resultat.is_err() {
            self.restaurer(avant);
        }
        resultat
    }

    /// Ajoute une option payante, enfant d'un article, d'un composant ou d'une option
    /// (profondeur ≤ 3, I-VEN-09). La quantité est la quantité totale.
    pub fn ajouter_option(&mut self, parent: u32, l: LigneResolue) -> Result<u32, ErreurVente> {
        if l.role != RoleLigne::Option || l.taux.is_none() {
            return Err(ErreurVente::OperationInterdite(
                "option attendue".to_owned(),
            ));
        }
        self.controler(&l)?;
        let mut profondeur = 1_u8;
        let mut courant = Some(self.ligne(parent)?);
        while let Some(p) = courant {
            match p.ligne.role {
                RoleLigne::Option => {
                    profondeur = profondeur.saturating_add(1);
                    courant = match p.parent {
                        Some(n) => Some(self.ligne(n)?),
                        None => None,
                    };
                }
                RoleLigne::Article | RoleLigne::Composant => break,
                RoleLigne::Composition => {
                    return Err(ErreurVente::OperationInterdite(
                        "option sur un menu".to_owned(),
                    ));
                }
            }
        }
        if profondeur > 3 {
            return Err(ErreurVente::ProfondeurOptions);
        }
        let avant = self.instantane();
        let num = self.pousser(Some(parent), l)?;
        self.verifier_ou_restaurer(avant)?;
        Ok(num)
    }

    /// Supprime une ligne et ses descendants (tracé : JET `LIGNE_SUPPRIMEE`).
    pub fn supprimer(&mut self, num: u32, motif: Option<Code>) -> Result<(), ErreurVente> {
        let racine = self.ligne(num)?;
        if racine.ligne.role == RoleLigne::Composant {
            return Err(ErreurVente::OperationInterdite(
                "supprimer le menu entier".to_owned(),
            ));
        }
        let mut a_supprimer = vec![num];
        let mut i = 0_usize;
        while let Some(&n) = a_supprimer.get(i) {
            a_supprimer.extend(
                self.lignes
                    .iter()
                    .filter(|l| l.parent == Some(n))
                    .map(|l| l.num),
            );
            i = i.saturating_add(1);
        }
        // Refusé (et annulé) si les remises de ticket ne s'appliquent plus sur l'assiette
        // restante : le panier reste toujours calculable (F-ENC-09).
        let avant = self.instantane();
        self.lignes.retain(|l| !a_supprimer.contains(&l.num));
        let lignes_avant = avant.lignes.clone();
        self.verifier_ou_restaurer(avant)?;
        for l in lignes_avant.iter().filter(|l| a_supprimer.contains(&l.num)) {
            self.evenements.push(EvenementVente::LigneSupprimee {
                num: l.num,
                code_article: l.ligne.code_article.clone(),
                quantite: l.ligne.quantite,
                motif: motif.clone(),
            });
        }
        Ok(())
    }

    /// Applique (ou remplace) une remise manuelle de ligne. Refusée si elle dépasse le net, ou
    /// (et annulée) si les remises de ticket déjà saisies ne s'appliquent plus sur la nouvelle
    /// assiette.
    pub fn remise_ligne(&mut self, num: u32, r: RemiseManuelle) -> Result<(), ErreurVente> {
        let l = self.ligne(num)?;
        if matches!(l.ligne.role, RoleLigne::Composition | RoleLigne::Composant) {
            // Répartition d'une remise de menu sur ses composants : reste à faire.
            return Err(ErreurVente::OperationInterdite(
                "remise de ligne sur un menu".to_owned(),
            ));
        }
        let mut essai = l.clone();
        essai.remise_manuelle = Some(r);
        calculer_ligne(&essai)?;
        let avant = self.instantane();
        *self.ligne_mut(num)? = essai;
        self.verifier_ou_restaurer(avant)
    }

    /// Exclut ou réintègre une ligne des remises de ticket. Refusé (et annulé) si les remises
    /// de ticket déjà saisies ne s'appliquent plus sur la nouvelle assiette : le panier reste
    /// toujours dans un état calculable, donc validable et rejouable (F-ENC-09).
    pub fn eligibilite_remise_ticket(
        &mut self,
        num: u32,
        eligible: bool,
    ) -> Result<(), ErreurVente> {
        let l = self.ligne_mut(num)?;
        let avant = l.eligible_remise_ticket;
        l.eligible_remise_ticket = eligible;
        if let Err(e) = self.calculer() {
            self.ligne_mut(num)?.eligible_remise_ticket = avant;
            return Err(e);
        }
        Ok(())
    }

    /// Modifie le prix à la volée (MET § 2.6.5) : la ligne recopie le prix du référentiel, les
    /// promotions automatiques sont retirées (hypothèse : le prix saisi fait foi) et un événement
    /// `PRIX_MODIFIE` est produit. Refusé (et annulé) si les remises de ticket déjà saisies ne
    /// s'appliquent plus sur la nouvelle assiette (par exemple un prix ramené à 0).
    pub fn modifier_prix(&mut self, num: u32, pu: Montant, motif: Code) -> Result<(), ErreurVente> {
        let mut l = self.ligne(num)?.clone();
        if !matches!(l.ligne.role, RoleLigne::Article | RoleLigne::Option) || pu.est_negatif() {
            return Err(ErreurVente::OperationInterdite(
                "modification de prix".to_owned(),
            ));
        }
        let reference = *l.prix_reference.get_or_insert(l.ligne.prix.pu);
        l.ligne.prix.pu = pu;
        l.ligne.remises.clear();
        l.ligne.prix_barre = None;
        l.motif_prix = Some(motif.clone());
        calculer_ligne(&l)?;
        let avant = self.instantane();
        *self.ligne_mut(num)? = l;
        self.verifier_ou_restaurer(avant)?;
        self.evenements.push(EvenementVente::PrixModifie {
            num,
            prix_reference: reference,
            prix: pu,
            motif,
        });
        Ok(())
    }

    /// Ajoute une remise de ticket (appliquée dans l'ordre de saisie, chacune sur le net restant).
    pub fn ajouter_remise_ticket(&mut self, r: RemiseTicket) -> Result<(), ErreurVente> {
        self.remises_ticket.push(r);
        if let Err(e) = self.calculer() {
            self.remises_ticket.pop();
            return Err(e);
        }
        Ok(())
    }

    /// Retire toutes les remises de ticket.
    pub fn retirer_remises_ticket(&mut self) {
        self.remises_ticket.clear();
    }

    /// Retire la remise manuelle d'une ligne (panier non validé, sans effet fiscal). Refusé si
    /// la ligne n'a pas de remise manuelle ; les remises de ticket sont recalculées.
    pub fn retirer_remise_ligne(&mut self, num: u32) -> Result<(), ErreurVente> {
        let l = self.ligne_mut(num)?;
        let Some(ancienne) = l.remise_manuelle.take() else {
            return Err(ErreurVente::OperationInterdite(format!(
                "la ligne {num} n'a pas de remise manuelle"
            )));
        };
        if let Err(e) = self.calculer() {
            self.ligne_mut(num)?.remise_manuelle = Some(ancienne);
            return Err(e);
        }
        Ok(())
    }

    /// Retire la remise de ticket d'indice `indice` (ordre de saisie, à partir de 0) ; les
    /// remises suivantes s'appliquent alors sur le net restant recalculé.
    pub fn retirer_remise_ticket(&mut self, indice: usize) -> Result<(), ErreurVente> {
        if indice >= self.remises_ticket.len() {
            return Err(ErreurVente::OperationInterdite(format!(
                "remise de ticket {indice} inconnue"
            )));
        }
        let ancienne = self.remises_ticket.remove(indice);
        if let Err(e) = self.calculer() {
            self.remises_ticket.insert(indice, ancienne);
            return Err(e);
        }
        Ok(())
    }

    /// Prépare les lignes sources : brut, remises de ligne, parts de remises de ticket au plus
    /// fort reste, recopiées sur chaque ligne (hypothèse D-MET-09 a). // I-VEN-11
    fn sources(&self) -> Result<Vec<LigneSource>, ErreurVente> {
        let mut calc = Vec::with_capacity(self.lignes.len());
        for l in &self.lignes {
            calc.push(calculer_ligne(l)?);
        }
        let mut nets: Vec<Montant> = calc.iter().map(|c| c.net).collect();
        let eligibles: Vec<bool> = self
            .lignes
            .iter()
            .map(|l| l.eligible_remise_ticket && l.ligne.role != RoleLigne::Composition)
            .collect();
        let mut parts: Vec<Vec<Montant>> =
            vec![Vec::with_capacity(self.remises_ticket.len()); self.lignes.len()];
        for r in &self.remises_ticket {
            let poids: Vec<i64> = nets
                .iter()
                .zip(&eligibles)
                .map(|(n, &e)| if e { n.centimes() } else { 0 })
                .collect();
            let base = Montant::somme(nets.iter().zip(&eligibles).filter(|x| *x.1).map(|x| *x.0))?;
            let montant = match r.type_remise {
                TypeRemiseTicket::Pourcent(bp) if bp <= 10_000 => pourcentage(base, bp)?,
                TypeRemiseTicket::Pourcent(_) => return Err(ErreurVente::RemiseTicketImpossible),
                TypeRemiseTicket::Montant(m) => m,
            };
            if montant.est_negatif() || montant > base || (base.est_nul() && !montant.est_nul()) {
                return Err(ErreurVente::RemiseTicketImpossible);
            }
            let repartition = if base.est_nul() {
                vec![Montant::ZERO; poids.len()]
            } else {
                calcul::repartir(montant, &poids)?
            };
            for ((p, n), part) in parts.iter_mut().zip(nets.iter_mut()).zip(repartition) {
                *n = n.checked_sub(part)?;
                p.push(part);
            }
        }
        Ok(self
            .lignes
            .iter()
            .zip(calc)
            .zip(parts)
            .map(|((l, c), parts)| LigneSource {
                num: l.num,
                parent_num: l.parent,
                ref_num: None,
                description: DescriptionLigne {
                    role: l.ligne.role,
                    article: l.ligne.article,
                    code_article: l.ligne.code_article.clone(),
                    libelle: l.ligne.libelle.clone(),
                    categorie: l.ligne.categorie.clone(),
                    unite: l.ligne.unite,
                    nature_operation: l.ligne.nature_operation,
                    pu: l.ligne.prix.pu,
                    base_calcul: l.ligne.prix.base,
                    origine_prix: l.ligne.prix.origine.clone(),
                    pu_affiche: l.ligne.pu_affiche,
                    prix_reference: l.prix_reference,
                    motif_prix: l.motif_prix.clone(),
                    prix_barre: l.ligne.prix_barre,
                    taux: l.ligne.taux.clone(),
                    regime: RegimeLigne::Ca,
                },
                quantite: l.ligne.quantite,
                brut: c.brut,
                remises: c.remises,
                parts,
            })
            .collect())
    }

    fn calculer(&self) -> Result<super::ticket::Assemblage, ErreurVente> {
        let defs: Vec<(Libelle, Option<Code>)> = self
            .remises_ticket
            .iter()
            .map(|r| (r.libelle.clone(), r.motif.clone()))
            .collect();
        assembler(self.base, self.sources()?, &defs)
    }

    /// Totaux provisoires (affichage pendant la saisie).
    pub fn totaux(&self) -> Result<MontantsLigne, ErreurVente> {
        Ok(self.calculer()?.totaux)
    }

    /// Valide le panier : calcule lignes, remises, TVA et rendu, vérifie les invariants I-VEN
    /// et produit le ticket immuable. Le panier est consommé.
    pub fn valider(
        self,
        reglements: &[ReglementSaisi],
        moyens: &MoyensPaiement,
    ) -> Result<TicketValide, ErreurVente> {
        if self.lignes.is_empty() {
            return Err(ErreurVente::PanierVide);
        }
        let a = self.calculer()?;
        let reglements = calculer_rendu(a.totaux.ttc, reglements, moyens)?;
        let t = TicketValide {
            nature: NatureTicket::Vente,
            devise: Devise::Eur,
            base_calcul: self.base,
            moteur_v: MOTEUR_V,
            origine: None,
            lignes: a.lignes,
            remises: a.remises,
            tva: a.tva,
            totaux: a.totaux,
            reglements,
            evenements: self.evenements,
        };
        t.verifier_invariants()?;
        Ok(t)
    }
}
