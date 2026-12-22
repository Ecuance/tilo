// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Une opération du poste virtuel : transaction qui tient la tête de `WEB-<site>`, copie de travail
//! de la [`Memoire`], instant unique. Chaque enregistrement est scellé contre l'état laissé par le
//! précédent, contrôlé puis inscrit par `tilo-store-pg`. Rien n'est retenu avant le `COMMIT`.

use tilo_carte::calcul::InstantVente;
use tilo_domain::vente::TicketValide;
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::chaine::ContexteVerification;
use tilo_fiscal::chaine::EnregistrementScelle;
use tilo_fiscal::cloture::{ClotureScellee, Declenchement, Niveau};
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::hachage::Empreinte512;
use tilo_fiscal::jet::{CodeJet, EvenementJet, Gravite, RefOperateur, RoleRef, sceller_evenement};
use tilo_fiscal::paiement::{PaiementTentativeCanonV1, PhaseTentative, SensPaiement};
use tilo_fiscal::referentiel::{ApplicationJeu, verifier_publication};
use tilo_fiscal::signature::{Verificateur, verificateurs_croises};
use tilo_fiscal::temps::{DateMetier, Horodatage};
use tilo_fiscal::ticket::{Correction, FormeTicket, RefDocument, TicketCanonV1};
use tilo_scellement::conversion::ContexteTicket;
use tilo_scellement::moteur::ContexteCloture;
use tilo_store_pg::source_serveur::EcritureSource;

use crate::memoire::{Memoire, Suivi, donnee};
use crate::types::{ErreurPosteVirtuel, IssuePaiement, PaiementInitie};
use crate::{MOYEN, PERIMETRE, PosteVirtuel};

/// Clôtures émises au plus en une fois (dix ans de mois).
const RATTRAPAGE_MAX: usize = 130;

/// Instant d'une opération.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Instant {
    pub(crate) horodatage: Horodatage,
    pub(crate) tz_min: i16,
    pub(crate) date_metier: DateMetier,
}

pub(crate) fn texte(s: &str) -> ValeurCanonique {
    ValeurCanonique::chaine(s)
}

pub(crate) fn entier(n: u64) -> Result<ValeurCanonique, ErreurPosteVirtuel> {
    i64::try_from(n)
        .map(ValeurCanonique::Entier)
        .map_err(donnee)
}

pub(crate) fn objet_document(r: &RefDocument) -> Result<ValeurCanonique, ErreurPosteVirtuel> {
    Ok(ValeurCanonique::objet([
        ("source_id", texte(r.source_id.as_str())),
        ("seq", entier(r.seq.get())?),
        ("numero", texte(&r.numero)),
        ("hash", texte(&r.hash.en_hex())),
    ]))
}

/// Issue du rattrapage des clôtures.
pub(crate) enum Rattrapage {
    /// Clôtures émises (aucune si rien n'était dû).
    Fait(Vec<ClotureScellee>),
    /// Clôture de cette journée différée : paiements sans issue.
    Differe {
        journee: DateMetier,
        transactions: Vec<String>,
    },
}

/// Opération en cours.
pub(crate) struct Ecriture<'p> {
    pub(crate) pv: &'p PosteVirtuel,
    pub(crate) base: EcritureSource<'p>,
    pub(crate) m: Memoire,
    pub(crate) inst: Instant,
}

impl PosteVirtuel {
    /// Prend la tête de la chaîne et met la mémoire à jour.
    pub(crate) async fn relire(&self) -> Result<(EcritureSource<'_>, Memoire), ErreurPosteVirtuel> {
        let mut base = self.depot.ecrire_source(&self.cles.source).await?;
        let mut m = self.memoire();
        if !m.est_a_jour_possible(&mut base).await? {
            m = self.memoire_vide()?;
        }
        m.rattraper_chaine(&mut base).await?;
        Ok((base, m))
    }

