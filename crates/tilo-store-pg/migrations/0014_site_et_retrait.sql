-- Migration 0014 : site de vente en ligne et retrait payé au poste (F-WEB-01 à 04).
--
-- Rien ici n'est fiscal : la
-- preuve d'une vente est dans sa chaîne scellée. Tout est en ajout seul (web.interdit).

-- Textes exigés avant toute vente à distance : sans eux, le site reste fermé.
CREATE TABLE web.site_mentions (
  site                    TEXT NOT NULL CHECK (site ~ '^[A-Z0-9]{1,16}$'),
  version                 INTEGER NOT NULL CHECK (version >= 1),
  mentions_legales        TEXT NOT NULL CHECK (mentions_legales ~ '\S'),
  conditions_vente        TEXT NOT NULL CHECK (conditions_vente ~ '\S'),
  information_allergenes  TEXT NOT NULL CHECK (information_allergenes ~ '\S'),
  hash_contenu            TEXT NOT NULL CHECK (length(hash_contenu) = 128),
  cree_le                 TIMESTAMPTZ NOT NULL,
  auteur                  TEXT NOT NULL,
  jet_seq                 BIGINT NOT NULL,
  PRIMARY KEY (site, version)
);

-- Secrets des pages de suivi : empreinte SHA-512 seulement.
CREATE TABLE web.commande_suivi (
  empreinte   BYTEA PRIMARY KEY CHECK (octet_length(empreinte) = 64),
  commande_id UUID NOT NULL REFERENCES web.commande (commande_id),
  cree_le     TIMESTAMPTZ NOT NULL
);
CREATE INDEX commande_suivi_commande ON web.commande_suivi (commande_id);

-- Alertes à traiter au back-office.
CREATE TABLE web.alerte (
  alerte_id      BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  nature         TEXT NOT NULL CHECK (nature IN ('MONTANT_DIFFERENT','PAIEMENT_EN_DOUBLE',
                   'PAIEMENT_APRES_EXPIRATION','DOUBLE_ENCAISSEMENT',
                   'TICKET_SANS_COMMANDE')),
  site           TEXT NOT NULL,
  commande_id    UUID NOT NULL REFERENCES web.commande (commande_id),
  -- Transaction du prestataire, ou numéro du ticket en trop d'un poste.
  reference      TEXT NOT NULL CHECK (length(reference) BETWEEN 1 AND 128),
  montant_attendu BIGINT NOT NULL,
  montant_recu   BIGINT NOT NULL,
  horodatage     TIMESTAMPTZ NOT NULL,
  -- Une notification répétée ne lève pas une seconde alerte.
  UNIQUE (nature, reference)
);
CREATE INDEX alerte_site ON web.alerte (site, alerte_id);

CREATE TABLE web.alerte_suivi (
  alerte_id  BIGINT NOT NULL REFERENCES web.alerte (alerte_id),
  suite      TEXT NOT NULL CHECK (suite IN ('REMBOURSEMENT_DEMANDE','REMBOURSEE',
               'REMBOURSEMENT_REFUSE','TRAITEE')),
  horodatage TIMESTAMPTZ NOT NULL,
  acteur     TEXT NOT NULL CHECK (length(acteur) BETWEEN 1 AND 200),
  detail     TEXT CHECK (length(detail) BETWEEN 1 AND 200),
  PRIMARY KEY (alerte_id, suite)
);

-- Réservation exclusive d'une commande à payer au retrait par un poste : dernier événement.
CREATE TABLE web.retrait_reservation (
  commande_id UUID NOT NULL REFERENCES web.commande (commande_id),
  rang        INTEGER NOT NULL CHECK (rang >= 1),
  nature      TEXT NOT NULL CHECK (nature IN ('RESERVEE','LIBEREE')),
  poste       TEXT NOT NULL CHECK (length(poste) BETWEEN 1 AND 64),
  acteur      TEXT NOT NULL CHECK (length(acteur) BETWEEN 1 AND 200),
  horodatage  TIMESTAMPTZ NOT NULL,
  PRIMARY KEY (commande_id, rang)
);

-- Une commande n'est remise, donc encaissée au retrait, qu'une fois.
CREATE UNIQUE INDEX commande_etat_retiree_unique ON web.commande_etat (commande_id)
  WHERE etat = 'RETIREE';

DO $d$
DECLARE t TEXT;
BEGIN
  FOREACH t IN ARRAY ARRAY['site_mentions','commande_suivi','alerte','alerte_suivi',
                           'retrait_reservation'] LOOP
    EXECUTE format('CREATE TRIGGER t_no_upd_del BEFORE UPDATE OR DELETE ON web.%I
                    FOR EACH ROW EXECUTE FUNCTION web.interdit()', t);
    EXECUTE format('CREATE TRIGGER t_no_trunc BEFORE TRUNCATE ON web.%I
                    FOR EACH STATEMENT EXECUTE FUNCTION web.interdit()', t);
    EXECUTE format('GRANT SELECT, INSERT ON web.%I TO caisse_app', t);
  END LOOP;
END $d$;
GRANT SELECT ON web.site_mentions, web.alerte, web.alerte_suivi, web.retrait_reservation
  TO caisse_lecture;
