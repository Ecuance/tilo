// SPDX-License-Identifier: LicenseRef-Tilo-Proprietaire
//! Remise en ligne du ticket d'une vente (INA § 8, LEG-TICKET-04, D-MET-14) : première remise
//! `ENVOI_ELECTRONIQUE`, suivante `DUPLICATA` avec son miroir au JET. Le canal est `QR` (affichage
//! d'un justificatif dématérialisé) : le canon n'en a pas d'autre pour une page consultée.

use tilo_carte::moyens_en_ligne;
use tilo_domain::valeurs::Code;
use tilo_fiscal::canon::ValeurCanonique;
use tilo_fiscal::domaine::Mode;
use tilo_fiscal::impression::{
    CanalImpression, ImpressionCanonV1, NatureImpression, identifiant_impression,
};
use tilo_fiscal::jet::{CodeJet, RoleRef};
use tilo_fiscal::numerotation::TypeEnr;
use tilo_fiscal::temps::Horodatage;
use tilo_fiscal::ticket::{RefDocument, TicketCanonV1};
use tilo_peripheriques::gabarit::{Gabarit, Support};
use tilo_peripheriques::rendu::{ContexteRendu, MentionDuplicata, rendre_ticket};

use crate::PosteVirtuel;
use crate::ecriture::{entier, objet_document, texte};
use crate::memoire::donnee;
use crate::types::{ErreurPosteVirtuel, TicketRemis};

/// Duplicatas remis sans responsable (D-INA-06).
const DUPLICATAS_MAX: u32 = 1;
/// Motif d'un duplicata demandé en ligne (INA § 8.2 règle 4).
const MOTIF: &str = "DEMANDE_CLIENT";

impl PosteVirtuel {
    /// Vrai si le ticket `seq` de cette chaîne peut encore être remis en ligne : ni l'original ni
    /// son duplicata, ou l'original seul, l'ont été. Lu sans verrou : le suivi d'une commande
    /// n'attend pas les ventes, et la remise recompte sous verrou.
    pub async fn ticket_remettable(&self, seq: u64) -> Result<bool, ErreurPosteVirtuel> {
        let n = self
            .depot
            .nombre_remises_ticket(self.cles.source.as_str(), seq)
            .await?;
        Ok(n <= DUPLICATAS_MAX)
    }

    /// Remet au client le ticket de sa commande, rendu depuis le canon scellé. La remise est
    /// scellée **avant** d'être rendue.
    pub async fn remettre_ticket(
        &self,
        commande_id: &str,
        maintenant: Horodatage,
    ) -> Result<TicketRemis, ErreurPosteVirtuel> {
        let mut e = self
            .ecrire(maintenant)
            .await?
            .cloturer_ou_differer()
            .await?
            .0;
        let vente = e
            .commande_en_ligne(commande_id)
            .await?
            .ticket
            .ok_or(ErreurPosteVirtuel::TicketAbsent)?;
        let enr = e.base.enregistrement(vente.seq).await?;
        let canon = TicketCanonV1::depuis_enregistrement(&enr).map_err(donnee)?;
        let document = RefDocument::depuis_enregistrement(&enr);
        let rang = e.m.remises.get(&vente.seq).copied().unwrap_or_default();
        if rang > DUPLICATAS_MAX {
            return Err(ErreurPosteVirtuel::DuplicataResponsable(document.numero));
        }
        let rang = (rang > 0).then_some(rang);
        let gabarit = Gabarit::ticket(Support::Escpos80);
        let operateur = self.operateur_systeme();
        let impression = ImpressionCanonV1 {
            mode: Mode::Reel,
            etablissement: self.parametres.etablissement.clone(),
            poste: self.cles.source.clone(),
            libelle_poste: self.reglages.libelle.clone(),
            operateur: operateur.clone(),
            responsable: None,
            horodatage: e.inst.horodatage,
            tz_min: e.inst.tz_min,
            date_metier: e.inst.date_metier,
            document: document.clone(),
            type_document: TypeEnr::TICKET.as_str().to_owned(),
            nature: rang.map_or(NatureImpression::EnvoiElectronique, |_| {
                NatureImpression::Duplicata
            }),
            rang_duplicata: rang,
            canal: CanalImpression::Qr,
            peripherique: None,
            motif_code: rang.map(|_| MOTIF.to_owned()),
            motif: None,
            erreur: None,
            gabarit: gabarit.reference()?,
            version_logicielle: self.reglages.version.clone(),
        }
        .sceller(e.base.etat(), &self.politique, &self.cles.signataires())
        .map_err(|x| ErreurPosteVirtuel::Metier(x.to_string()))?;
        e.inscrire(&impression).await?;
        let identifiant = identifiant_impression(&self.cles.source, impression.en_tete.num_doc);
        if let Some(rang) = rang {
            let ev = e
                .evenement(CodeJet::Duplicata, e.inst.date_metier)
                .avec_ref(impression.reference(), RoleRef::MiroirDe)
                .avec_ref(enr.reference(), RoleRef::Document)
                .avec_detail(
                    "impression_ref",
                    ValeurCanonique::objet([
                        ("source_id", texte(self.cles.source.as_str())),
                        ("seq", entier(impression.en_tete.seq.get())?),
                        ("numero", texte(&identifiant)),
                        ("hash", texte(&impression.hash.en_hex())),
                    ]),
                )
                .avec_detail("document_ref", objet_document(&document)?)
                .avec_detail("type_document", texte(TypeEnr::TICKET.as_str()))
                .avec_detail("rang", entier(u64::from(rang))?)
                .avec_detail("motif", texte(MOTIF))
                .avec_detail("canal", texte(CanalImpression::Qr.code()));
            e.jet(&ev).await?;
        }
        let duplicata = rang.map(|rang| MentionDuplicata {
            rang,
            horodatage: e.inst.horodatage,
            tz_min: e.inst.tz_min,
            operateur: operateur.nom_affiche,
            poste: self.cles.source.as_str().to_owned(),
            identifiant_impression: identifiant,
        });
        // Libellé du moyen à la place de son code, sur la seule copie affichée.
        let mut canon = canon;
        let moyens = moyens_en_ligne().map_err(donnee)?;
        for r in &mut canon.reglements {
            if let Ok(m) = Code::nouveau(&r.moyen)
                .map_err(donnee)
                .and_then(|c| moyens.actif(&c).map_err(donnee))
            {
                m.libelle.as_str().clone_into(&mut r.moyen);
            }
        }
        let rendu = rendre_ticket(&canon, &document, &gabarit, &ContexteRendu { duplicata })?;
        e.valider().await?;
        Ok(TicketRemis {
            numero: document.numero,
            texte: rendu.en_texte_ecran(),
            duplicata: rang,
        })
    }
}