    /// Ouvre une opération à `maintenant`. Deux demandes simultanées sont écrites l'une après
    /// l'autre : la seconde ne porte jamais un instant antérieur à la première. Un recul au-delà
    /// de la tolérance d'horloge est refusé par le registre (TECH-HORO-01).
    pub(crate) async fn ecrire(
        &self,
        maintenant: Horodatage,
    ) -> Result<Ecriture<'_>, ErreurPosteVirtuel> {
        let mut e = self.preparer(maintenant).await?;
        e.justifier_version().await?;
        Ok(e)
    }

    /// Comme [`Self::ecrire`], sans rien sceller : l'appelant qui trouve quelque chose à écrire
    /// appelle d'abord [`Ecriture::justifier_version`].
    pub(crate) async fn preparer(
        &self,
        maintenant: Horodatage,
    ) -> Result<Ecriture<'_>, ErreurPosteVirtuel> {
        let (base, m) = self.relire().await?;
        let mut ms = maintenant.ms_unix();
        if let Some(dernier) = m.dernier_horodatage.map(Horodatage::ms_unix) {
            let tolerance = i64::from(self.politique.tolerance_horloge_ms());
            if ms < dernier && dernier.saturating_sub(ms) <= tolerance {
                ms = dernier;
            }
        }
        let inst = self.instant(ms)?;
        Ok(Ecriture {
            pv: self,
            base,
            m,
            inst,
        })
    }

    fn instant(&self, ms_unix: i64) -> Result<Instant, ErreurPosteVirtuel> {
        let i = InstantVente {
            ms_unix,
            tz_min: self.reglages.fuseau.decalage_min(ms_unix),
        };
        Ok(Instant {
            horodatage: i.horodatage().map_err(donnee)?,
            tz_min: i.tz_min,
            date_metier: i.date_metier().map_err(donnee)?,
        })
    }
}

