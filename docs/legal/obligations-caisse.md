# Obligations légales applicables aux logiciels et systèmes de caisse (France)

> Document de référence juridique du projet caisse enregistreuse.
> **État du droit au : 18/12/2026** (§ 5.10, § 7 TECH-EINV et § 10.2 : **21/12/2026**). Rédigé à partir des sources officielles consultées ce jour (BOFiP, Journal officiel), complétées par des sources secondaires quand elles sont signalées comme telles.
> Ce document n'est pas un avis juridique. Toute mention **[à vérifier]** signale un point que je n'ai pas pu confirmer sur une source officielle primaire. Ne citez pas ces points en audit sans les avoir contrôlés.
> Légifrance a bloqué la consultation automatisée (HTTP 403). Les textes législatifs cités ici viennent donc **des PDF du Journal officiel** (loi n° 2026-534, ordonnances n° 2025-1247 et n° 2026-671) et de la doctrine BOFiP qui les reproduit. Les identifiants Légifrance sont donnés pour vérification manuelle.

---

## Table des matières

1. [Synthèse exécutive](#1-synthèse-exécutive)
2. [Chronologie des textes (2015 à 2027)](#2-chronologie-des-textes-2015-à-2027)
3. [Textes législatifs et réglementaires](#3-textes-législatifs-et-réglementaires)
4. [Doctrine BOFiP : BOI-TVA-DECLA-30-10-30](#4-doctrine-bofip--boi-tva-decla-30-10-30)
5. [Exigences formalisées (identifiants LEG-*)](#5-exigences-formalisées-identifiants-leg-)
6. [Référentiels de certification (LNE et NF525)](#6-référentiels-de-certification-lne-et-nf525)
7. [Traduction en exigences techniques (TECH-*)](#7-traduction-en-exigences-techniques-tech-)
8. [Justification : certificat ou attestation](#8-justification--certificat-ou-attestation)
9. [Contrôle et sanctions](#9-contrôle-et-sanctions)
10. [Obligations connexes : tickets, facturation électronique, e-reporting](#10-obligations-connexes--tickets-facturation-électronique-e-reporting)
11. [Points ouverts, risques et veille](#11-points-ouverts-risques-et-veille)
12. [Sources](#12-sources)

---

## 1. Synthèse exécutive

| Axe | Règle | Source principale |
|---|---|---|
| Champ | Assujetti à la TVA qui enregistre avec un logiciel ou un système de caisse les règlements de clients **non assujettis** (opérations sans facture) | CGI art. 286 I 3° bis ; BOI-TVA-DECLA-30-10-30 §1, §10 à §45 |
| 4 conditions | Inaltérabilité, sécurisation, conservation, archivage (« ISCA ») | CGI art. 286 I 3° bis ; BOI §75 à §260 |
| Restitution | Données archivées restituées « dans un format répondant aux normes établies par l'administration » (depuis le 27/06/2026) | Loi n° 2026-534 art. 87 II 1° |
| Clôtures | Journalière, mensuelle et annuelle (ou par exercice), « cumulatives et impératives », avec grand total de période et total perpétuel | BOI §170 |
| Conservation | 6 ans aujourd'hui ; **10 ans** pour les documents dont le délai expire après le 01/01/2027 | LPF art. L. 102 B ; loi n° 2026-534 art. 36 |
| Archivage | Au moins annuel ou par exercice, figé et daté, format ouvert, notice en français | BOI §220 à §260 |
| Preuve | Certificat d'un organisme accrédité **ou** attestation individuelle de l'éditeur (modèle BOI-LETTRE-000242), rétablie depuis le 21/02/2026 | CGI art. 286 I 3° bis mod. loi n° 2026-103 art. 125 ; BOI §270, §360 à §390 |
| Sanction | 7 500 € par logiciel ou système non justifié ; 60 jours pour se mettre en conformité | CGI art. 1770 duodecies ; BOI-CF-INF-20-10-20 §570 et §580 |
| Contrôle | Intervention inopinée (L. 80 O LPF) ; 30 jours pour produire le justificatif ; terminaux de paiement à présenter (amende de 7 500 € par appareil non présenté) | LPF art. L. 80 O ; CGI art. 1770 quaterdecies |
| 2027 | Transfert de la TVA dans le CIBS au 01/01/2027 (obligation reprise à l'art. **L. 216-40 CIBS**, qui renvoie à un décret) ; abrogation de l'art. 286 CGI **différée** jusqu'aux textes réglementaires | Ord. n° 2025-1247 art. 15 ; ord. n° 2026-671 art. 19 |

**Recommandation de conception (déduite des textes, pas un texte) :** viser la **certification par un organisme accrédité** (LNE ou NF525/Infocert), et non la seule attestation éditeur. Deux raisons :
1. la version de l'art. L. 80 O LPF en vigueur depuis le 27/06/2026 et la rédaction de l'art. 1770 duodecies prévue au 01/01/2027 ne visent que le **certificat** (§ 3.6 et § 11) ;
2. le sort de l'attestation après 2027 dépend d'un décret non publié à ce jour.

Dimensionner aussi la conservation à **10 ans au moins** (L. 102 B modifié et C. com. art. L. 123-22).

---

## 2. Chronologie des textes (2015 à 2027)

| Date | Événement | Source |
|---|---|---|
| 29/12/2015 | Loi n° 2015-1785 (LFR 2015), art. 88 : crée le 3° bis du I de l'art. 286 CGI | Cité par BOFiP et infocert.org/nf525 |
| 01/01/2018 | Entrée en vigueur de l'obligation | BOI-TVA-DECLA-30-10-30 ; infocert.org/nf525 |
| 16/02/2025 | Loi n° 2025-127 (LF 2025), art. 43 : supprime l'attestation individuelle de l'éditeur | BOI-TVA-DECLA-30-10-30-20251001 §275 ; ACTU-2025-00160 |
| 16/04/2025 | Tempérament : engagement ferme de l'éditeur auprès d'un certificateur au plus tard le 31/08/2025 | ACTU-2025-00160 |
| 01/10/2025 | Date butoir de certification reportée au 01/09/2026 | ACTU-2025-00160 |
| 17/12/2025 | Ordonnance n° 2025-1247 : recodification de la TVA dans le CIBS | JO du 20/12/2025 |
| 21/02/2026 | Loi n° 2026-103 (LF 2026), art. 125 : **rétablit l'attestation individuelle de l'éditeur** | ACTU-2026-00073 |
| 25/03/2026 | Mise à jour du BOFiP : BOI-TVA-DECLA-30-10-30-20260325, BOI-CF-COM-20-60, BOI-CF-INF-20-10-20, BOI-LETTRE-000242 | ACTU-2026-00073 |
| 27/06/2026 | Loi n° 2026-534 (lutte contre les fraudes), art. 87 : nouveau L. 80 O LPF (terminaux de paiement), alinéa « restitution » ajouté au 286 3° bis, création de l'art. 1770 quaterdecies ; art. 36 : L. 102 B passe à 10 ans | JO n° 148 du 26/06/2026 |
| 27/07/2026 | Ordonnance n° 2026-671 : ajuste le CIBS et reporte la recodification du 01/09/2026 au **01/01/2027** | JO n° 174 du 28/07/2026, art. 17 et 19 |
| 01/09/2026 | Généralisation de la facturation électronique (réception pour toutes les entreprises ; émission et e-reporting pour les GE et ETI) | impots.gouv.fr (page mise à jour le 01/09/2026) |
| 01/01/2027 | Entrée en vigueur du CIBS « TVA » ; art. L. 102 B à 10 ans | Ord. n° 2026-671 art. 19 ; loi n° 2026-534 art. 36 II |
| 21/02/2026 | Loi n° 2026-103 (LF 2026), art. 123 : réécrit le CGI art. 289 bis (plateformes agréées, ex-PDP), 290 et 290 A (e-reporting de transaction et de paiement) | Sources secondaires concordantes **[texte à vérifier sur Légifrance]** |
| 27/07/2026 | Décret n° 2026-677 et arrêté du 27/07/2026 : annexe II du CGI (art. 242 nonies B et suivants), fréquences de l'e-reporting, changement de plateforme | JO du 28/07/2026 **[sources secondaires, texte à lire]** |
| 30/09/2026 | BOFiP : BOI-TVA-DECLA-20-30-50 (e-reporting de transaction) et BOI-TVA-DECLA-20-30-60 (paiement) | bofip.impots.gouv.fr (§ 1 à § 40 de BOI-TVA-DECLA-20-30-50 lus) |
| 18/12/2026 | Spécifications externes de la facturation électronique v3.3 (flux 10 : e-reporting) | impots.gouv.fr/specifications-externes-b2b |
| 01/09/2027 | Émission de factures électroniques et e-reporting (dont B2C) pour les PME, TPE et micro-entreprises | BOI-TVA-DECLA-20-30-50 § 10 (30/09/2026, lu) |

---

## 3. Textes législatifs et réglementaires

### 3.1 CGI, art. 286, I, 3° bis (en vigueur au 18/12/2026)

- **Version :** en vigueur depuis le 27/06/2026, modifiée par la loi n° 2026-534 du 25/06/2026. Identifiant Légifrance indiqué par les moteurs de recherche : LEGIARTI000054337091 **[consultation directe bloquée, à vérifier]**.
- **Texte reconstitué :** à partir du texte de base cité par le BOFiP, de la loi n° 2026-103 art. 125 et de la loi n° 2026-534 art. 87 :

> « 3° bis Si elle effectue des livraisons de biens et des prestations de services ne donnant pas lieu à facturation conformément à l'article 289 du présent code et enregistre ces opérations au moyen d'un logiciel ou d'un système de caisse, utiliser un logiciel ou un système satisfaisant à des conditions d'inaltérabilité, de sécurisation, de conservation et d'archivage des données en vue du contrôle de l'administration fiscale, attestées par un certificat délivré par un organisme accrédité dans les conditions prévues à l'article L. 433-4 du code de la consommation **ou par une attestation individuelle de l'éditeur, conforme à un modèle fixé par l'administration** ;
> **Les données archivées mentionnées au premier alinéa du présent 3° bis sont restituées dans un format répondant aux normes établies par l'administration ;** »

- **Ajouts sourcés :**
  - « ou par une attestation individuelle de l'éditeur, conforme à un modèle fixé par l'administration » : loi n° 2026-103 du 19/02/2026, art. 125, 1°, applicable à compter du 21/02/2026 (ACTU-2026-00073).
  - Alinéa « Les données archivées […] restituées dans un format répondant aux normes établies par l'administration » : loi n° 2026-534 du 25/06/2026, art. 87, II, 1° (texte lu dans le JO).
  - Renvoi à l'art. L. 433-4 du code de la consommation : BOI-TVA-DECLA-30-10-30 §270 et §320.
- **[à vérifier]** Je n'ai pas identifié les « normes établies par l'administration » pour la restitution (format, arrêté, spécification). Aucune source trouvée ne les publie à ce jour.

### 3.2 Recodification : CIBS, art. L. 216-40 (à compter du 01/01/2027)

Texte issu de l'ordonnance n° 2026-671 du 27/07/2026, lu dans le JO n° 174 du 28/07/2026 (Livre II, chapitre VI, sous-section 3 « Fiabilisation des données fiscales », paragraphe 1 « Comptabilité ») :

> « **Article L. 216-40** — Un décret détermine les caractéristiques auxquelles répondent les systèmes informatisés, logiciels ou systèmes de caisse que l'assujetti doit utiliser pour comptabiliser les opérations qu'il effectue à titre onéreux et qui ne sont pas soumises à l'obligation de facturation prévue à l'article L. 216-30.
> Ces procédés satisfont à des conditions d'inaltérabilité et de sécurisation, ainsi qu'aux conditions de conservation et d'archivage des données prévues à l'article L. 102 B du livre des procédures fiscales, qui permettent le contrôle de celles-ci par l'administration.
> Ces obligations sont adaptées pour l'exploitation des discothèques et pour les services d'accès à des lieux où sont organisés des spectacles dont l'accès est subordonné à l'émission d'un billet d'entrée. »

- L'art. L. 216-39 (comptabilité « suffisamment précise », conservée selon L. 102 B LPF) le précède.
- **Numérotation :** dans l'ordonnance n° 2025-1247, ce texte portait le n° **L. 216-48**. L'ordonnance n° 2026-671 a renuméroté le chapitre : le L. 216-48 actuel porte sur la transmission des données d'encaissement (e-reporting). Les textes de 2025-2026 qui visent « L. 216-48 » pour les caisses (loi n° 2026-534 art. 87 III et IV ; rédaction future de l'art. 1770 duodecies et de L. 80 O) se lisent donc dans l'ancienne numérotation. **[à vérifier sur Légifrance : correspondance L. 216-48 (2025) vers L. 216-40 (2027), et répercussion de la modification « d'archivage et de restitution » de la loi n° 2026-534 art. 87 III, absente du texte de L. 216-40 tel que publié par l'ordonnance n° 2026-671]**
- **Entrée en vigueur :** 01/01/2027 (ord. n° 2026-671, art. 19, I ; art. 17, 2° remplace la date du 01/09/2026 par le 01/01/2027 dans l'art. 49 de l'ord. n° 2025-1247).
- **Abrogation différée de l'art. 286 CGI :** l'ordonnance n° 2025-1247, art. 15, dispose : « La suppression ou l'abrogation des dispositions mentionnées dans la colonne de gauche du tableau suivant prend effet à compter de l'entrée en vigueur des dispositions réglementaires qui les reprendront […] ». La ligne « Articles 286 et 286 bis » y figure, avec comme base de reprise « Articles L. 161-1, L. 246-6 et L. 246-12 » du CIBS. **Conséquence probable :** l'art. 286 CGI, dont le 3° bis et l'attestation éditeur, reste applicable tant que le décret n'est pas publié. **[à vérifier : interprétation à confirmer par la doctrine 2027]**
- **Décret d'application :** non trouvé au 18/12/2026 **[à vérifier]**.

### 3.3 CGI, art. 1770 duodecies (amende)

- **Montant :** 7 500 € par logiciel ou système de caisse pour lequel l'assujetti ne justifie pas de la conformité (BOI-CF-INF-20-10-20 §570).
- **Version en vigueur depuis le 21/02/2026 :** la loi n° 2026-103 art. 125, 2° insère après « production » les mots « de l'attestation ou » (texte de l'amendement AN n° I-CF602 repris dans l'article). **[à vérifier : rédaction exacte sur Légifrance, JORFARTI000053508893]**
- **Deuxième alinéa :** délai de 60 jours pour se mettre en conformité une fois l'amende appliquée (renvoi fait par L. 80 O ; BOI-CF-INF-20-10-20 §580).
- **Rédaction prévue au 01/01/2027** (ord. n° 2025-1247, disposition « 9° A l'article 1770 duodecies », texte lu dans le JO du 20/12/2025) :
  > « […] qui effectue des livraisons de biens et des prestations de services non soumises à l'obligation de facturation résultant des articles L. 216-38 et L. 216-39 du code des impositions sur les biens et services et enregistre ces opérations au moyen d'un logiciel ou d'un système de caisse, de ne pas produire **le certificat** prévu en application de l'article L. 216-48 du même code attestant que le ou les logiciels ou systèmes de caisse qu'elle détient satisfont aux obligations prévues par ce même article »

  Cette rédaction **ne mentionne plus l'attestation**. Elle a été écrite avant la LF 2026. **[à vérifier : rédaction consolidée au 01/01/2027 après l'ord. n° 2026-671 et la LF 2026 ; un site secondaire signale un renvoi à L. 216-40]**

### 3.4 CGI, art. 1770 quaterdecies (terminaux de paiement), nouveau

Créé par la loi n° 2026-534, art. 87, II, 2° (texte lu dans le JO), en vigueur depuis le 27/06/2026 :
> « Le fait, pour une personne assujettie à la taxe sur la valeur ajoutée disposant de terminaux ou de systèmes de paiement électronique pour encaisser les paiements de ses clients, de ne pas les présenter ou de n'en présenter qu'une partie aux agents intervenant en application de l'article L. 80 O du livre des procédures fiscales entraîne l'application d'une amende de 7 500 € par appareil non présenté. »

### 3.5 CGI, art. 1770 undecies (éditeurs et fournisseurs de logiciels frauduleux)

Amende de 15 % du chiffre d'affaires tiré de la commercialisation, et solidarité de paiement des droits, pour l'éditeur ou toute personne ayant permis un usage frauduleux (BOI-CF-COM-20-60 §140). L'utilisateur encourt les droits éludés et une majoration de 80 % (CGI art. 1729, c) (même §).

### 3.6 LPF, art. L. 80 O (intervention inopinée)

Rédaction issue de la loi n° 2026-534, art. 87, I (texte lu dans le JO du 26/06/2026), en vigueur depuis le 27/06/2026 :
- **I.** Les agents ayant au moins le grade de contrôleur peuvent intervenir de manière inopinée, entre 8 h et 20 h ou, en dehors de ces heures, durant les heures d'activité, dans les locaux professionnels (hors domicile privé), afin de :
  - « 1° Vérifier la détention par l'assujetti **du certificat** mentionné au 3° bis du I de l'article 286 du code général des impôts pour chacun des logiciels ou systèmes de caisse qu'il détient ;
  - 2° Se faire présenter les terminaux ou les systèmes de paiement électronique utilisés par l'assujetti pour encaisser les paiements de ses clients, que ces terminaux soient reliés ou non à une caisse enregistreuse, et en relever les références ainsi que l'identifiant des comptes bancaires sur lesquels sont versés les fonds encaissés. »
- **II.** Remise d'un avis d'intervention.
- **III.** Procès-verbal consignant les références des logiciels ou systèmes de caisse et les manquements. Il fait courir un délai de **trente jours** pour formuler des observations et, le cas échéant, fournir le certificat. Si les justificatifs sont apportés dans ce délai, l'amende de l'art. 1770 duodecies n'est pas appliquée. En cas de refus de l'intervention, l'amende est appliquée.
- **IV.** L'intervention ne relève pas des procédures de contrôle de l'impôt (art. L. 10 à L. 54 A LPF).
- **Point d'attention :** le texte vise uniquement le « certificat », alors que l'art. 286 permet aussi l'attestation. La doctrine BOI-CF-COM-20-60 (25/03/2026, antérieure à la loi) mentionne « l'attestation ou le certificat ». **[à vérifier : articulation officielle, mise à jour BOFiP postérieure au 27/06/2026 non trouvée]**
- **Au 01/01/2027** (ord. n° 2025-1247 art. 12, 29°, dans la rédaction issue de la loi n° 2026-534 art. 87 IV), le 1° du I vise « [le certificat] permettant d'attester, pour chacun des procédés d'enregistrement des opérations qu'elle détient, du respect des obligations résultant de l'article L. 216-48 du code des impositions sur les biens et services ».

### 3.7 LPF, art. L. 102 B (durée de conservation)

- **Version en vigueur (depuis le 01/01/2023) :** « Les livres, registres, documents ou pièces sur lesquels peuvent s'exercer les droits de communication, d'enquête et de contrôle de l'administration doivent être conservés pendant un délai de **six ans** à compter de la date de la dernière opération mentionnée sur les livres ou registres ou de la date à laquelle les documents ou pièces ont été établis. » Les documents établis ou reçus sur support informatique doivent être conservés sous cette forme. (Texte cité par sources secondaires ; Légifrance LEGIARTI000033815239 **[à vérifier]**.)
- **Modification (loi n° 2026-534, art. 36, texte lu dans le JO) :** « doivent être conservés pendant un délai de six » devient « sont conservés pendant un délai de **dix** » (I, 1er alinéa ; idem pour le I bis). **II. –** « Le présent article s'applique aux documents et aux pièces dont le délai de conservation expire après le 1er janvier 2027. »
- **Effet pratique :** tout document encore dans son délai de 6 ans au 01/01/2027 bascule sur 10 ans. Pour un système neuf, la conservation est de **10 ans**.
- **Remarque :** le BOFiP caisse (§155, §250) et le référentiel LNE v1.8 (exigences 11, 16, 17) parlent encore de 6 ans (7 ans pour la génération d'archives). Ils n'ont pas encore été mis à jour.

### 3.8 Code de commerce, art. L. 123-22

« Les documents comptables et les pièces justificatives sont conservés pendant **dix ans**. Les documents comptables relatifs à l'enregistrement des opérations et à l'inventaire sont établis et tenus sans blanc ni altération d'aucune sorte […] » (texte cité par sources secondaires concordantes ; Légifrance **[à vérifier]**). Ce texte s'applique aux commerçants. Le délai court à compter de la clôture de l'exercice (sources secondaires).

### 3.9 Code pénal, art. 441-1 (faux)

« Constitue un faux toute altération frauduleuse de la vérité, de nature à causer un préjudice et accomplie par quelque moyen que ce soit, dans un écrit ou tout autre support d'expression de la pensée qui a pour objet ou qui peut avoir pour effet d'établir la preuve d'un droit ou d'un fait ayant des conséquences juridiques. Le faux et l'usage de faux sont punis de trois ans d'emprisonnement et de 45 000 euros d'amende. » (Rappelé par BOI-TVA-DECLA-30-10-30 §400.)

### 3.10 Code de la consommation, art. L. 433-4

Ce texte fixe les conditions d'accréditation des organismes certificateurs. Le BOFiP y renvoie (§270, §320). Organisme accrédité en France ou dans un autre État membre de l'UE, membre de la coopération européenne pour l'accréditation (§320). Texte non consulté directement **[à vérifier]**.

---

## 4. Doctrine BOFiP : BOI-TVA-DECLA-30-10-30

- **Version en vigueur :** BOI-TVA-DECLA-30-10-30-20260325, publiée le 25/03/2026. C'est la plus récente listée au 18/12/2026.
- **Versions antérieures :** 01/10/2025, 16/04/2025, 19/05/2021, 30/12/2020, 04/07/2018, 03/08/2016.
- URL : https://bofip.impots.gouv.fr/bofip/10691-PGP.html/identifiant=BOI-TVA-DECLA-30-10-30-20260325
- Les §50 à §260 ont été relus dans la version 2026 et concordent avec la version 2025-10-01. Les §110, §160 et §210 sont vides (« [] »).
- **Attention :** cette version est antérieure à la loi n° 2026-534 (L. 80 O, restitution, L. 102 B à 10 ans) et au CIBS 2027.

### 4.1 Introduction et champ d'application (§1 à §45)

| § | Contenu |
|---|---|
| §1 | Obligation pour l'assujetti qui enregistre les règlements de clients particuliers via un logiciel ou système de caisse. Le dispositif « ne crée pas d'obligation de s'équiper d'un logiciel ou système de caisse ». Un simple facturier, un journal papier ou un tableur sans mémorisation sont hors champ (version 2025). |
| §10 | **Exclusion B2B :** sont exclus les assujettis qui réalisent exclusivement des opérations avec des professionnels (opérations facturées). Les activités mixtes B2B et B2C sont dans le champ. Facturer volontairement un particulier ne dispense pas. Les mandataires qui gèrent les règlements sont concernés. Les particuliers vendeurs sur plateformes sont concernés s'ils sont assujettis. |
| §20 | Filiales et succursales d'entreprises étrangères concernées. Les entreprises étrangères non établies en France sont hors champ par tempérament. |
| §25 | **Exclusions :** franchise en base (CGI art. 293 B et 293 B bis), remboursement forfaitaire agricole (art. 298 quater et 298 quinquies), opérations exclusivement exonérées. |
| §30 | **Définition :** système doté d'une fonction de caisse qui mémorise et enregistre « extra-comptablement » des paiements. Un logiciel qui crée une écriture « brouillard » modifiable est dans le champ. Tous modes de règlement. Logiciels en ligne (SaaS) inclus. Balances, automates et bornes avec fonction de règlement inclus. TPE bancaires seuls et prestataires de paiement exclus. |
| §35 | **Tempérament :** dispense si **tous** les paiements passent par un établissement de crédit (ou une banque de l'UE avec échange automatique) soumis au droit de communication. La dispense tombe dès qu'une partie des paiements se fait autrement (espèces, chèques cadeaux…). |
| §37 | Exemples. L'exemple 3 (paiement en ligne avec chèques cadeaux ou espèces) n'est pas dispensé. L'exemple 4 (distributeurs d'essence, péages, bornes limitées à la carte ou au virement) est dispensé. |
| §40 | **Logiciels multifonctions :** concernés dès qu'ils ont une fonction de caisse. Seule la fonction caisse doit être sécurisée. |
| §45 | **Logiciels libres et développements internes :** concernés. Les modifications ne doivent pas altérer les conditions de sécurisation. |

### 4.2 Données concernées (§50 et §55)

§50 : toutes les données liées à une transaction, y compris tout justificatif émis avant, au moment ou après le paiement, et les données de réception du paiement. Détail ligne par ligne :
- numéro du justificatif ;
- date et heure (année, mois, jour, heure, minute) ;
- numéro de caisse (non exigé pour un logiciel de facturation avec fonction caisse) ;
- montant total TTC ;
- détail des articles : libellé, quantité, prix unitaire, total HT de la ligne, taux de TVA ;
- données de réception du paiement (mode de règlement) ;
- traces des modifications et corrections.

Sont aussi visées les données de traçabilité et d'intégrité, les données servant à générer les archives, et les données des modes « école » ou « test ».

§55 : dans les §60 à §260, « logiciel ou système de caisse » désigne le logiciel lui-même ou, pour un multifonction, sa seule fonction caisse.

### 4.3 Conditions générales (§60 à §75)

- **§60 :** le logiciel doit offrir « un accès de l'administration fiscale à l'ensemble des données enregistrées ». La loi ne fixe ni cahier des charges ni solution technique.
- **§70 :** un logiciel comptable avec fonction caisse doit aussi respecter l'intangibilité des écritures (procédure de validation) et les normes de remise des fichiers (LPF L. 47 A ; BOI-CF-IOR-60-40).
- **§75 :** enregistrer toutes les données de paiement d'origine, les rendre inaltérables, les conserver de façon sécurisée et permettre leur archivage.

### 4.4 Condition 1 : inaltérabilité (§80 à §120)

- **§80 :** toutes les données du §50 doivent être inaltérables.
- **§90 :** les corrections, faites dans le logiciel ou en dehors, passent par des opérations de « plus » et de « moins », jamais par modification directe des données d'origine. Les écritures de correction sont elles-mêmes enregistrées et inaltérables.
- **§100 :** deux niveaux sont exigés.
  - Inaltérabilité logique de **haut niveau** : aucune fonction de modification pour l'utilisateur, et un moyen technique de détecter et prouver tout contournement.
  - Inaltérabilité de **bas niveau** : les données stockées restent intègres, ce que prouve par exemple une empreinte numérique à clé privée ou un chaînage.
  - La solution couvre les données d'origine et les corrections, avec traçage des modifications. L'administration doit accéder aux données d'origine et au détail daté des opérations et corrections.
- **§120 :** tout procédé technique fiable est admis pour garantir l'intégrité dans le temps : empêcher la modification des données validées, détecter et tracer toute modification, prouver l'absence d'altération depuis l'enregistrement, fournir un système de preuve.

### 4.5 Condition 2 : sécurisation (§130 à §150)

- **§130 :** sécuriser les données du §50, les données de modification et les données servant à produire les justificatifs émis. Empêcher toute suppression ou modification « sans laisser de trace ». La sécurisation ne vise pas la restriction des droits d'accès : elle vise l'enregistrement de toute saisie et modification, quel que soit l'utilisateur.
- **§140 :** procédés admis : tout procédé fiable permettant de restituer les données dans leur état d'origine, par exemple le chaînage des enregistrements ou la signature électronique.
- **§150 : mode école ou test.** Les paiements fictifs (formation) doivent être sécurisés. Leurs données, justificatifs et opérateur doivent être clairement identifiés, par exemple avec la mention « factice » ou « simulation » sur les justificatifs.

### 4.6 Condition 3 : conservation (§155 à §200)

- **§155 :** les données restent dans le logiciel ou sont purgées après export par la fonction d'archivage vers un support externe. Les preuves d'intégrité et de traçabilité sont conservées 6 ans (L. 102 B ; **10 ans** après le 01/01/2027, voir § 3.7). Aucune impression papier n'est exigée.
- **§170 : clôtures.** Clôtures journalière, mensuelle et annuelle (ou par exercice si décalé). « Ces trois échéances sont cumulatives et impératives. » Chaque clôture calcule et enregistre de manière inaltérable des données cumulatives : **grand total de la période** et **total perpétuel**.
  - Le grand total de la période correspond au chiffre d'affaires depuis le début de la période.
  - Le total perpétuel correspond au chiffre d'affaires depuis la première utilisation. Il n'est jamais remis à zéro.
  - Un changement de matériel ou de logiciel remet les compteurs à zéro, et les anciens compteurs sont archivés et sécurisés. Une simple mise à jour de version ne remet pas les compteurs à zéro.
  - Les totaux de contrôle restent dans le logiciel, protégés, et ne sont jamais purgés.
  - Remarque : un logiciel de facturation avec fonction caisse peut ne pas prévoir ces clôtures s'il fournit à la demande le chiffre d'affaires d'une période.
- **§180 :** conserver toutes les données du §50 ligne par ligne, plus les cumuls du §170. Conserver uniquement les tickets Z ne respecte pas L. 102 B.
- **§190 :** système centralisé : la conservation peut se faire au niveau central (données ligne à ligne et cumuls).
- **§200 :** logiciel de facturation : conservation possible dans le module de création, intégrité préservée.

### 4.7 Condition 4 : archivage (§220 à §260)

- **§220 :** archivage à une périodicité choisie, au maximum annuelle ou par exercice. L'archivage fige les données et leur donne une **date certaine**. Un procédé technique garantit l'intégrité des archives et leur conformité aux données d'origine. Archivage et sauvegarde sont deux choses distinctes.
- **§230 :** archives lisibles par l'administration lors d'un contrôle, y compris après un changement de logiciel. **Format ouvert** et **notice explicative en français** obligatoires. Le chiffrement est admis si l'administration peut lire sans contrainte (par exemple avec une clé fournie par l'éditeur).
- **§240 :** traçabilité fiable de la génération des archives. Les traces des procédures de purge et d'archivage sont conservées.
- **§250 :** avant toute purge, produire un fichier d'archive complet sur un support externe ou un stockage distant sécurisé. Les éditeurs doivent proposer une fonction de génération d'archives. L'utilisateur conserve les archives 6 ans (10 ans après le 01/01/2027).
- **§260 :** purge partielle seulement. Les données cumulatives (grand total et total perpétuel) des périodes purgées restent en ligne et sécurisées.

### 4.8 Justification (§270 à §390) : voir § 8

### 4.9 Sanctions (§400 à §420) : voir § 9

---

## 5. Exigences formalisées (identifiants LEG-*)

Convention : **LEG-<AXE>-<n°>**. Chaque exigence cite sa source. « Doit » signale une obligation légale ou doctrinale. « Recommandé » signale un choix de conception ou un référentiel non obligatoire.

### 5.1 Champ d'application (LEG-CHAMP)

| ID | Exigence | Source |
|---|---|---|
| LEG-CHAMP-01 | L'obligation s'applique à tout assujetti à la TVA qui enregistre au moyen d'un logiciel ou système de caisse des opérations ne donnant pas lieu à facturation (clients non assujettis). | CGI 286 I 3° bis ; CIBS L. 216-40 (2027) ; BOI §1 |
| LEG-CHAMP-02 | Les activités mixtes B2B et B2C sont dans le champ. Les activités exclusivement B2B en sont exclues. | BOI §10 |
| LEG-CHAMP-03 | Exclusions : franchise en base, remboursement forfaitaire agricole, opérations exclusivement exonérées. | BOI §25 |
| LEG-CHAMP-04 | Les logiciels SaaS, les balances, automates et bornes avec fonction de règlement, et les logiciels multifonctions (seule la fonction caisse est visée) sont concernés. | BOI §30, §40 |
| LEG-CHAMP-05 | Dispense seulement si 100 % des paiements passent par un établissement de crédit soumis au droit de communication. Un seul paiement en espèces ou par chèque cadeau supprime la dispense. | BOI §35, §37 |
| LEG-CHAMP-06 | Les logiciels libres et les développements internes sont concernés. L'entité qui modifie le périmètre fiscal devient « éditeur ». | BOI §45, §310, §315 |
| LEG-CHAMP-07 | Les sociétés mandatées pour gérer les règlements sont concernées. | BOI §10 |
| LEG-CHAMP-08 | Obligations adaptées pour les discothèques et la billetterie de spectacles (ancien CGI 290 quater). | CIBS L. 216-40 al. 3 (2027) |
| LEG-CHAMP-09 | Un logiciel ou système de caisse accessible en ligne est dans le champ. Un site n'acceptant que la carte ou le virement est dispensé par tempérament, y compris par un prestataire de services de paiement si celui-ci remplit les conditions du § 35 ; il ne l'est plus si l'entreprise accepte d'autres modes (espèces, cartes cadeaux). Tilo scelle les ventes en ligne dans tous les cas. | BOI §30, §35, §37 (ex. 1 à 3), version du 25/03/2026 |

### 5.2 Données (LEG-DATA)

| ID | Exigence | Source |
|---|---|---|
| LEG-DATA-01 | Enregistrer pour chaque transaction : n° de justificatif, date et heure à la minute, n° de caisse, total TTC, lignes (libellé, quantité, PU, total HT ligne, taux TVA), mode(s) de règlement, traces des corrections. | BOI §50 |
| LEG-DATA-02 | Enregistrer aussi les données de traçabilité, d'intégrité, d'archivage et du mode école ou test. | BOI §50 |
| LEG-DATA-03 | Les données sont enregistrées dès qu'un justificatif (provisoire, définitif, duplicata) peut être émis. | BOI §50 (« avant, au moment ou après le paiement ») ; LNE v1.8 exig. 3 |
| LEG-DATA-04 | Donner à l'administration un accès à l'ensemble des données enregistrées. | BOI §60 |

### 5.3 Inaltérabilité (LEG-INALT)

| ID | Exigence | Source |
|---|---|---|
| LEG-INALT-01 | Aucune modification ni suppression directe des données d'origine. | CGI 286 I 3° bis ; BOI §80 |
| LEG-INALT-02 | Toute correction passe par des écritures de « plus » et de « moins » (écriture inverse ou complémentaire), elles-mêmes inaltérables. | BOI §90 |
| LEG-INALT-03 | Inaltérabilité logique de haut niveau : aucune fonction de modification, et détection prouvable des contournements. | BOI §100 |
| LEG-INALT-04 | Inaltérabilité de bas niveau : preuve d'intégrité des données stockées (empreinte à clé privée, chaînage). | BOI §100 |
| LEG-INALT-05 | L'administration accède aux données d'origine et au détail daté des corrections. | BOI §100 |
| LEG-INALT-06 | L'intégrité reste démontrable dans le temps (prouver l'absence d'altération depuis l'enregistrement). | BOI §120 |

### 5.4 Sécurisation (LEG-SECU)

| ID | Exigence | Source |
|---|---|---|
| LEG-SECU-01 | Aucune suppression ni modification « sans laisser de trace », quel que soit l'utilisateur, administrateur compris. | BOI §130 |
| LEG-SECU-02 | Sécuriser aussi les données servant à produire les justificatifs émis. | BOI §130 |
| LEG-SECU-03 | Procédé fiable : chaînage des enregistrements ou signature électronique. | BOI §140 |
| LEG-SECU-04 | Mode école ou test : opérations sécurisées, identifiées comme fictives, justificatifs marqués « factice » ou « simulation », opérateur identifié. | BOI §150 |

### 5.5 Conservation et clôtures (LEG-CONS, LEG-CLOT)

| ID | Exigence | Source |
|---|---|---|
| LEG-CONS-01 | Conserver toutes les données de caisse et les preuves d'intégrité et de traçabilité pendant le délai de L. 102 B : 6 ans, porté à **10 ans** pour les documents dont le délai expire après le 01/01/2027. | LPF L. 102 B ; loi n° 2026-534 art. 36 ; BOI §155 |
| LEG-CONS-02 | Conserver les pièces comptables et justificatives 10 ans (commerçants). | C. com. L. 123-22 **[texte à vérifier]** |
| LEG-CONS-03 | Conserver les données ligne par ligne. Les seuls tickets Z sont insuffisants. | BOI §180 |
| LEG-CONS-04 | La conservation peut être centralisée (serveur) si les données ligne à ligne et les cumuls y sont conservés. | BOI §190 |
| LEG-CONS-05 | Les documents établis sous forme informatique sont conservés sous cette forme. | LPF L. 102 B I al. 2 |
| LEG-CLOT-01 | Clôtures journalière, mensuelle et annuelle (ou par exercice), cumulatives et impératives. | BOI §170 |
| LEG-CLOT-02 | À chaque clôture, calculer et enregistrer de manière inaltérable le grand total de la période et le total perpétuel. | BOI §170 |
| LEG-CLOT-03 | Le total perpétuel n'est jamais remis à zéro, même lors d'une mise à jour de version. Un changement de logiciel ou de matériel remet à zéro, avec archivage et sécurisation des anciens compteurs. | BOI §170 |
| LEG-CLOT-04 | Les totaux de contrôle restent en ligne, protégés, et ne sont jamais purgés. | BOI §170, §260 |
| LEG-CLOT-05 | Aucune nouvelle transaction ni correction dans une période clôturée. | LNE v1.8 exig. 6 (référentiel, pas un texte de loi) |

### 5.6 Archivage et restitution (LEG-ARCH)

| ID | Exigence | Source |
|---|---|---|
| LEG-ARCH-01 | Archiver au moins une fois par an ou par exercice. L'archive fige les données et leur donne une date certaine. | BOI §220 |
| LEG-ARCH-02 | Garantir par un procédé technique l'intégrité des archives et leur conformité aux données d'origine. | BOI §220 |
| LEG-ARCH-03 | Format ouvert et notice explicative en français. Chiffrement admis si l'administration peut lire sans contrainte. | BOI §230 |
| LEG-ARCH-04 | Archives lisibles et vérifiables même après un changement de logiciel ou de version. | BOI §230 ; LNE v1.8 exig. 12 |
| LEG-ARCH-05 | Tracer de façon fiable la génération des archives et les purges. | BOI §240 |
| LEG-ARCH-06 | Avant toute purge, produire une archive complète sur un support externe ou un stockage distant sécurisé. Fournir une fonction de génération d'archives. | BOI §250 |
| LEG-ARCH-07 | Purge partielle seulement : les cumuls restent en ligne. | BOI §260 |
| LEG-ARCH-08 | Restituer les données archivées dans un format conforme aux normes établies par l'administration. | CGI 286 I 3° bis dernier al. (loi n° 2026-534 art. 87 II 1°) **[normes non identifiées]** |
| LEG-ARCH-09 | Archivage et sauvegarde sont distincts : la sauvegarde ne remplace pas l'archive fiscale. | BOI §220 |

### 5.7 Justification et versions (LEG-JUST, LEG-VERS)

| ID | Exigence | Source |
|---|---|---|
| LEG-JUST-01 | Justifier la conformité par un certificat d'organisme accrédité (C. consom. L. 433-4) **ou** par une attestation individuelle de l'éditeur conforme au modèle BOI-LETTRE-000242. Un seul des deux suffit. | CGI 286 I 3° bis ; BOI §270, §390 |
| LEG-JUST-02 | Un document par logiciel ou système. Tempérament : un seul document pour des systèmes strictement identiques d'une même entité. | BOI §280 |
| LEG-JUST-03 | L'éditeur (détenteur du code source et maître des paramètres) fait produire le certificat ou établit l'attestation, et le remet à l'achat ou au téléchargement. L'assujetti détient le document de la version utilisée. | BOI §290, §300 |
| LEG-JUST-04 | Toute intervention qui altère les fonctions de sécurisation invalide le document. L'intervenant devient éditeur pour la nouvelle version. | BOI §315 |
| LEG-JUST-05 | Un **logiciel développé en interne** ne peut pas être couvert par une auto-attestation de l'assujetti. Il faut une certification par organisme accrédité, sauf si l'activité réelle déclarée est l'édition de logiciels de caisse. | BOI §315 (exemple 3), §375 |
| LEG-JUST-06 | L'attestation est nominative, signée par l'éditeur ou son représentant légal, en français (ou avec traduction certifiée). Elle mentionne la conformité, le nom et les références du logiciel (version, licence) et la date d'acquisition. Une clause des CGV ne suffit pas. | BOI §360 à §375 |
| LEG-JUST-07 | Le certificat mentionne explicitement le respect des conditions légales françaises. Il porte sur la version détenue ou sur la version majeure (avec audit régulier). Il est renouvelé selon les évolutions de version, pas selon une durée calendaire. | BOI §330 |
| LEG-VERS-01 | Version majeure : elle modifie un paramètre qui impacte les conditions ISCA et exige un nouveau document. Version mineure : elle ne modifie pas ces paramètres. | BOI §340, §380 |
| LEG-VERS-02 | L'attestation reste valable pour les versions mineures si elle identifie la racine de la version majeure et ses subdivisions. | BOI §380 |
| LEG-VERS-03 | La version est identifiable par l'assujetti (par ex. numéro de licence) lors d'un contrôle. | BOI-CF-COM-20-60 §90 |

### 5.8 Contrôle et sanctions (LEG-SANC)

| ID | Exigence ou risque | Source |
|---|---|---|
| LEG-SANC-01 | Amende de 7 500 € par logiciel ou système non justifié. L'administration n'a pas à prouver une fraude. | CGI 1770 duodecies ; BOI-CF-INF-20-10-20 §560, §570 |
| LEG-SANC-02 | 30 jours après le PV pour produire le justificatif (sinon l'amende s'applique), puis 60 jours francs pour se mettre en conformité. L'amende peut être renouvelée. | LPF L. 80 O III ; BOI-CF-COM-20-60 §180, §190 ; BOI-CF-INF-20-10-20 §580 |
| LEG-SANC-03 | Amende de 7 500 € par terminal de paiement non présenté lors de l'intervention. | CGI 1770 quaterdecies |
| LEG-SANC-04 | Faux certificat ou fausse attestation : 3 ans d'emprisonnement et 45 000 € d'amende, y compris pour l'éditeur étranger et pour l'assujetti qui en fait usage sciemment. | C. pén. 441-1 ; BOI §400, §410 |
| LEG-SANC-05 | Usage frauduleux découvert : droits éludés et 80 % (utilisateur) ; 15 % du CA et solidarité (éditeur). | CGI 1729 c ; CGI 1770 undecies ; BOI-CF-COM-20-60 §140 |

### 5.9 Justificatifs remis au client (LEG-TICKET)

| ID | Exigence | Source |
|---|---|---|
| LEG-TICKET-01 | Pas d'impression systématique du ticket de caisse (sauf exceptions). Ticket remis à la demande. Affichage de cette faculté près du lieu de paiement. | C. env. L. 541-15-10 IV ; décrets n° 2022-1565 et n° 2023-237 (cités par DGCCRF et CNIL) **[textes à vérifier]** |
| LEG-TICKET-02 | Note obligatoire pour les prestations de services d'au moins 25 € TTC, et à la demande du client. Mentions fixées par l'arrêté n° 83-50/A du 3 octobre 1983. | Arrêté du 3 octobre 1983, art. 1 (cité par DGCCRF) **[liste des mentions à vérifier]** |
| LEG-TICKET-03 | Note de restaurant et d'hôtel : arrêté de 1967 (date discordante selon les sources). | DGCCRF **[à vérifier]** |
| LEG-TICKET-04 | Duplicata marqué « duplicata » et réimpressions tracées. | Référentiel LNE v1.8 exig. 9 (pas un texte de loi) |

### 5.10 Facturation électronique et e-reporting (LEG-EINV)

*Révisé le 2026-12-21 (lot N, facturation) : état du droit au 21/12/2026.* Sources primaires lues ce jour : fiches DGFiP « Données de transaction à transmettre » et « Données de paiement à transmettre » (MAJ août 2026), BOI-TVA-DECLA-20-30-50 (30/09/2026, § 1 à § 40), page impots.gouv.fr « Je passe à la facturation électronique » (modifiée le 01/09/2026) et page des spécifications externes (v3.3 du 18/12/2026). Légifrance bloquant toujours la consultation automatisée (HTTP 403), les articles du CGI cités sont lus **à travers** ces documents officiels qui les citent ; leur texte consolidé reste **[à vérifier]**.

| ID | Exigence | Source |
|---|---|---|
| LEG-EINV-01 | Réception des factures électroniques obligatoire pour toutes les entreprises depuis le 01/09/2026. | impots.gouv.fr (généralisation « effective depuis le 1er septembre 2026 », page modifiée le 01/09/2026) ; BOI-TVA-DECLA-20-30-50 § 10 (calendrier) |
| LEG-EINV-02 | E-reporting des données de transaction B2C (agrégats journaliers par taux de TVA) et des données de paiement via une plateforme agréée (PA) : depuis le 01/09/2026 pour les GE, ETI et assujettis uniques, **01/09/2027** pour les PME et micro-entreprises (franchise en base comprise). | BOI-TVA-DECLA-20-30-50 § 10 et § 20 (30/09/2026, **lu**) ; CGI art. 290 et 290 A (rédaction de la loi n° 2026-103 du 19/02/2026, art. 123) **[texte consolidé à vérifier sur Légifrance]** |
| LEG-EINV-03 | À partir de 2027, la caisse couvre les opérations non soumises à facturation (CIBS L. 216-40, renvoi à L. 216-30). Les factures B2B émises depuis la caisse relèvent de la facturation électronique. | CIBS L. 216-40 (ord. n° 2026-671) |
| LEG-EINV-04 | **Émission** électronique des factures entre assujettis établis en France par une **plateforme agréée** (PA, ex-PDP ; le portail public n'échange plus de factures, il tient l'annuaire et concentre les données) : PME et micro-entreprises au **01/09/2027**. Formats du socle : **CII**, **UBL** et format **mixte Factur-X** (XML CII + PDF/A-3), profils **EN 16931** et **EXTENDED-CTC-FR** (norme AFNOR XP Z12-012). | CGI art. 289 bis (loi n° 2026-103, art. 123) ; décret n° 2026-677 et arrêté du 27/07/2026 (JO du 28/07/2026) ; impots.gouv.fr, spécifications externes v3.3 du 18/12/2026 (renvoi à XP Z12-012) — **[formats et profils : sources secondaires concordantes, arrêté à lire]** |
| LEG-EINV-05 | **Mentions obligatoires de la facture** (rappel et nouveautés) : identité, adresse et SIREN du vendeur et de l'acquéreur, n° de TVA intracommunautaire (vendeur ; acquéreur quand il est établi en France), **numéro unique fondé sur une séquence chronologique et continue**, date d'émission, date de la livraison ou de fin de prestation si elle diffère, désignation, quantité, prix unitaire HT, taux, total HT **par taux**, TVA par taux, totaux HT et TVA, devise ; selon les cas : motif d'exonération, régime particulier (marge), autoliquidation, **option pour la TVA d'après les débits**, adresse de livraison si différente, minorations et majorations. Nouvelles mentions de la réforme : **SIREN du client**, **catégorie de l'opération** (livraison de biens `LB`, prestation de services `PS`, ou les deux `LBPS`), adresse de livraison, option débits. Entre professionnels s'y ajoutent date d'échéance, taux des pénalités de retard et indemnité forfaitaire de recouvrement (40 €). | Fiche DGFiP « Données de transaction à transmettre » (MAJ août 2026, **lue**, tableau B2B international reprenant CGI ann. II art. 242 nonies A et ann. IV art. 41 septies D) ; CGI ann. II art. 242 nonies A modifié par les décrets n° 2022-1299 et n° 2024-1195 **[texte à vérifier]** ; C. com. L. 441-9 et D. 441-5 **[à vérifier]** |
| LEG-EINV-06 | Facture rectificative et avoir : **numéro et date de la facture initiale** rectifiée ou annulée. | Fiche DGFiP « Données de transaction » (MAJ août 2026, **lue** : n° au 01/09/2026, date au 01/09/2027) |
| LEG-EINV-07 | **E-reporting de transaction B2C** (art. 290 ; données de l'art. 242 nonies M de l'ann. II) : SIREN du redevable, période, mention « Option pour le paiement de la taxe d'après les débits » le cas échéant ; données **agrégées par jour** et, pour chaque **catégorie** (livraisons de biens soumises à la TVA ; prestations de services soumises à la TVA ; opérations non situées en France (art. 258 A 1° et 259 B) ; régimes de la marge (art. 266 1 e, 268, 297 A)), la **base HT totale** et le **montant de TVA**, en euros, **par taux**. Codes de catégorie des spécifications externes (flux 10.3, champ TT-81) : `TLB1`, `TPS1`, `TNT1`, `TMA1`. | Fiche DGFiP « Données de transaction à transmettre » (MAJ août 2026, **lue**) ; codes : spécifications externes, annexe 6 **[sources secondaires, à vérifier dans le paquet v3.3]** |
| LEG-EINV-08 | **E-reporting de paiement** (art. 290 A ; ann. II art. 242 nonies P) : seulement pour les opérations dont la TVA est **exigible à l'encaissement** (prestations de services), hors autoliquidation et option débits. Pour les opérations B2C transmises en agrégats : **date du jour d'encaissement** et **montant total encaissé, en euros, par taux de TVA**, agrégés par jour. Pour une facture électronique déposée sur une PA : statut « encaissée » enrichi (n° de facture, date, montant par taux). | Fiche DGFiP « Données de paiement à transmettre » (MAJ août 2026, **lue**) |
| LEG-EINV-09 | **Fréquences** : transactions décadaires au réel normal mensuel, mensuelles au réel normal trimestriel et au régime simplifié, bimestrielles en franchise en base ; paiements mensuels (bimestriels en franchise). Aucune transmission pour une période sans opération. | Décret n° 2026-677 et arrêté du 27/07/2026 ; BOI-TVA-DECLA-20-30-50-30 (30/09/2026) **[sources secondaires concordantes, sous-section BOFiP non lue]** |
| LEG-EINV-10 | **Facture demandée après une vente en caisse déjà intégrée à l'e-reporting B2C** (client qui se révèle professionnel) : la vente n'est pas annulée en caisse ; la facture électronique porte le **cadre de facturation « TVA déjà collectée »** (BT-23 : `B7` livraison de biens, `S7` prestation de services), qui l'exclut du pré-remplissage de la TVA collectée du vendeur (pas de double comptage) tout en ouvrant le droit à déduction de l'acheteur. | Norme AFNOR XP Z12-014 v1.4 du 30/06/2026, annexe A, cas d'usage n° 30, citée par legifiscal.fr **[source secondaire, norme à lire]** |

### 5.11 Catalogue et prix (LEG-CAT) — exigences candidates

*Ajouté le 2026-12-19* depuis l'étude [contraintes-catalogue-prix.md](../etudes/contraintes-catalogue-prix.md) § 10.1 (sources détaillées : § 12 de l'étude). Ces exigences sont **candidates** : elles n'ont pas encore été relues sur source primaire (la plupart des textes sont « identifiés » [O-id] et non lus directement, Légifrance bloquant la consultation automatisée). Celles que l'étude marque † (point **[à vérifier]** de son § 11.2, VC-01 à VC-14) sont marquées **candidate (à vérifier)**. Elles relèvent de l'information du consommateur, de la TVA et de la métrologie, pas des 4 conditions de l'art. 286 I 3° bis, sauf LEG-CAT-01 à 07 (taux recopiés dans les données de règlement) et LEG-CAT-19.

| ID | Exigence | Source | Statut |
|---|---|---|---|
| LEG-CAT-01 | Le taux de TVA d'une opération est celui en vigueur à la date du fait générateur, selon la nature du produit, le mode de consommation et le territoire. | CGI art. 269, 278 à 281 nonies (CIBS au 01/01/2027) | candidate |
| LEG-CAT-02 | Taux métropole : 20 %, 10 %, 5,5 %, 2,1 %. | CGI art. 278, 279, 278-0 bis, 281 quater et s. | candidate |
| LEG-CAT-03 | Taux de Corse : 0,9 %, 2,1 %, 10 % (dont ventes à consommer sur place et alcool sur place), 13 %. | CGI art. 297 ; BOI-TVA-GEO-10-10 | candidate |
| LEG-CAT-04 | Guadeloupe, Martinique, La Réunion : 8,5 % et 2,1 % (1,05 % †) ; Guyane et Mayotte : TVA non applicable. | CGI art. 294, 296, 296 bis | **candidate (à vérifier)** |
| LEG-CAT-05 | Boissons alcooliques au taux normal en toutes circonstances (métropole, DOM) ; restauration sur place et consommation immédiate à 10 % ; consommation différée à 5,5 %. | CGI art. 278-0 bis, 279 ; BOI-TVA-LIQ-30-10-10 ; BOI-ANNX-000495 | candidate |
| LEG-CAT-06 | Un menu à taux multiples est ventilé selon une méthode rationnelle appliquée menu par menu ; à défaut, tout le menu est au taux normal. | BOI-TVA-LIQ-30-20-10-20 § 80 | candidate |
| LEG-CAT-07 | Franchise en base : aucune TVA facturée et mention légale obligatoire (référence CGI puis CIBS au 01/01/2027 †). | CGI art. 293 B ; ord. n° 2026-671 | **candidate (à vérifier)** |
| LEG-CAT-08 | Les prix annoncés au consommateur sont exprimés TTC, en euros, frais de livraison précisés ; tout produit exposé est marqué sans incertitude ; les lots indiquent le prix de chaque produit. | C. conso. L. 112-1 ; arrêté du 03/12/1987 | candidate |
| LEG-CAT-09 | Le prix à l'unité de mesure est indiqué pour les préemballés visés et seul pour le vrac ; les quantités vendues au poids sont mesurées par un instrument légal. | Directive 98/6/CE ; arrêté du 16/11/1999 ; C. conso. L. 120-1 | candidate |
| LEG-CAT-10 | Réduction de quantité d'un produit de grande consommation (surface ≥ 400 m²) : mention imposée pendant 2 mois. | Arrêté du 16/04/2024 | candidate |
| LEG-CAT-11 | Toute annonce de réduction de prix indique le prix antérieur, égal au prix le plus bas pratiqué envers tous les consommateurs dans les 30 jours précédant la (première) réduction, sauf produits à altération rapide. | C. conso. L. 112-1-1 | candidate |
| LEG-CAT-12 | Note de prestation de services ≥ 25 € TTC (et sur demande) avec dénomination, prix unitaire, unité et quantité de chaque prestation ou produit, totaux HT et TTC ; double conservé 2 ans. | Arrêté n° 83-50/A du 03/10/1983 | candidate |
| LEG-CAT-13 | Désignations, factures et justificatifs remis au consommateur sont rédigés en français. | Loi n° 94-665, art. 2 | candidate |
| LEG-CAT-14 | Balance de vente directe : IPFNA conforme et vérifiée périodiquement ; facturation au poids net. | Directive 2014/31/UE ; décret n° 2001-387 ; arrêté du 26/05/2004 | candidate |
| LEG-CAT-15 | Éco-contribution DEEE (et ameublement †) répercutée à l'identique, en sus du prix unitaire, visible et séparée sur étiquette et facture. | C. env. L. 541-10-20, L. 541-10-21 | **candidate (à vérifier)** |
| LEG-CAT-16 | Vente d'alcool : interdite aux mineurs avec exigence de preuve de majorité ; pas d'offre à volonté ni de vente au forfait ; happy hour accompagnée de réductions sur les boissons sans alcool † ; restrictions horaires applicables. | C. santé publ. L. 3342-1, L. 3322-9, L. 3323-1 †, L. 3331-4 | **candidate (à vérifier)** |
| LEG-CAT-17 | Les 14 allergènes de l'annexe II INCO sont communiqués pour toutes les denrées, y compris non préemballées, en restauration et avant la conclusion d'une vente à distance. | Règl. (UE) 1169/2011 ; décret n° 2015-447 | candidate |
| LEG-CAT-18 | En restauration, l'origine ou la provenance des viandes bovines, porcines, ovines et de volailles est indiquée avant la commande, y compris à emporter et en livraison. | Décrets n° 2002-1465 mod., 2022-65, 2024-171, 2024-760, 2025-141 | candidate |
| LEG-CAT-19 | E-reporting B2C : agrégats journaliers par catégorie de transaction (TLB1, TPS1, TNT1, TMA1) et par taux ; factures électroniques avec unité Rec. 20, catégorie UNTDID 5305 et motif VATEX. | CGI art. 290, 290 A ; spécifications externes DGFiP v3.2 ; EN 16931 | candidate |

### 5.12 Vente à distance au consommateur (LEG-WEB)

*Ajouté le 2026-12-22* pour le site de vente (F-WEB-01 à F-WEB-04, [ADR 0006](../adr/0006-site-poste-virtuel.md)). Ces règles relèvent du droit de la consommation, pas des 4 conditions de l'art. 286 I 3° bis. Textes européens et fiches officielles lus le 22/12/2026 ; les articles nationaux cités le sont **d'après ces fiches**, Légifrance n'ayant pas pu être consulté.

| ID | Exigence | Source |
|---|---|---|
| LEG-WEB-01 | Le bouton qui valide une commande payante porte la seule mention « commande avec obligation de paiement » ou une formule analogue dénuée d'ambiguïté ; à défaut, le consommateur n'est pas lié. Les moyens de paiement acceptés sont indiqués au plus tard au début de la commande. | Directive 2011/83/UE, art. 8 § 2 et § 3 ; Entreprendre.Service-Public F23455 |
| LEG-WEB-02 | Conditions générales de vente et mentions légales accessibles sur le site ; confirmation du contrat sur un support durable, au plus tard à la livraison. | Directive 2011/83/UE, art. 8 § 7 ; Entreprendre.Service-Public F23455 |
| LEG-WEB-03 | Denrées vendues à distance : les informations obligatoires, dont les allergènes et y compris pour les denrées non préemballées, sont fournies avant la conclusion de l'achat, sans frais, et de nouveau à la livraison. | Règlement (UE) n° 1169/2011, art. 9 § 1 c), art. 14 § 1 et § 2, art. 44 § 1 a) ; Entreprendre.Service-Public F32192 |
| LEG-WEB-04 | Pas de droit de rétractation pour les biens susceptibles de se détériorer ou de se périmer rapidement. L'exploitant l'indique dans ses conditions de vente. Le cas des produits à date de durabilité minimale reste à vérifier (V-40). | Directive 2011/83/UE, art. 16 c) et d) ; Service-Public F10485 |

---

## 6. Référentiels de certification (LNE et NF525)

Ces référentiels **ne sont pas des textes de loi**. Ils traduisent techniquement la doctrine et donnent une présomption de conformité.

### 6.1 Référentiel LNE « Certification standards for cash register systems » v1.8

- **Version :** révision 1.8 du 14/10/2025, approuvée par le LNE le 19/11/2025. Réf. éditeur BYCYB/CERTIFICATION/NK. Opéré par **BYCYB**, filiale du LNE (l'URL lne.fr redirige vers bycyb.com).
- **Source consultée :** PDF anglais https://www.lne.fr/sites/default/files/bloc-telecharger/referentiel-certification-systemes-caisse-EN.pdf
- **Version française :** la v1.7 est disponible sur un site tiers. La v1.8 en français n'a pas été consultée **[à vérifier]**.

| Exig. | Intitulé | Points clés (paraphrase fidèle) |
|---|---|---|
| 1 et 2 | Documentation réglementaire et complémentaire | Conception, exploitation, maintenance et utilisation documentées. Paramètres impactant la conformité identifiés. |
| 3 | Données à enregistrer | Liste du BOI §50, plus un **identifiant unique de l'établissement** (SIRET ou adresse complète), la date de règlement si différente, et les données de traçabilité et d'intégrité. Données élémentaires stockées telles quelles (pas seulement recalculables). Le libellé est obligatoire (un code article ne suffit pas). Données « enregistrées » = stockées en mémoire non volatile. |
| 4 | Corrections | Écritures « plus » et « moins » uniquement. |
| 5 | Mode école ou test | Données sécurisées comme des données réelles, identifiées. Identifiant du responsable enregistré. Justificatifs marqués « dummy/simulation » en fond. Mode visible à l'écran. Absence de mode déclarée en documentation. |
| 6 | Clôtures | Journalière, mensuelle et annuelle (exercice). Aucune transaction, modification ou annulation dans une période clôturée. Utilisateur informé si les clôtures sont manuelles. |
| 7 | Cumuls | Total de période et total perpétuel enregistrés et sécurisés à chaque clôture. Pas de remise à zéro lors d'une mise à jour. Remise à zéro et archivage lors d'un changement de système. Cumuls séparés par assujetti si le système est mutualisé. |
| 8 | Inaltérabilité | Mécanisme qui détecte et démontre toute modification ou suppression. Gestion des clés documentée (génération, validité, périmètre, renouvellement, révocation). Exemples acceptés : chaîne de signatures **RSA-SSA-PSS** ou **ECDSA** (ed25519, P-256, Brainpool, ed448 ; RSA ≥ 1024 bits, 2048 recommandé ; courbes d'ordre ≥ 256 bits), ou chaîne d'empreintes à clé **HMAC-SHA-256 / HMAC-SHA3**. Refusés : SHA-1, MD5, CRC. Chaque signature inclut des éléments de la transaction précédente et un compteur. La clé ne doit pas être connue de l'utilisateur. Si l'utilisateur est administrateur du poste, la restauration à un état antérieur doit être détectée ou impossible. Référence aux guides ANSSI. |
| 9 | Sécurisation des justificatifs | Distinguer les justificatifs émis avant et après paiement. Réimpression marquée « duplicata ». Traçabilité sécurisée des impressions, réimpressions et envois électroniques. Mention « Système de caisse certifié LNE » en fin de ticket. Mode hors ligne signalé. Signature de la transaction sur le ticket recommandée. |
| 10 | Archivage | Fonction d'export des données de caisse en **format ouvert** (au sens de la loi n° 2004-575 art. 4). L'archive n'est pas une sauvegarde. |
| 11 | Périodicité d'archivage | Une archive couvre **au plus un an ou un exercice**. L'utilisateur peut générer à tout moment les archives de toute période passée de moins de 7 ans. |
| 12 | Intégrité des archives | Mécanisme indépendant du support, vérifiable même après l'arrêt du système. Détection des données corrompues dans la période archivée. |
| 13 et 14 | Purge et purge partielle | Archive complète avant purge. Les cumuls et les données de traçabilité ne sont jamais purgés. |
| 15 | Traçabilité des opérations | Archivage, purge et **restauration** tracés de façon sécurisée (journal d'événements de même niveau de sécurité que l'exigence 8). |
| 16 et 17 | Conservation | Données, traçabilité et preuves conservées 6 ans (L. 102 B). Les cumuls et la traçabilité restent dans le système. Les archives restent intègres et disponibles. **Non encore aligné sur les 10 ans.** |
| 18 | Système centralisateur | Transfert fiable et complet des données des postes vers le central, avec traçabilité. |
| 19 | Accès de l'administration | Accès à toutes les données. **Outil automatisé de vérification d'intégrité** fourni par l'éditeur. Manuel en français pour l'administration, compréhensible par un non-informaticien. |
| 20 | Périmètre fiscal | L'éditeur liste exhaustivement les fichiers source, bibliothèques, pilotes et modules du périmètre fiscal. |
| 21 | Versions majeure et mineure | Numéros indissociables du système, visibles dans l'interface. Toute modification du périmètre fiscal incrémente la version majeure. **Empreinte de chaque version majeure** générée et fournie. |

**JET (journal des événements techniques) :** le référentiel LNE v1.8 ne parle pas d'un « JET » sous ce nom dans les extraits consultés. Il exige un journal d'événements sécurisé pour les impressions et réimpressions (exig. 9) et pour l'archivage, la purge et la restauration (exig. 15). Le « JET » est une notion du référentiel NF525 selon des sources secondaires **[à vérifier]**.

### 6.2 Référentiel NF525 (Infocert / AFNOR Certification)

- Marque « NF525 – Logiciels de caisse » (aussi « NF525 Gestion d'encaissement »). Référentiel élaboré par INFOCERT avec AFNOR Certification. Il couvre les 4 conditions ISCA et des règles comptables, fiscales et commerciales (https://infocert.org/nf525/).
- Exigences publiques (infocert.org/nf525) : inaltérabilité (contrôle et traçage des accès et modifications) ; sécurisation (condensat, signature électronique ou alternative équivalente) ; conservation (clôtures périodiques, cumuls sécurisés, conservation des données de vente et de paiement) ; archivage (archive fiscale sécurisée en format ouvert, traçabilité de sa production, disponibilité après purge).
- Processus : audit d'environ 2 jours ; préparation d'un à plusieurs mois ; « attestation d'avancement » possible ; surveillance annuelle.
- **[à vérifier]** Numéro et date de la version en vigueur. Le référentiel est remis après inscription et n'est pas publié en ligne.
- **[à vérifier]** Exigences détaillées : JET (journal des événements techniques : démarrages, clôtures, maintenances, avec motif ; ajout seul), duplicata avec motif, format des tickets. Ces éléments viennent de sources secondaires d'éditeurs, pas du référentiel lui-même.

---

## 7. Traduction en exigences techniques (TECH-*)

Cette section est une **interprétation d'ingénierie** des exigences LEG-*. Les choix proposés sont compatibles avec le référentiel LNE v1.8 ; ce ne sont pas des obligations légales littérales. Architecture visée : serveur de stockage Rust, clients de saisie (postes de caisse) et modules Web.

| ID | Exigence technique | Couvre | Conception (renvoi, révision du 2026-12-18) |
|---|---|---|---|
| TECH-STO-01 | Journal **append-only** pour les transactions, corrections, clôtures, événements et archives. Aucune opération UPDATE ou DELETE exposée par l'API ou le schéma sur les données fiscales. | LEG-INALT-01/03, LEG-SECU-01 | [inalterabilite-jet.md](../conception/inalterabilite-jet.md) § 2 (périmètre : toutes les tables fiscales, référentiel versionné), § 3 (défense en profondeur), § 4.7 ; [modele-stockage.md](../conception/modele-stockage.md) § 3 |
| TECH-STO-02 | Correction = nouveau ticket de nature `ANNULATION` (inverse exact) ou `RETOUR` (partiel ; un avoir est un retour réglé par un bon `AVOIR_EMIS`), qualifié par `type_correction`, qui référence l'original (identifiant et empreinte), avec montants négatifs, motif et droits. | LEG-INALT-02 | [inalterabilite-jet.md](../conception/inalterabilite-jet.md) § 4.2-4.3 (typologie des corrections, `type_correction`, règles) ; [clotures-grands-totaux.md](../conception/clotures-grands-totaux.md) § 3.2 (effet sur les totaux) |
| TECH-STO-03 | Chaînage cryptographique par flux (par poste ou par établissement) : chaque enregistrement porte un compteur monotone, le hash ou la signature du précédent et sa propre signature. Le référentiel LNE cite ECDSA P-256 / Ed25519 / HMAC-SHA-256 comme minimum ; **le projet applique un niveau supérieur** : SHA-512 + double signature ML-DSA-87 et ECDSA P-384 (voir docs/adr/0001-cryptographie-post-quantique.md). La clé est hors de portée de l'utilisateur (HSM, TPM ou KMS serveur). | LEG-INALT-04, LEG-SECU-03 ; LNE exig. 8 | [ADR 0001](../adr/0001-cryptographie-post-quantique.md) ; [modele-stockage.md](../conception/modele-stockage.md) § 4 ; [inalterabilite-jet.md](../conception/inalterabilite-jet.md) § 5, § 6.6 |
| TECH-STO-04 | Ancrage externe périodique (au minimum à chaque clôture) du dernier hash dans un stockage que l'exploitant ne contrôle pas (serveur éditeur, horodatage RFC 3161) pour détecter un retour arrière (rollback) de la base. | LNE exig. 8 (restauration à un état antérieur) ; BOI §100 | [modele-stockage.md](../conception/modele-stockage.md) § 4.4 (ancrage quotidien RFC 3161) ; [clotures-grands-totaux.md](../conception/clotures-grands-totaux.md) § 9 ; [inalterabilite-jet.md](../conception/inalterabilite-jet.md) § 5.9 (`ANCRAGE_ECHEC`, recul) |
| TECH-STO-05 | Données élémentaires stockées (libellé, quantité, PU, HT ligne, taux, TTC), pas seulement des valeurs calculées. Montants en entiers (centimes), jamais en flottants. | LEG-DATA-01 ; LNE exig. 3 | [modele-stockage.md](../conception/modele-stockage.md) § 3.4 ; [inalterabilite-jet.md](../conception/inalterabilite-jet.md) § 4.8 |
| TECH-STO-06 | Persistance durable avant émission du justificatif (fsync ou commit synchrone). Mode hors ligne du poste : journal local chaîné, puis synchronisation vers le serveur avec preuve de complétude (séquence sans trou). | LEG-DATA-03 ; LNE exig. 3 et 18 | [inalterabilite-jet.md](../conception/inalterabilite-jet.md) § 5.4-5.7 (allocation dans la transaction, impression après commit) ; [modele-stockage.md](../conception/modele-stockage.md) § 7 |
| TECH-CLOT-01 | Clôtures J, M, A (exercice paramétrable) : enregistrement signé contenant les totaux par taux de TVA, le grand total de la période et le total perpétuel. Verrouillage de la période. | LEG-CLOT-01 à 05 | [clotures-grands-totaux.md](../conception/clotures-grands-totaux.md) § 4-9 (hiérarchie J/M/A, canon `CLOTURE`, invariants INV-CLO-*) ; double signature selon [ADR 0001](../adr/0001-cryptographie-post-quantique.md) |
| TECH-CLOT-02 | Le total perpétuel persiste à travers les migrations de schéma et de version. Il n'est réinitialisé que lors d'un changement de système, avec archivage des compteurs. | LEG-CLOT-03 | [clotures-grands-totaux.md](../conception/clotures-grands-totaux.md) § 4.6, § 7 (INV-CLO-04/05), § 11 |
| TECH-ECOLE-01 | Mode école ou test : même chaîne de sécurité, drapeau « fictif » signé, opérateur enregistré, filigrane « SIMULATION » sur les justificatifs, bandeau à l'écran, exclusion des totaux réels. Aucune base « test » non sécurisée en production. | LEG-SECU-04 | [clotures-grands-totaux.md](../conception/clotures-grands-totaux.md) § 12 ; [inalterabilite-jet.md](../conception/inalterabilite-jet.md) § 5.11 ; [archivage.md](../conception/archivage.md) § 4.3 (décisions ouvertes D-CLO-09, D-CLO-10) |
| TECH-ARCH-01 | Archive fiscale d'une période au plus égale à un an ou un exercice : format ouvert (CSV/JSON/XML documentés), manifeste signé, chaîne de hash, horodatage qualifié, notice en français, outil de vérification autonome (CLI open source). | LEG-ARCH-01 à 04 ; LNE exig. 10 à 12, 19 | [archivage.md](../conception/archivage.md) § 4-10, § 14 (JSONL + CSV + schémas, ZIP déterministe, SHA-512, double signature ML-DSA-87 + ECDSA P-384, RFC 3161 puis RFC 4998) ; [ADR 0001](../adr/0001-cryptographie-post-quantique.md) |
| TECH-ARCH-02 | Purge : uniquement après une archive vérifiée et déposée sur un stockage externe ou WORM (par ex. stockage objet avec verrou de rétention en mode conformité). Cumuls et traçabilité jamais purgés. Purge journalisée. | LEG-ARCH-05 à 07 | [archivage.md](../conception/archivage.md) § 12, § 13, § 15 |
| TECH-ARCH-03 | Module de restitution au format « normes établies par l'administration » (à spécifier dès publication), conçu comme un exporteur interchangeable. Prévoir aussi le FEC (L. 47 A) si une fonction comptable existe. | LEG-ARCH-08 ; BOI §70 | [archivage.md](../conception/archivage.md) § 3, § 5.5, § 16.3 |
| TECH-CONS-01 | Rétention minimale de **10 ans** (archives et preuves), plus une marge (fin d'exercice + 10 ans + 1 an sur la rétention WORM). Politique de rétention paramétrable à la hausse, jamais à la baisse. | LEG-CONS-01/02 | [archivage.md](../conception/archivage.md) § 12.3 ; [clotures-grands-totaux.md](../conception/clotures-grands-totaux.md) § 11 |
| TECH-CONS-02 | Pérennité : formats ouverts, algorithmes standard, clés publiques de vérification archivées avec l'archive, rotation des clés documentée (génération, validité, révocation). | LEG-ARCH-04 ; LNE exig. 8 et 12 | [archivage.md](../conception/archivage.md) § 6.2 (`pki/`, `politiques/`), § 10, § 16 ; [ADR 0001](../adr/0001-cryptographie-post-quantique.md) (crypto-agilité) |
| TECH-JET-01 | Journal des événements techniques chaîné : démarrage et arrêt, mise à jour, changement de paramètre fiscal, restauration, purge, archivage, réimpression (duplicata), échec d'impression ou d'envoi, bascule hors ligne et retour en ligne, entrée et sortie du mode école. La liste normative est le catalogue fermé et versionné (`code_v`) de la conception de l'inaltérabilité, qui couvre et étend cette liste (connexions, contre-passations, clôtures, intégrité, synchronisation, clés). | LEG-ARCH-05 ; LNE exig. 9 et 15 ; NF525 **[à vérifier]** | [inalterabilite-jet.md](../conception/inalterabilite-jet.md) § 6 (catalogue normatif § 6.4) ; [clotures-grands-totaux.md](../conception/clotures-grands-totaux.md) § 13 ; [archivage.md](../conception/archivage.md) § 11.3 |
| TECH-ACCES-01 | Accès de l'administration : compte en lecture seule, export intégral, vérificateur d'intégrité automatisé, manuel en français pour non-informaticien. | LEG-DATA-04 ; LNE exig. 19 | [inalterabilite-jet.md](../conception/inalterabilite-jet.md) § 6.8-6.9 ; [archivage.md](../conception/archivage.md) § 14 |
| TECH-VERS-01 | Périmètre fiscal isolé (par ex. crates Rust dédiées) avec une liste exhaustive des fichiers. Versionnage majeur et mineur : toute modification du périmètre incrémente la version majeure. Empreinte (hash) de build reproductible publiée par version majeure. Version visible dans l'interface. | LEG-VERS-01 à 03 ; LNE exig. 20 et 21 | [inalterabilite-jet.md](../conception/inalterabilite-jet.md) § 6.4.1 (`VERSION_LOGICIEL`, `MISE_A_JOUR`), INV-INALT-14 ; liste du périmètre et empreinte : [perimetre-fiscal.md](../certification/perimetre-fiscal.md), [CHANGELOG-FISCAL.md](../../CHANGELOG-FISCAL.md) |
| TECH-VERS-02 | Paramètres impactant la conformité figés en production (non modifiables sans réinitialisation tracée). | LNE exig. 3 ; BOI §315 | [inalterabilite-jet.md](../conception/inalterabilite-jet.md) § 2.3 (référentiel versionné, `PARAM_FISCAL_MODIFIE`) |
| TECH-TICKET-01 | Justificatif : n°, date et heure, mentions, « DUPLICATA » sur réimpression, « SIMULATION » en mode école, signature ou QR de la transaction (recommandé), mention de certification. Ticket dématérialisé optionnel (pas d'impression systématique). | LEG-TICKET-01 à 04 | [inalterabilite-jet.md](../conception/inalterabilite-jet.md) § 4.6, § 8 (duplicata) ; [clotures-grands-totaux.md](../conception/clotures-grands-totaux.md) § 10, § 12.2 |
| TECH-MULTI-01 | Multi-tenant (SaaS) : chaînes, cumuls, clés et archives séparés par assujetti et par établissement. | LNE exig. 7 ; BOI §190 | [modele-stockage.md](../conception/modele-stockage.md) ; [inalterabilite-jet.md](../conception/inalterabilite-jet.md) § 5.10 |
| TECH-EINV-01 | Export des agrégats journaliers B2C par taux de TVA et des données d'encaissement vers une plateforme agréée (connecteur). Les factures B2B depuis la caisse passent par le circuit e-invoicing. | LEG-EINV-02/03 | [modele-stockage.md](../conception/modele-stockage.md) (types `EREPORTING_LOT`, `EINV_TRANSMISSION`) |
| TECH-EINV-02 | **Facture distincte du ticket** : enregistrement `FACTURE` de la chaîne serveur, série chronologique continue propre (`num_doc` du type `FACTURE`, n° `SRV-<etab>-<num_doc>`), chaîné et doublement signé, référençant le ou les tickets **par leur empreinte** sans les modifier ; aucun effet sur les totaux de clôture ni sur le CA ; un ticket n'est facturé qu'une fois tant qu'aucun avoir n'annule sa facture ; correction **uniquement** par facture d'avoir (`FACTURE` de nature `AVOIR`, numéro et date de l'originale, miroir JET `CONTRE_PASSATION`). Ajoutée le 2026-12-21. | LEG-EINV-05/06, LEG-INALT-01/02 | `crates/tilo-facturation`, `crates/tilo-store-pg` (migration 0007) ; [modele-stockage.md](../conception/modele-stockage.md) § 3.4.3 |
| TECH-EINV-03 | **Facture électronique EN 16931** générée **exclusivement depuis le canon scellé** de la facture : XML **CII** profil EN 16931 (Factur-X), cadre de facturation BT-23 `B7` / `S7` (TVA déjà collectée en caisse, LEG-EINV-10), catégorie d'opération, SIREN des deux parties (schéma `0002`), mentions B2B (pénalités, indemnité forfaitaire) ; PDF lisible portant le XML en pièce jointe. Écart : PDF non PDF/A-3 tant qu'aucune police embarquée ni profil ICC n'est livré (décision D-FAC-03). Ajoutée le 2026-12-21. | LEG-EINV-04/05/10 | `crates/tilo-facturation` (modules `cii`, `pdf`) |
| TECH-EINV-04 | **Préparation de l'e-reporting B2C** à partir des **Z journaliers chaînés** (autorité des montants par jour et par taux) et des **tickets scellés** qu'ils couvrent (répartition biens / services / hors champ, données de paiement des services) : rapprochement exact jour par jour et taux par taux, sinon refus ; jours non clos exclus et signalés ; aucun recalcul depuis le catalogue (TECH-CAT-21). Lot préparé en JSON canonique avec son SHA-512 ; aucune connexion à une PA (transmission et accusés : enregistrements `EREPORTING_LOT`, à faire). Ajoutée le 2026-12-21. | LEG-EINV-02/07/08/09 ; TECH-CAT-21 | `crates/tilo-facturation` (module `ereporting`) |
| TECH-NUM-01 | Numérotation fiscale **sans séquence de base de données** (`SEQUENCE`/`SERIAL` non transactionnelles) : compteur dérivé de la tête de chaîne, alloué dans la transaction d'insertion sous verrou exclusif, contiguïté vérifiée ; aucune remise à zéro ; une source dont la tête a reculé n'est jamais réutilisée en écriture (source successeur). Ajoutée le 2026-12-18. | LEG-INALT-01/04, LEG-SECU-01 ; LNE exig. 8 et 18 | [inalterabilite-jet.md](../conception/inalterabilite-jet.md) § 5 (décision ouverte D-INA-01, ADR 0002 proposé) |
| TECH-JET-02 | **L'échec d'écriture du JET bloque l'opération** sensible (vente, correction, tiroir, duplicata, clôture, paramètre, archivage, purge) ; pas de mode dégradé d'encaissement ; fichier d'incidents chaîné recopié au JET au retour à la normale. Ajoutée le 2026-12-18. | LEG-SECU-01, LEG-ARCH-05 ; LNE exig. 15 | [inalterabilite-jet.md](../conception/inalterabilite-jet.md) § 7 ; [modele-stockage.md](../conception/modele-stockage.md) § 6.3 |
| TECH-HORO-01 | **Pas d'écriture fiscale antérieure au dernier enregistrement de sa chaîne** : un enregistrement (ticket, règlement, session, clôture, JET…) dont l'horodatage précède celui de l'enregistrement précédent de la même source au-delà de la tolérance d'horloge de la politique de vérification est **refusé** par le poste (caisse bloquée jusqu'à ce que l'horloge dépasse de nouveau le dernier horodatage, JET `HORLOGE_ANOMALIE {reference: CHAINE, action: BLOCAGE}`), **rejeté** par le serveur à l'ingestion (quarantaine, JET `ANOMALIE_INTEGRITE`) et **signalé** par `tilo-verify` (`HORODATAGE_RECULE`). Seul un `HEURE_CORRIGEE` confirmé par un responsable peut reculer. Jamais de correction automatique des dates. Ajoutée le 2026-12-21. | LEG-DATA-01 (date et heure de chaque transaction), LEG-CLOT-05 (aucune transaction dans une période close), LEG-INALT-03 (détection prouvable des contournements) ; BOI §50 et §100 ; LNE exig. 3, 6 et 8 | [inalterabilite-jet.md](../conception/inalterabilite-jet.md) § 6.4.6 (`HORLOGE_ANOMALIE`), § 9.2 (INV-INALT-09), § 9.4 (T-12) ; [clotures-grands-totaux.md](../conception/clotures-grands-totaux.md) § 5.3 (horloge reculée) ; [modele-stockage.md](../conception/modele-stockage.md) INV-INALT-09 |
| TECH-PAI-01 | **Paiement par carte : données non sensibles et traçabilité des tentatives.** (1) Aucun enregistrement, ticket, JET, journal technique ni écran du système de caisse ne contient le **numéro de carte complet (PAN)** : quatre derniers chiffres au plus, avec la marque, l'AID et le mode de lecture ; une réponse du terminal qui contient un PAN est rejetée et n'est pas écrite ; le contrôle d'intégrité signale `PAIEMENT_INCOHERENT` sur un enregistrement qui en contiendrait un. (2) Toute demande envoyée au TPE est précédée d'une tentative `PAIEMENT_TENTATIVE` scellée (`INITIEE`) et suivie de son issue scellée ; après une coupure, le poste interroge le terminal et **ne relance jamais un débit d'issue inconnue** ; une issue `INCONNUE` impose une réconciliation tracée au JET (`RECONCILIATION_PAIEMENT`). Ajoutée le 2026-12-21 (lot O). | LEG-DATA-01 (données de paiement de chaque transaction), LEG-INALT-03 ; minimisation des données : RGPD art. 5.1 c) ; CNIL, délibération n° 2018-303 du 6 septembre 2018 (recommandation sur le traitement des données de carte de paiement : pas de conservation du numéro complet au-delà de la transaction, masquage à l'affichage) ; PCI DSS v4.0.1, exig. 3.3.1 (pas de stockage des données d'authentification sensibles après autorisation) et 3.4.1 (PAN masqué à l'affichage, six premiers et quatre derniers chiffres au plus) **[référentiel privé du secteur des cartes, non légal, consulté le 21/12/2026]** ; double débit : CMF art. L. 133-18 et L. 133-24 (remboursement d'une opération non autorisée ou mal exécutée) **[à vérifier sur Légifrance]** | [modele-stockage.md](../conception/modele-stockage.md) § 3.4.4, § 6.4 ; [etude-protocoles-tpe.md](../etudes/etude-protocoles-tpe.md) ; `tilo-fiscal` (`paiement.rs`), `crates/tilo-tpe` |

**Renvois (révision du 2026-12-18).** La colonne « Conception » renvoie aux documents de conception qui détaillent chaque exigence technique. Les choix cryptographiques (SHA-512, double signature parallèle ML-DSA-87 + ECDSA P-384, ML-KEM-1024, AES-256-GCM, crypto-agilité) relèvent de l'[ADR 0001](../adr/0001-cryptographie-post-quantique.md), qui prévaut sur toute mention antérieure de SHA-256 ou d'ECDSA P-256. Ces renvois ne modifient ni les exigences `LEG-*` ni leurs sources. Les choix encore soumis à décision (D-CLO-*, D-A*, D-INA-*) restent ouverts dans les documents cités.

### 7.1 Catalogue et prix (TECH-CAT) — exigences techniques candidates

*Ajouté le 2026-12-19* depuis [contraintes-catalogue-prix.md](../etudes/contraintes-catalogue-prix.md) § 10.2. Conception : [schema-catalogue-prix.md](../conception/schema-catalogue-prix.md) (couverture des exigences au § 13.2 ; décisions D-CAT au [registre](../decisions-ouvertes.md) § 2.4). Statut identique à celui des LEG-CAT qu'elles couvrent ; † de l'étude → **candidate (à vérifier)**.

| ID | Exigence technique | Couvre | Statut |
|---|---|---|---|
| TECH-CAT-01 | Aucun article ne porte de taux en dur : taux = résolution pure (classe fiscale, régime de consommation, territoire, règle spéciale, date métier) dans `tilo-domain`. | LEG-CAT-01 à 05 | candidate ; « date métier » à lire selon D-CAT-17 (période fiscale à la date civile locale) |
| TECH-CAT-02 | La matrice de règle de TVA est **totale** (chaque classe active × régime × territoire) ; insertion de version refusée sinon. | LEG-CAT-01, 05 | candidate |
| TECH-CAT-03 | Taux, classes, règles et mentions sont versionnés par date d'effet sans chevauchement ; les versions futures sont diffusées au poste avant leur effet et appliquées hors ligne à minuit (heure légale de l'établissement). | LEG-CAT-01, 07 | candidate |
| TECH-CAT-04 | Toute nouvelle version de taux, de classe fiscale, de règle de TVA ou de prix est un changement de paramètre inscrit au JET (`PARAM_FISCAL_MODIFIE` pour la fiscalité), avec double validation pour la fiscalité. | LEG-CAT-01 ; TECH-JET | candidate |
| TECH-CAT-05 | La classe `BOISSON_ALCOOLIQUE` est cohérente avec l'attribut `alcool` et le titre alcoométrique (contrôle à l'insertion). | LEG-CAT-05, 16 | candidate |
| TECH-CAT-06 | Toute composition ventile son prix par composant selon une méthode versionnée et citée ; une composition sans classe fiscale sur un composant est refusée. | LEG-CAT-06 | candidate |
| TECH-CAT-07 | La ligne de ticket scellée recopie : libellé, quantité, unité, prix unitaire, taux, nature de l'opération (bien/service), éco-contribution, prix de référence barré, données de pesée. | LEG-CAT-05, 12, 14, 15, 19 ; LNE exig. 3 | candidate |
| TECH-CAT-08 | Le prix catalogue B2C est stocké TTC en centimes (`i64`) ; le prix à l'unité de mesure est calculé (`rust_decimal`, arrondi centralisé), jamais saisi. | LEG-CAT-08, 09 | candidate |
| TECH-CAT-09 | Les étiquettes et prix affichés citent la version de prix ; un rapport liste les étiquettes à réimprimer à chaque nouvelle version. | LEG-CAT-08 | candidate |
| TECH-CAT-10 | Détection d'une baisse de quantité nette à GTIN constant et génération de la mention « shrinkflation » pendant 2 mois si l'établissement y est soumis. | LEG-CAT-10 | candidate |
| TECH-CAT-11 | Historique des prix effectifs interrogeable ; calcul du prix de référence 30 jours (hors listes nominatives et promotions réservées) et figement dans la règle de prix au premier démarrage d'une chaîne de réductions. | LEG-CAT-11 | candidate |
| TECH-CAT-12 | La nature `SERVICE` et le total ≥ 25 € TTC déclenchent la proposition d'une note ; la note contient les mentions LEG-CAT-12. | LEG-CAT-12 | candidate |
| TECH-CAT-13 | Libellé français obligatoire ; les traductions sont des compléments. | LEG-CAT-13 | candidate |
| TECH-CAT-14 | Ligne de pesée acceptée seulement avec pesée stable et poids net > 0 ; poids net, tare, prix au kilo, identifiant de balance et référence alibi recopiés ; alerte d'échéance de vérification périodique. | LEG-CAT-14 | candidate |
| TECH-CAT-15 | Codes-barres typés : GTIN normalisé sur 14 chiffres avec clé vérifiée ; RCN 02/20-29 jamais traités comme GTIN et décodés par une règle versionnée par établissement ; lecture des identifiants d'application GS1 (DataBar, DataMatrix, Digital Link). | LEG-CAT-09, 14 ; GS1 | candidate |
| TECH-CAT-16 | Éco-contribution versionnée par article, incluse dans le TTC, imprimée « dont éco-participation » et recopiée. | LEG-CAT-15 | candidate |
| TECH-CAT-17 | Rappel de contrôle de majorité à l'ajout d'un article `controle_age` ; refus de vente d'alcool à emporter dans les plages interdites de l'établissement ; refus d'activation d'une happy hour alcool sans règle simultanée sur les boissons sans alcool †. | LEG-CAT-16 | **candidate (à vérifier)** |
| TECH-CAT-18 | Allergènes en énumération fermée (14 codes), agrégés automatiquement dans les compositions et options, versionnés et publiés sur la carte, la borne et le site avant validation. | LEG-CAT-17 | candidate |
| TECH-CAT-19 | Origine des viandes structurée (espèce, pays de naissance, d'élevage, d'abattage) et mention générée selon la règle réglementaire. | LEG-CAT-18 | candidate |
| TECH-CAT-20 | Classe fiscale porteuse de la catégorie UNTDID 5305, du code VATEX et de la nature d'opération ; correspondance unité interne → Rec. 20 centralisée ; GTIN exporté en BT-157 (schéma 0160). | LEG-CAT-19 | candidate ; porteur de la catégorie UNTDID / VATEX à lire selon D-CAT-26 (période de taux, écart E-07) |
| TECH-CAT-21 | Les agrégats d'e-reporting sont calculés exclusivement à partir des tickets scellés (taux, base, TVA, nature recopiés), jamais du catalogue courant. | LEG-CAT-19 ; LEG-INALT | candidate |
| TECH-CAT-22 | Les listes de prix sont non nominatives ; l'affectation à un client est une donnée personnelle séparée, effaçable (pseudonymisation) sans altérer les tickets ni l'historique des prix. | RGPD ; D-MET-15 | candidate |

### 7.2 Restauration : commandes à table (TECH-RES)

*Ajouté le 2026-12-21* pour la borne de commande à table (F-RES-12, [ADR 0005](../adr/0005-borne-commande-table.md)). Interprétation d'ingénierie, sans nouvelle exigence légale : la commande passée à table **sans justificatif ni paiement** n'est pas une donnée de caisse au sens du BOI § 50 (aucun justificatif émis, aucune donnée de réception du paiement) ; elle relève des données techniques de catégorie C ([inalterabilite-jet.md](../conception/inalterabilite-jet.md) § 2.4). Dès qu'un justificatif peut être émis (addition provisoire, ticket), les données de caisse naissent **au poste** (LEG-DATA-03). Une borne dotée d'une fonction de règlement entre dans le champ (LEG-CHAMP-04, BOI § 30 et § 40) : elle devra alors être une source enrôlée (poste virtuel, F-ENC-19) ; ce paiement à table est reporté en V2.

| ID | Exigence technique | Couvre | Conception |
|---|---|---|---|
| TECH-RES-01 | La commande à table n'est **pas une vente** : elle n'émet aucun justificatif ni numéro fiscal et n'encaisse rien. Le récapitulatif affiché porte la mention « NOTE NON VALANT TICKET » ; l'addition (justificatif provisoire) et le ticket sont émis par un **poste enrôlé**, dans sa chaîne signée (ML-DSA-87 + ECDSA P-384). Une borne avec fonction de règlement est hors MVP et sera un poste virtuel enrôlé. | LEG-DATA-03, LEG-CHAMP-04 ; BOI § 30, § 40, § 50 ; LNE v1.8 exig. 3 et 9 | [ADR 0005](../adr/0005-borne-commande-table.md) ; `apps/tilo-borne` ; `tilo_api_types::commandes_table::MENTION_NON_JUSTIFICATIF` |
| TECH-RES-02 | Commandes, changements d'état et demandes de la table conservés **en ajout seul** (schéma `borne`, triggers d'interdiction de `UPDATE` / `DELETE` / `TRUNCATE`) ; l'état `ENCAISSEE` cite le ticket fiscal (source, séquence, numéro, empreinte SHA-512) ; enregistrement et révocation d'une borne inscrits au JET serveur (`PARAM_MODIFIE`, table `borne.borne`) avec l'auteur. | LEG-INALT-01/02 (par analogie), TECH-JET-01 | migration `0005_borne_table.sql` ; `tilo_store_pg::borne` |
| TECH-RES-03 | Prix, TVA et totaux de la borne calculés par **le même code Rust** que le poste (`tilo-domain`, `tilo-referentiel`, jeu publié revérifié, même canal `CAISSE` et régime `SUR_PLACE`) ; la commande est **recalculée côté serveur** (aucune valeur du navigateur reprise) ; à la reprise, le poste **rejoue** les lignes sur son propre catalogue : seul le ticket fait foi. | TECH-STO-05, TECH-CAT (résolution normative du prix) | `tilo_borne::calcul` ; `tilo_poste_noyau` (reprise) ; test `borne_table_pg` |

---

## 8. Justification : certificat ou attestation

### 8.1 Règle en vigueur au 18/12/2026

- **Deux modes alternatifs :** certificat d'un organisme accrédité **ou** attestation individuelle de l'éditeur. « Un seul de ces deux documents […] suffit » (BOI-TVA-DECLA-30-10-30-20260325 §270 ; ACTU-2026-00073). L'attestation est rétablie depuis le 21/02/2026 par la loi n° 2026-103, art. 125.
- **Modèle d'attestation :** BOI-LETTRE-000242. Version en vigueur publiée le 25/03/2026 (versions antérieures : 16/04/2025, 30/12/2020, 04/07/2018, 03/08/2016). URL : https://bofip.impots.gouv.fr/bofip/10692-PGP.html
  - Volet 1 (éditeur ou intégrateur) : le représentant légal atteste que le logiciel respecte les conditions ISCA (renvoi à l'art. 286 CGI). Il indique la numérotation des versions, le n° de licence éventuel, et les fonctions couvertes ou exclues.
  - Volet 2 (assujetti) : date d'acquisition et utilisation pour enregistrer les règlements des clients depuis une date donnée.
  - Rappel de l'art. 441-1 C. pén. Les deux volets sont présentés en contrôle. Le volet 2 doit être complété et signé.
  - Le contenu exact de la version 2026 n'a été lu qu'en résumé **[à vérifier : reproduire le modèle 2026 à partir du BOFiP]**.
- **Restrictions (§375) :** l'éditeur ne peut pas être l'assujetti bénéficiaire, sauf activité réelle d'édition de logiciels de caisse (les codes NAF/NACE ne sont qu'une présomption simple). Un **logiciel interne exige une certification**.
- **Chaînes complexes (§315) :** chaque « brique » peut être certifiée ou attestée, à condition que l'intégrateur dispose d'une certification de services délivrée par un organisme accrédité COFRAC.

### 8.2 Incertitudes au 18/12/2026 (motif de la recommandation « certification »)

1. **L. 80 O LPF** (version du 27/06/2026) ne vise que le **certificat** (§ 3.6).
2. **Art. 1770 duodecies au 01/01/2027** (ord. n° 2025-1247) : « ne pas produire le certificat » (§ 3.3).
3. **CIBS L. 216-40** : renvoi à un décret, sans mention du mode de preuve. Décret non publié.
4. **Art. 286 CGI** maintenu jusqu'aux textes réglementaires (ord. n° 2025-1247 art. 15). L'attestation pourrait donc rester admise transitoirement. Aucune doctrine 2027 n'a été publiée.

Pour un **logiciel édité par le projet et vendu à des tiers**, l'attestation reste possible en droit actuel. La certification LNE (BYCYB) ou NF525 donne le niveau de preuve le plus robuste face à ces incertitudes. Pour un **usage interne** (assujetti qui développe son propre logiciel), la certification est obligatoire (§375).

---

## 9. Contrôle et sanctions

| Situation | Conséquence | Source |
|---|---|---|
| Intervention L. 80 O | Inopinée, 8 h à 20 h ou heures d'activité, avis d'intervention, PV. Contrôle limité aux constatations matérielles (pas d'examen de la comptabilité). Procédure renouvelable. Applicable en métropole et dans les DOM, sauf Guyane et Mayotte. | LPF L. 80 O ; BOI-CF-COM-20-60 §20 à §100 |
| Justificatif absent au PV | 30 jours (délai franc) pour observations et production. Pas d'amende si le justificatif est produit. | L. 80 O III ; BOI-CF-COM-20-60 §180 |
| Défaut persistant | 7 500 € par logiciel ou système, puis 60 jours francs de mise en conformité, puis nouvelle amende possible. | CGI 1770 duodecies ; BOI-CF-INF-20-10-20 §570, §580 ; BOI-CF-COM-20-60 §190 |
| Refus d'intervention | PV et amende de 7 500 €. | L. 80 O III ; BOI-CF-INF-20-10-20 §560 |
| Terminal de paiement non présenté | 7 500 € par appareil. | CGI 1770 quaterdecies |
| Faux document | 3 ans et 45 000 €. | C. pén. 441-1 ; BOI §400 |
| Logiciel frauduleux | Utilisateur : droits et 80 %. Éditeur : 15 % du CA et solidarité. Poursuites pénales possibles. | CGI 1729 c, 1770 undecies ; BOI-CF-COM-20-60 §140, §150 |
| Vérification de comptabilité | Contrôle de la sécurisation effective, indépendamment de L. 80 O. Risque de rejet de comptabilité et de reconstitution du CA. | BOI-CF-COM-20-60 §10 (remarque) |

**Jurisprudence citée par une source secondaire (non vérifiée)** : CAA Toulouse, 10/12/2026, n° 24TL02035 (amende maintenue pour une balance reliée au logiciel de caisse) ; CAA Marseille, 03/12/2026, n° 25MA03215 (décharge de l'amende faute de PV L. 80 O). Source : kohenavocats.com, article déclaré généré par IA. **[à vérifier sur Légifrance / ArianeWeb avant toute utilisation]**

---

## 10. Obligations connexes : tickets, facturation électronique, e-reporting

### 10.1 Tickets et notes

- **Fin de l'impression systématique** (loi AGEC n° 2020-105, C. env. L. 541-15-10 IV), applicable depuis le 01/08/2023. Le ticket est remis à la demande du client. Le commerçant affiche cette faculté et ne peut pas refuser l'impression demandée. La dématérialisation ne peut pas être imposée au client (CNIL). Exceptions maintenues selon la DGCCRF : produits sous garantie, prestations de services de plus de 25 €, notes d'hôtel et de restaurant. Sources : economie.gouv.fr (DGCCRF), cnil.fr. **[textes réglementaires à vérifier]**
- **Note de prestation de services** : obligatoire à partir de 25 € TTC, et à la demande en dessous (arrêté n° 83-50/A du 3 octobre 1983, art. 1). **[liste des mentions obligatoires à vérifier sur Légifrance]**
- **Exigences du référentiel LNE v1.8** (exig. 9) : mention « duplicata », traçabilité des impressions, mention « Système de caisse certifié LNE ».

### 10.2 Facturation électronique et e-reporting (résumé)

- La généralisation est « effective depuis le 1er septembre 2026 » (impots.gouv.fr, page « Je passe à la facturation électronique », mise à jour le 01/09/2026).
- Calendrier (BOI-TVA-DECLA-20-30-50 § 10, 30/09/2026) : réception obligatoire pour tous au 01/09/2026 ; émission et e-reporting au 01/09/2026 pour les GE, ETI et assujettis uniques, et au **01/09/2027** pour les PME et micro-entreprises (y compris en franchise en base).
- Les factures B2B passent par une **plateforme agréée** (PA, ex-PDP ; CGI art. 289 bis réécrit par la loi n° 2026-103, art. 123), aux formats du socle (CII, UBL, Factur-X ; profils EN 16931 et EXTENDED-CTC-FR) : LEG-EINV-04.
- E-reporting B2C : données de transaction agrégées par jour, par catégorie (biens, services, hors France, marge) et par taux (base HT et TVA), sans identité client (LEG-EINV-07) ; données de paiement des prestations de services agrégées par jour d'encaissement et par taux (LEG-EINV-08) ; fréquence selon le régime de TVA (LEG-EINV-09).
- Pour la caisse : préparation des agrégats depuis les Z chaînés (TECH-EINV-04) ; facture sur demande distincte du ticket (TECH-EINV-02), émise au cadre « TVA déjà collectée » quand la vente figure déjà dans l'e-reporting (LEG-EINV-10, TECH-EINV-03).

## 11. Points ouverts, risques et veille

| # | Point ouvert | Impact | Action de veille |
|---|---|---|---|
| 1 | Décret d'application de CIBS L. 216-40 (caractéristiques et mode de preuve) non publié | Statut de l'attestation éditeur après 2027 | Légifrance : décrets CIBS (articles R./D. 216-*) |
| 2 | L. 80 O (27/06/2026) et 1770 duodecies (2027) ne visent que le certificat | Risque de non-reconnaissance de l'attestation | BOFiP : mise à jour de BOI-CF-COM-20-60 après le 27/06/2026 |
| 3 | « Normes établies par l'administration » pour la restitution des archives | Format d'export à implémenter | BOFiP, arrêtés, impots.gouv.fr |
| 4 | L. 102 B à 10 ans (documents dont le délai expire après le 01/01/2027) | Rétention à dimensionner | Mise à jour du BOFiP §155 et §250 et du référentiel LNE (exig. 11, 16, 17) |
| 5 | Numérotation CIBS (L. 216-48 en 2025, L. 216-40 en 2027) et sort de « restitution » | Références à citer dans la documentation et les certificats | Légifrance, version consolidée au 01/01/2027 |
| 6 | Versions des référentiels NF525 et LNE v1.8 (FR) | Exigences d'audit (JET, tickets) | infocert.org, bycyb.com |
| 7 | Loi de finances pour 2027 (en cours au 18/12/2026) | Nouvelle modification possible | Légifrance (JO fin décembre 2026) |
| 8 | Jurisprudence de décembre 2026 (balances reliées, PV) | Périmètre des équipements | ArianeWeb, Légifrance JADE |
| 9 | Format exact du flux 10 (annexe 6 et XSD des spécifications externes v3.3) et règles de la PA retenue | Format du lot d'e-reporting (TECH-EINV-04) | impots.gouv.fr/specifications-externes-b2b ; validation avec une PA (D-FAC-05) |
| 10 | Texte consolidé de CGI 289 bis, 290, 290 A et ann. II 242 nonies A, M et P ; arrêté du 27/07/2026 ; norme XP Z12-014 (cas d'usage n° 30) | Mentions de facture, cadre « TVA déjà collectée » | Légifrance (consultation manuelle), AFNOR |

**Règle de veille :** avant tout audit, contrôler sur bofip.impots.gouv.fr la version en vigueur de BOI-TVA-DECLA-30-10-30, BOI-CF-COM-20-60, BOI-CF-INF-20-10-20 et BOI-LETTRE-000242, et sur Légifrance les articles 286 CGI, L. 216-40 CIBS, 1770 duodecies et quaterdecies CGI, L. 80 O et L. 102 B LPF. Tout changement du **périmètre fiscal** du logiciel (code, paramètres de sécurité) est une version majeure qui exige un nouveau certificat ou une nouvelle attestation (BOI §315, §340).

---

## 12. Sources

### Sources officielles consultées (texte lu)

| Source | Version / date | URL |
|---|---|---|
| BOI-TVA-DECLA-30-10-30 (en vigueur) | 25/03/2026 | https://bofip.impots.gouv.fr/bofip/10691-PGP.html/identifiant=BOI-TVA-DECLA-30-10-30-20260325 |
| BOI-TVA-DECLA-30-10-30 (antérieure) | 01/10/2025 au 25/03/2026 | https://bofip.impots.gouv.fr/bofip/10691-PGP.html/identifiant%3DBOI-TVA-DECLA-30-10-30-20251001 |
| BOI-TVA-DECLA-30-10-30 (antérieure) | 19/05/2021 | https://bofip.impots.gouv.fr/bofip/10691-PGP.html/identifiant%3DBOI-TVA-DECLA-30-10-30-20210519 (non relue) |
| ACTU-2026-00073 (rétablissement de l'attestation) | 25/03/2026 | https://bofip.impots.gouv.fr/bofip/15035-PGP.html/ACTU-2026-00073 |
| ACTU-2025-00160 (report au 31/08/2026) | 01/10/2025 | https://bofip.impots.gouv.fr/bofip/14826-PGP.html/ACTU-2025-00160 |
| BOI-CF-COM-20-60 (intervention L. 80 O) | 25/03/2026 | https://bofip.impots.gouv.fr/bofip/11316-PGP.html |
| BOI-CF-INF-20-10-20 §550 à §580 (amende 1770 duodecies) | page 2025-04-16 (version 25/03/2026 listée) | https://bofip.impots.gouv.fr/bofip/7234-PGP.html/identifiant=BOI-CF-INF-20-10-20-20250416 |
| BOI-LETTRE-000242 (modèle d'attestation) | versions 2020 et 2026 listées | https://bofip.impots.gouv.fr/bofip/10692-PGP.html/identifiant%3DBOI-LETTRE-000242-20201230 |
| Loi n° 2026-534 du 25/06/2026 (art. 36, 87) | JO n° 148 du 26/06/2026 | PDF JO : https://www.afg.asso.fr/app/uploads/2026/06/Loi-2026-534-du-25-juin-2026-lutte-contre-les-fraudes-sociales-et-fiscales.pdf ; Légifrance JORFTEXT000054309429 ; art. 87 : JORFARTI000054310065 |
| Ordonnance n° 2025-1247 du 17/12/2025 (recodification TVA) | JO du 20/12/2025 | PDF JO : https://aida.ineris.fr/sites/default/files/2026-04/ordonnance%20n%C2%B0%202025-1247%20du%2017%20d%C3%A9cembre%202025%20portant%20recodification%20de%20la%20taxe%20sur%20la%20valeur%20ajout%C3%A9e%20et%20diverses%20modifications%20du%20code%20des%20impositions%20sur%20les%20biens%20et%20services_0.pdf ; Légifrance JORFTEXT000053091516 |
| Ordonnance n° 2026-671 du 27/07/2026 (ajustements CIBS, L. 216-40) | JO n° 174 du 28/07/2026 | PDF JO : https://aida.ineris.fr/sites/default/files/2026-08/Ordonnance%20n%C2%B0%202026-671%20du%2027%20juillet%202026%20portant%20divers%20ajustements%20du%20code%20des%20impositions%20sur%20les%20biens%20et%20services.pdf ; Légifrance JORFTEXT000054497160 |
| Référentiel LNE systèmes de caisse v1.8 (EN) | 14/10/2025, approuvé le 19/11/2025 | https://www.lne.fr/sites/default/files/bloc-telecharger/referentiel-certification-systemes-caisse-EN.pdf |
| Infocert NF525 | page consultée le 18/12/2026 | https://infocert.org/nf525/ |
| impots.gouv.fr : facturation électronique | mise à jour du 01/09/2026 | https://www.impots.gouv.fr/professionnel/je-passe-la-facturation-electronique |
| Fiche DGFiP « Données de transaction (e-reporting de transaction) à transmettre » (art. 290 CGI, 242 nonies M ann. II) | MAJ août 2026 | https://www.impots.gouv.fr/sites/default/files/media/1_metier/2_professionnel/EV/2_gestion/290_facturation_electronique/japprof_donnees-de-transactions-a-transmettre_vf.pdf |
| Fiche DGFiP « Données de paiement à transmettre » (art. 290 A CGI, 242 nonies P ann. II) | MAJ août 2026 | https://www.impots.gouv.fr/sites/default/files/media/1_metier/2_professionnel/EV/2_gestion/290_facturation_electronique/japprof_donnees-de-paiement-a-transmettre_vf.pdf |
| BOI-TVA-DECLA-20-30-50 (e-reporting de transaction, § 1 à § 40) | 30/09/2026 | https://bofip.impots.gouv.fr/bofip/13897-PGP.html/identifiant=BOI-TVA-DECLA-20-30-50-20260930 |
| Spécifications externes de la facturation électronique (page de téléchargement ; paquet non lu) | v3.3 du 18/12/2026 | https://www.impots.gouv.fr/specifications-externes-b2b |
| Directive 2011/83/UE (droits des consommateurs), art. 8 et 16, texte initial du JO | lue le 22/12/2026 | https://publications.europa.eu/resource/celex/32011L0083 |
| Règlement (UE) n° 1169/2011 (information sur les denrées), art. 9, 14 et 44 | lu le 22/12/2026 | https://publications.europa.eu/resource/celex/32011R1169 |
| Service-Public F10485 (rétractation) | vérifiée par l'administration le 01/01/2026, lue le 22/12/2026 | https://www.service-public.gouv.fr/particuliers/vosdroits/F10485 |
| Entreprendre.Service-Public F23455 (vente à distance) | vérifiée le 19/06/2026, lue le 22/12/2026 | https://entreprendre.service-public.gouv.fr/vosdroits/F23455 |
| Entreprendre.Service-Public F32192 (allergènes) | vérifiée le 23/10/2025, lue le 22/12/2026 | https://entreprendre.service-public.gouv.fr/vosdroits/F32192 |

### Sources officielles identifiées mais non lues directement (Légifrance bloqué) **[à vérifier]**

- CGI art. 286 : https://www.legifrance.gouv.fr/codes/article_lc/LEGIARTI000054337091
- Loi n° 2026-103 (LF 2026), art. 125 : https://www.legifrance.gouv.fr/jorf/article_jo/JORFARTI000053508893
- LPF art. L. 80 O : https://www.legifrance.gouv.fr/codes/article_lc/LEGIARTI000036432343
- LPF art. L. 102 B : https://www.legifrance.gouv.fr/codes/article_lc/LEGIARTI000033815239/
- CGI art. 1770 quaterdecies : LEGIARTI000054319888
- CIBS chapitre VI (version au 01/01/2027) : https://www.legifrance.gouv.fr/codes/id/LEGISCTA000054525497/2027-01-01
- C. pén. art. 441-1 : https://www.legifrance.gouv.fr/codes/section_lc/LEGITEXT000006070719/LEGISCTA000006149854/
- C. com. art. L. 123-22 ; C. consom. art. L. 433-4 ; C. env. art. L. 541-15-10 ; arrêté n° 83-50/A du 3 octobre 1983

### Sources secondaires (utilisées pour orienter, non probantes)

- winortho.com, guide CGI 286 I 3° bis (mis à jour le 12/10/2026) : https://www.winortho.com/conformite-logiciel-caisse-cgi.html
- kohenavocats.com, amende de 7 500 € et jurisprudence de décembre 2026 (article déclaré généré par IA) : https://kohenavocats.com/amende-7500-logiciel-caisse-non-certifie-contester-balance-proces-verbal/
- DGCCRF, ticket de caisse : https://www.economie.gouv.fr/dgccrf/les-fiches-pratiques/ticket-de-caisse-et-de-carte-bancaire
- CNIL, fin de l'impression systématique : https://www.cnil.fr/fr/fin-de-limpression-systematique-du-ticket-de-caisse-quelles-solutions-sont-possibles-et-quelles-sont
- Amendement AN n° I-CF602 (PLF 2026) : https://www.assemblee-nationale.fr/dyn/17/amendements/1906A/CION_FIN/CF602
- legifiscal.fr, cas d'usage n° 30 « TVA déjà collectée » (renvoi à XP Z12-014 v1.4, annexe A, § 3.2.29) : https://www.legifiscal.fr/creation-entreprise/facturation-obligations/facturation-electronique-cas-usage-n30-tva-collectee-restaurant-commerces-proximite.html
- legifiscal.fr, décret du 27/07/2026 : https://www.legifiscal.fr/actualites-fiscales/4580-facturation-electronique-decret-27-juillet-2026.html
- erp-conseil.fr, fréquences de l'e-reporting selon le BOFiP du 30/09/2026 : https://erp-conseil.fr/actualites/e-reporting-bofip-30-septembre-2026-frequences-transmission
- cabinetdigital.fr, exemple commenté de flux 10 (codes TLB1 / TPS1 / TNT1 / TMA1, TT-81) : https://www.cabinetdigital.fr/facture-electronique/exemple-e-reporting-flux-10/

---

## Historique des révisions

| Date | Révision | Contenu |
|---|---|---|
| 18/12/2026 | 1.0 | Version initiale (état du droit au 18/12/2026) |
| 18/12/2026 | 1.1 | § 7 : renvois vers les documents de conception et l'ADR 0001 ; nouvelles exigences techniques (détail ci-dessous). Aucune citation légale ni source modifiée |
| 21/12/2026 | 1.3 | § 7.2 : exigences techniques TECH-RES-01 à 03 (borne de commande à table, ADR 0005). Aucune exigence LEG-* ni source modifiée |
| 21/12/2026 | 1.4 | § 7 : exigence technique TECH-HORO-01 (pas d'écriture antérieure au dernier enregistrement de la chaîne : refus au poste, rejet à l'ingestion, anomalie de `tilo-verify`), déduite de LEG-DATA-01, LEG-CLOT-05 et LEG-INALT-03 et des exig. 3, 6 et 8 du référentiel LNE déjà citées. Aucune exigence LEG-* ni source modifiée |
| 21/12/2026 | 1.5 | § 7 : exigence technique TECH-PAI-01 (paiement par carte : jamais de numéro de carte complet, tentatives scellées avant l'envoi au TPE, reprise sans double débit), déduite de LEG-DATA-01 et LEG-INALT-03 ; sources : RGPD art. 5.1 c), CNIL délibération n° 2018-303, PCI DSS v4.0.1 (référentiel privé), CMF L. 133-18 et L. 133-24 [à vérifier]. Aucune exigence LEG-* ni source existante modifiée |
| 21/12/2026 | 1.6 | § 5.10 révisé (état du droit au 21/12/2026) : LEG-EINV-01 à 03 sourcés sur BOI-TVA-DECLA-20-30-50 et les fiches DGFiP (MAJ août 2026) ; nouvelles exigences LEG-EINV-04 à 10 (émission par PA et formats du socle, mentions de facture, avoir, e-reporting de transaction et de paiement, fréquences, « TVA déjà collectée ») ; § 2 : chronologie complétée (LF 2026 art. 123, décret n° 2026-677, BOFiP du 30/09/2026, spécifications externes v3.3) ; § 7 : TECH-EINV-02 à 04 ; § 10.2 et § 11 (points 9 et 10) mis à jour ; § 12 : sources ajoutées |
| 22/12/2026 | 1.7 | § 5.1 : LEG-CHAMP-09 (caisse en ligne et tempérament des sites, BOI § 30, § 35 et § 37 relus) ; nouveau § 5.12 : LEG-WEB-01 à 04 (vente à distance) ; § 12 : cinq sources ajoutées. Aucune exigence existante modifiée |
| 19/12/2026 | 1.2 | § 5.11 : exigences candidates LEG-CAT-01 à 19 ; § 7.1 : exigences techniques candidates TECH-CAT-01 à 22 (reprises de l'étude contraintes-catalogue-prix § 10, sources de son § 12 ; marquées « candidate (à vérifier) » quand l'étude les marque †). Aucune exigence existante modifiée |

### Révision 1.1 du 2026-12-18 — reports intégrés

| Report | Origine | Section modifiée |
|---|---|---|
| § 11.4 (TECH-JET-01 → catalogue normatif) | inalterabilite-jet.md | § 7, TECH-JET-01 (texte complété, renvoi) |
| § 11.4 (TECH-STO-02 → typologie) ; I-18 / I-INA-17 (`RETOUR` et non « avoir ») | inalterabilite-jet.md ; clotures-grands-totaux.md § 16 | § 7, TECH-STO-02 (natures `ANNULATION` / `RETOUR`, `type_correction`) |
| § 11.4 (TECH-NUM-01) | inalterabilite-jet.md | § 7, nouvelle ligne TECH-NUM-01 |
| § 11.4 (TECH-JET-02) | inalterabilite-jet.md | § 7, nouvelle ligne TECH-JET-02 |
| § 12.3 (rétention fin d'exercice + 10 + 1 ans) | archivage.md | § 7, TECH-CONS-01 |
| Renvois TECH-STO-*, TECH-CLOT-*, TECH-ARCH-*, TECH-CONS-*, TECH-ECOLE-01, TECH-ACCES-01, TECH-VERS-*, TECH-TICKET-01 | clotures-grands-totaux.md, archivage.md, inalterabilite-jet.md, ADR 0001 | § 7, colonne « Conception » et paragraphe « Renvois » |

**Conflit résolu** : la mention « annulation ou avoir » de TECH-STO-02 est alignée sur la typologie des conceptions (l'avoir est un `RETOUR` réglé par `AVOIR_EMIS`). Les exigences LEG-*, les citations du BOFiP, des textes et des référentiels ne sont pas modifiées.