impl Ecriture<'_> {
    /// Valide la transaction ; la mémoire n'est retenue qu'ensuite.
    pub(crate) async fn valider(self) -> Result<(), ErreurPosteVirtuel> {
        self.base.valider().await?;
        self.pv.retenir(self.m);
        Ok(())
    }

    pub(crate) async fn inscrire(
        &mut self,
        enr: &EnregistrementScelle,
    ) -> Result<(), ErreurPosteVirtuel> {
        self.base.inscrire(core::slice::from_ref(enr)).await?;
        self.m.observer(enr)
    }

    pub(crate) fn evenement(&self, code: CodeJet, date: DateMetier) -> EvenementJet {
        let mut ev = EvenementJet::nouveau(
            code,
            self.inst.horodatage,
            date,
            self.pv.cles.source.clone(),
            &self.pv.reglages.libelle,
            self.pv.reglages.version.clone(),
        );
        ev.tz_min = self.inst.tz_min;
        ev
    }

    pub(crate) async fn jet(&mut self, ev: &EvenementJet) -> Result<(), ErreurPosteVirtuel> {
        let enr = sceller_evenement(
            self.base.etat(),
            ev,
            &self.pv.politique,
            &self.pv.cles.signataires(),
        )?;
        self.inscrire(&enr).await
    }

    /// `VERSION_LOGICIEL` avant toute autre écriture si la version a changé (INV-INALT-14).
    pub(crate) async fn justifier_version(&mut self) -> Result<(), ErreurPosteVirtuel> {
        let nouvelle = &self.pv.reglages.version;
        let Some(ancienne) = self.m.version.clone().filter(|v| v != nouvelle) else {
            return Ok(());
        };
        let build = nouvelle
            .as_str()
            .split_once('+')
            .map_or("INCONNU", |(_, b)| b);
        let (details, majeure) = tilo_version::details_version_logiciel(
            &ancienne,
            nouvelle,
            self.m.version_precedente.as_ref(),
            build,
            self.pv.reglages.justification_version.as_deref(),
        );
        let mut ev = self.evenement(CodeJet::VersionLogiciel, self.inst.date_metier);
        for (cle, v) in details {
            ev = ev.avec_detail(cle, v);
        }
        if majeure {
            ev.gravite = Gravite::Alerte;
        }
        self.jet(&ev).await
    }

    /// `REFERENTIEL_APPLIQUE` si le jeu diffère du dernier appliqué : la publication du serveur est
    /// relue et vérifiée (double signature), comme sur un poste.
    pub(crate) async fn appliquer_jeu(
        &mut self,
        etablissement: &str,
        jeu: &str,
    ) -> Result<(), ErreurPosteVirtuel> {
        let jeu = Empreinte512::depuis_hex(jeu).map_err(donnee)?;
        if self.m.jeu == Some(jeu) {
            return Ok(());
        }
        let publication = self
            .base
            .publication_du_jeu(etablissement, PERIMETRE, &jeu)
            .await?
            .ok_or_else(|| {
                ErreurPosteVirtuel::Metier(format!("jeu {} non publié pour ce site", jeu.en_hex()))
            })?;
        let verificateurs = verificateurs_croises();
        let verificateurs: Vec<&dyn Verificateur> = verificateurs
            .iter()
            .map(|v| v as &dyn Verificateur)
            .collect();
        let (_, publie) = verifier_publication(
            &publication,
            etablissement,
            PERIMETRE,
            &ContexteVerification {
                politiques: &self.pv.politiques,
                trousseau: &self.pv.trousseau_serveur,
                verificateurs: &verificateurs,
            },
        )?;
        if publie.jeu_hash != jeu {
            return Err(donnee("publication d'un autre jeu"));
        }
        let mut ev = self.evenement(CodeJet::ReferentielApplique, self.inst.date_metier);
        for (cle, v) in (ApplicationJeu {
            hash_jeu: jeu,
            nb_versions: publie.nb_versions,
            jeu_precedent: self.m.jeu,
            publication_ref: publication.reference(),
            bascules_futures_nb: publie.bascules_futures_nb,
        })
        .details()?
        {
            ev = ev.avec_detail(cle, v);
        }
        self.jet(&ev).await
    }

    /// Journée passée encore ouverte.
    fn journee_passee(&self) -> Result<Option<DateMetier>, ErreurPosteVirtuel> {
        let aujourd_hui = self.inst.date_metier;
        let j = self.m.moteur.journee_a_clore()?;
        Ok(j.filter(|j| *j < aujourd_hui))
    }

    /// Paiements sans issue qui retiennent le Z de `journee`.
    fn retenue_par(&self, journee: DateMetier) -> Vec<String> {
        self.m
            .sans_issue()
            .iter()
            .filter(|s| s.date_metier <= journee)
            .map(|s| s.paiement.transaction_id.clone())
            .collect()
    }

    /// Ce que [`Self::rattraper`] rendrait sans rien sceller ; `None` : il a quelque chose à écrire.
    pub(crate) fn rien_a_ecrire(&self) -> Result<Option<Rattrapage>, ErreurPosteVirtuel> {
        let Some(journee) = self.journee_passee()? else {
            let due = self.m.moteur.cloture_due(self.inst.date_metier)?;
            return Ok(due.is_none().then(|| Rattrapage::Fait(Vec::new())));
        };
        let transactions = self.retenue_par(journee);
        let deja_differee = self.m.differee.as_deref() == Some(journee.en_texte().as_str());
        Ok(
            (deja_differee && !transactions.is_empty()).then_some(Rattrapage::Differe {
                journee,
                transactions,
            }),
        )
    }

    /// La journée courante est-elle couverte par un exercice réglé ? Clôtures dues déjà faites.
    pub(crate) fn exiger_exercice(&self) -> Result<(), ErreurPosteVirtuel> {
        self.m
            .moteur
            .controler_date(self.inst.date_metier)
            .map_err(|e| ErreurPosteVirtuel::ExerciceNonRegle(e.to_string()))
    }

    /// Émet les clôtures dues avant toute écriture datée d'aujourd'hui (LEG-CLOT-01) : Z de la
    /// journée passée, M et A des périodes écoulées, puis leur miroir unique. Un paiement sans
    /// issue diffère le Z (CL § 5.3, § 6.2) : un seul `CLOTURE_DIFFEREE` par journée.
    pub(crate) async fn rattraper(&mut self) -> Result<Rattrapage, ErreurPosteVirtuel> {
        let aujourd_hui = self.inst.date_metier;
        let passee = self.journee_passee()?;
        let mut faites = Vec::new();
        if let Some(journee) = passee {
            let transactions = self.retenue_par(journee);
            if !transactions.is_empty() {
                self.differer(journee).await?;
                return Ok(Rattrapage::Differe {
                    journee,
                    transactions,
                });
            }
            faites.push(self.cloturer(Niveau::J, journee).await?);
        }
        while let Some(niveau) = self.m.moteur.cloture_due(aujourd_hui)? {
            if faites.len() >= RATTRAPAGE_MAX {
                return Err(donnee("trop de clôtures dues : vérifier l'horloge"));
            }
            faites.push(self.cloturer(niveau, aujourd_hui).await?);
        }
        if !faites.is_empty() {
            let liste = faites
                .iter()
                .map(|c| {
                    texte(&format!(
                        "{}-{}",
                        c.cloture.niveau.code(),
                        c.cloture.numero_niveau
                    ))
                })
                .collect();
            let declenchement = passee.map_or(Declenchement::Cascade, |_| Declenchement::Serveur);
            let mut ev = self
                .evenement(CodeJet::ClotureEffectuee, passee.unwrap_or(aujourd_hui))
                .avec_detail("clotures", ValeurCanonique::Tableau(liste))
                .avec_detail("declenchement", texte(declenchement.code()));
            for c in &faites {
                ev = ev.avec_ref(c.reference.clone(), RoleRef::MiroirDe);
            }
            self.jet(&ev).await?;
        }
        Ok(Rattrapage::Fait(faites))
    }

    async fn differer(&mut self, journee: DateMetier) -> Result<(), ErreurPosteVirtuel> {
        if self.m.differee.as_deref() == Some(journee.en_texte().as_str()) {
            return Ok(());
        }
        let ev = self
            .evenement(CodeJet::ClotureDifferee, journee)
            .avec_detail("niveau", texte(Niveau::J.code()))
            .avec_detail("date_metier", texte(&journee.en_texte()))
            .avec_detail("motif", texte("TENTATIVE_NON_RESOLUE"))
            .avec_detail("tentative_n", ValeurCanonique::Entier(1));
        self.jet(&ev).await
    }

    async fn cloturer(
        &mut self,
        niveau: Niveau,
        journee: DateMetier,
    ) -> Result<ClotureScellee, ErreurPosteVirtuel> {
        let ctx = ContexteCloture {
            declenchement: if niveau == Niveau::J {
                Declenchement::Serveur
            } else {
                Declenchement::Cascade
            },
            operateur: None,
            horodatage: self.inst.horodatage,
            tz_min: self.inst.tz_min,
            version_logicielle: self.pv.reglages.version.clone(),
            referentiel_hash: None,
        };
        let etat = self.base.etat();
        let c = match niveau {
            Niveau::J => self.m.moteur.preparer_z(etat, journee, &ctx)?,
            Niveau::M => self.m.moteur.preparer_m(etat, &ctx)?,
            Niveau::A => self.m.moteur.preparer_a(etat, &ctx)?,
        };
        let enr =
            self.m
                .moteur
                .sceller(etat, &c, &self.pv.politique, &self.pv.cles.signataires())?;
        self.inscrire(&enr).await?;
        ClotureScellee::depuis_enregistrement(&enr).map_err(donnee)
    }

    /// Paiement `transaction_id` de cette commande.
    pub(crate) fn paiement(
        &self,
        commande_id: &str,
        transaction_id: &str,
    ) -> Result<Suivi, ErreurPosteVirtuel> {
        self.m
            .paiements
            .get(transaction_id)
            .filter(|s| s.paiement.commande_id == commande_id)
            .cloned()
            .ok_or_else(|| ErreurPosteVirtuel::PaiementInconnu(transaction_id.to_owned()))
    }

    /// Scelle une tentative `INITIEE`, ou rend celle qui attend encore son issue ou qui a déjà
    /// abouti : une commande n'a jamais deux paiements ouverts à la fois.
    pub(crate) async fn initier(
        &mut self,
        commande_id: &str,
        sens: SensPaiement,
        montant: i64,
        prefixe: &str,
        operateur: RefOperateur,
    ) -> Result<PaiementInitie, ErreurPosteVirtuel> {
        let anterieurs: Vec<_> = self
            .m
            .paiements
            .range(prefixe.to_owned()..)
            .take_while(|(t, _)| t.starts_with(prefixe))
            .filter(|(_, s)| s.paiement.sens == sens)
            .map(|(_, s)| s.paiement.clone())
            .collect();
        if let Some(p) = anterieurs
            .iter()
            .find(|p| matches!(p.phase, PhaseTentative::Initiee | PhaseTentative::Acceptee))
        {
            return Ok(p.clone());
        }
        let transaction_id = format!("{prefixe}{}", anterieurs.len().saturating_add(1));
        let mut canon = self.tentative(commande_id, sens, montant, operateur);
        canon.transaction_id.clone_from(&transaction_id);
        self.sceller_tentative(&canon).await?;
        Ok(self.paiement(commande_id, &transaction_id)?.paiement)
    }

    fn tentative(
        &self,
        commande_id: &str,
        sens: SensPaiement,
        montant: i64,
        operateur: RefOperateur,
    ) -> PaiementTentativeCanonV1 {
        PaiementTentativeCanonV1 {
            mode: Mode::Reel,
            etablissement: self.pv.parametres.etablissement.clone(),
            poste: self.pv.cles.source.clone(),
            libelle_poste: self.pv.reglages.libelle.clone(),
            operateur,
            horodatage: self.inst.horodatage,
            tz_min: self.inst.tz_min,
            date_metier: self.inst.date_metier,
            phase: PhaseTentative::Initiee,
            sens,
            moyen: MOYEN.to_owned(),
            montant,
            terminal: self.pv.reglages.prestataire.clone(),
            transaction_id: String::new(),
            commande: Some(commande_id.to_owned()),
            initiale: None,
            autorisation: None,
            code_reponse: None,
            carte: None,
            motif: None,
            version_logicielle: self.pv.reglages.version.clone(),
        }
    }

    async fn sceller_tentative(
        &mut self,
        canon: &PaiementTentativeCanonV1,
    ) -> Result<(), ErreurPosteVirtuel> {
        let enr = canon
            .sceller(
                self.base.etat(),
                &self.pv.politique,
                &self.pv.cles.signataires(),
            )
            .map_err(tilo_scellement::Erreur::from)?;
        self.inscrire(&enr).await
    }

    /// Scelle l'issue d'un paiement si elle ne l'est pas déjà, puis rattrape les clôtures dues.
    /// L'issue appartient à la journée de sa tentative tant que celle-ci n'est pas close, sinon à
    /// la journée courante, clôtures dues faites d'abord.
    pub(crate) async fn sceller_issue(
        &mut self,
        suivi: &Suivi,
        issue: &IssuePaiement,
    ) -> Result<Rattrapage, ErreurPosteVirtuel> {
        let p = &suivi.paiement;
        // Une issue acceptée est définitive ; après un échec, seule une acceptation tardive ajoute
        // quelque chose ; une issue inconnue peut être précisée.
        let acquise = match p.phase {
            PhaseTentative::Initiee => false,
            PhaseTentative::Inconnue => issue.phase == PhaseTentative::Inconnue,
            PhaseTentative::Acceptee => true,
            PhaseTentative::Refusee | PhaseTentative::Annulee | PhaseTentative::Abandonnee => {
                issue.phase != PhaseTentative::Acceptee
            }
        };
        if acquise {
            return self.rattraper().await;
        }
        let ouverte = self
            .m
            .moteur
            .date_close()
            .is_none_or(|close| suivi.date_metier > close);
        let date_metier = if ouverte {
            suivi.date_metier
        } else {
            let r = self.rattraper().await?;
            if matches!(r, Rattrapage::Differe { .. }) {
                return Ok(r);
            }
            self.exiger_exercice()?;
            self.inst.date_metier
        };
        let canon = PaiementTentativeCanonV1 {
            date_metier,
            phase: issue.phase,
            transaction_id: p.transaction_id.clone(),
            initiale: Some(p.tentative.clone()),
            autorisation: issue.autorisation.clone(),
            code_reponse: issue.code_reponse.clone(),
            carte: issue.carte.clone(),
            motif: issue.motif.clone(),
            ..self.tentative(
                &p.commande_id,
                p.sens,
                p.montant,
                self.pv.operateur_systeme(),
            )
        };
        self.sceller_tentative(&canon).await?;
        self.rattraper().await
    }

    /// Scelle un ticket de la journée courante ; clôtures dues déjà faites.
    pub(crate) async fn sceller_ticket(
        &mut self,
        ticket: &TicketValide,
        operateur: Option<RefOperateur>,
        correction: Option<Correction>,
    ) -> Result<(TicketCanonV1, EnregistrementScelle), ErreurPosteVirtuel> {
        let ctx = ContexteTicket {
            etablissement: self.pv.parametres.etablissement.clone(),
            poste: self.pv.cles.source.clone(),
            libelle_poste: self.pv.reglages.libelle.clone(),
            operateur,
            session: None,
            horodatage: self.inst.horodatage,
            tz_min: self.inst.tz_min,
            date_metier: self.inst.date_metier,
            forme: FormeTicket::Ticket,
            correction,
            lien: None,
            client_ref: None,
            version_logicielle: self.pv.reglages.version.clone(),
            hors_ligne: false,
        };
        let (canon, enr) = self.m.moteur.sceller_vente(
            self.base.etat(),
            ticket,
            &ctx,
            &self.pv.politique,
            &self.pv.cles.signataires(),
        )?;
        self.inscrire(&enr).await?;
        Ok((canon, enr))
    }

    /// Miroir `CONTRE_PASSATION` d'une annulation, juste après elle (INA § 6.4.4, LEG-INALT-05).
    pub(crate) async fn miroir_annulation(
        &mut self,
        canon: &TicketCanonV1,
        enr: &EnregistrementScelle,
        corr: &Correction,
        operateur: RefOperateur,
    ) -> Result<(), ErreurPosteVirtuel> {
        let origine = tilo_fiscal::chaine::RefEnregistrement {
            source_id: corr.origine.source_id.clone(),
            seq: corr.origine.seq,
            hash: corr.origine.hash,
        };
        let mut ev = self
            .evenement(CodeJet::ContrePassation, self.inst.date_metier)
            .avec_ref(enr.reference(), RoleRef::MiroirDe)
            .avec_ref(origine, RoleRef::Origine)
            .avec_detail(
                "correction_ref",
                objet_document(&RefDocument::depuis_enregistrement(enr))?,
            )
            .avec_detail("origine_ref", objet_document(&corr.origine)?)
            .avec_detail("nature", texte(canon.nature.code()))
            .avec_detail("type_correction", texte(corr.type_correction.code()))
            .avec_detail("montant_ttc", ValeurCanonique::Entier(canon.totaux.ttc))
            .avec_detail("motif_code", texte(&corr.motif_code))
            .avec_detail("motif", texte(corr.motif.as_deref().unwrap_or("AUCUN")))
            .avec_detail(
                "origine_periode_close",
                ValeurCanonique::Booleen(corr.origine_periode_close),
            );
        ev.operateur = Some(operateur);
        if corr.origine_periode_close {
            ev.gravite = Gravite::Alerte;
        }
        self.jet(&ev).await
    }
}
