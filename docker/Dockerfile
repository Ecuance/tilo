# syntax=docker/dockerfile:1
# Images de conteneur de Tilo (docs/deploiement/docker.md) : une seule définition multi-étapes,
# une cible par image publiée sur ghcr.io/ecuance/<cible> par .github/workflows/docker.yml.
#
#   tilo-serveur        serveur de stockage fiscal (mTLS) + outil tilo-catalogue
#   tilo-backoffice     back-office web (Laravel Rust) + front construit par bun
#   tilo-mcp            serveur MCP d'administration (stdio ; HTTP streamable en option)
#   tilo-borne          borne de commande à table (F-RES-12) : backend axum + PWA et écran du planning construits par bun
#   tilo-site           site de vente en ligne (F-WEB-01, Laravel Rust) + front construit par bun
#   tilo-verify         vérificateur d'intégrité remis aux contrôleurs (Apache-2.0 OR MIT)
#   tilo-outils         outils d'exploitation : certificats mTLS (postes, sites) et archivage fiscal
#   tilo-demo-amorcage  DÉMONSTRATION UNIQUEMENT : clés et certificats jetables dans un volume
#
# Aucune clé, aucun certificat, aucun secret n'est copié dans une image : tout est monté à
# l'exécution (volumes, secrets Docker). /usr/share/tilo/VERSION identifie le binaire livré :
# <semver>+<SHA-512 du binaire>. Les chaînes du serveur portent, elles, l'empreinte du périmètre
# fiscal (D-STO-18, docs/certification/perimetre-fiscal.md § 5).
#
# Construction locale (racine du dépôt) :
#   docker buildx build -f docker/Dockerfile --target tilo-serveur -t tilo-serveur .

# --- Toolchain Rust : même version que rust-toolchain.toml (contrôlé par la CI) ---------------
FROM rust:1.100.1-trixie@sha256:a3425cc9e3be1e8aca3742fa9d3e149779c8c53f444da067f6747d5d0d6af882 AS chef
# rust-toolchain.toml demande aussi rust-analyzer, inutile ici : on force la toolchain de l'image,
# de version identique (étape « Cohérence des versions » de docker.yml).
SHELL ["/bin/bash", "-o", "pipefail", "-c"]
ENV RUSTUP_TOOLCHAIN=1.100.1 \
    CARGO_TERM_COLOR=always \
    CARGO_INCREMENTAL=0
# aws-lc-sys (aws-lc-rs, ADR 0001) : compilateur C, CMake et clang.
# hadolint ignore=DL3008
RUN apt-get update \
 && apt-get install -y --no-install-recommends cmake clang \
 && rm -rf /var/lib/apt/lists/*
RUN cargo install cargo-chef --version 0.1.78 --locked \
 && rm -rf "${CARGO_HOME}/registry"
WORKDIR /src

# --- Recette des dépendances (cargo-chef) -----------------------------------------------------
FROM chef AS planner
COPY . .
RUN cargo chef prepare --recipe-path recipe.json

# --- Compilation (release, Cargo.lock figé) ---------------------------------------------------
FROM chef AS builder
SHELL ["/bin/bash", "-o", "pipefail", "-c"]
ARG PAQUETS="-p tilo-serveur -p tilo-backoffice -p tilo-mcp -p tilo-borne -p tilo-site -p tilo-verify -p tilo-enrolement -p tilo-archivage"
# tilo-mcp : transport HTTP et production d'archives compilés (activés à l'exécution seulement).
ARG FONCTIONNALITES="tilo-mcp/http,tilo-mcp/archivage"
COPY --from=planner /src/recipe.json recipe.json
# Couche des dépendances, réutilisée tant que Cargo.toml / Cargo.lock ne changent pas.
# hadolint ignore=SC2086
RUN cargo chef cook --release --locked --recipe-path recipe.json $PAQUETS --features "$FONCTIONNALITES"
COPY . .
# La PKI de démonstration (tilo-enrolement/pki-dev) n'entre dans aucun binaire livré : graphe des
# fonctionnalités de cette compilation contrôlé avant de compiler.
# hadolint ignore=SC2086
RUN cargo tree --locked $PAQUETS --features "$FONCTIONNALITES" -e features,no-dev -i tilo-enrolement > /tmp/fonctionnalites \
 && grep -q '^tilo-enrolement ' /tmp/fonctionnalites \
 && ! grep 'pki-dev' /tmp/fonctionnalites
# Binaires copiés dans /out avec leur version « <semver>+<SHA-512 du binaire> », puis target/ supprimé pour garder la couche légère.
# hadolint ignore=SC2086
RUN cargo build --release --locked $PAQUETS --features "$FONCTIONNALITES" --bins \
 && semver="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)" \
 && mkdir -p /out \
 && for b in tilo-serveur tilo-catalogue tilo-backoffice tilo-mcp tilo-borne tilo-site tilo-verify \
             tilo-certificat-site tilo-renouveler-certificat tilo-archivage; do \
      cp "target/release/$b" /out/ \
      && printf '%s+%s\n' "$semver" "$(sha512sum "/out/$b" | cut -d' ' -f1)" > "/out/$b.version"; \
    done \
 && rm -rf target \
 && mkdir -p /etat/var/lib/tilo/exports /etat/var/lib/tilo/demo

# --- Fronts du back-office, de la borne et du site (workspace bun, versions de bun.lock) ------
# Workspace de la racine (package.json, bun.lock unique) : manifestes d'abord (couche des
# dépendances réutilisée tant qu'ils ne changent pas), installation filtrée sur les fronts
# livrés en image, puis sources et build.
FROM oven/bun:1.4.3-debian@sha256:923bedb355f7746666659f71e724998159a5c8c54bd1cb1030e1975a0698415b AS front
WORKDIR /front
COPY package.json bun.lock bunfig.toml ./
COPY packages/outils-front/ packages/outils-front/
COPY apps/tilo-poste/ui/package.json apps/tilo-poste/ui/
COPY apps/tilo-backoffice/package.json apps/tilo-backoffice/bunfig.toml apps/tilo-backoffice/.npmrc apps/tilo-backoffice/
COPY apps/tilo-borne/ui/package.json apps/tilo-borne/ui/bunfig.toml apps/tilo-borne/ui/
COPY apps/tilo-borne/ui-cuisine/package.json apps/tilo-borne/ui-cuisine/bunfig.toml apps/tilo-borne/ui-cuisine/
COPY apps/tilo-site/package.json apps/tilo-site/bunfig.toml apps/tilo-site/.npmrc apps/tilo-site/
RUN bun install --frozen-lockfile --filter tilo-backoffice --filter tilo-borne-ui --filter tilo-borne-ui-cuisine --filter tilo-site
COPY apps/tilo-backoffice/ apps/tilo-backoffice/
COPY apps/tilo-borne/ui/ apps/tilo-borne/ui/
COPY apps/tilo-borne/ui-cuisine/ apps/tilo-borne/ui-cuisine/
COPY apps/tilo-site/ apps/tilo-site/
WORKDIR /front/apps/tilo-backoffice
RUN bun run build
WORKDIR /front/apps/tilo-borne/ui
RUN bun run build
WORKDIR /front/apps/tilo-borne/ui-cuisine
RUN bun run build
WORKDIR /front/apps/tilo-site
RUN bun run build

# --- Base d'exécution : distroless (glibc, libgcc, certificats), utilisateur non root ----------
FROM gcr.io/distroless/cc-debian13:nonroot@sha256:147226966a55b5d45e282d5c504872f2b0abcc2ef2a3a7eba44f8e175f872bdd AS execution
ARG TILO_REVISION=inconnue
LABEL org.opencontainers.image.source="https://github.com/Ecuance/tilo" \
      org.opencontainers.image.url="https://github.com/Ecuance/tilo" \
      org.opencontainers.image.documentation="https://github.com/Ecuance/tilo/blob/main/docs/deploiement/docker.md" \
      org.opencontainers.image.vendor="Ecuance" \
      org.opencontainers.image.revision="${TILO_REVISION}" \
      org.opencontainers.image.base.name="gcr.io/distroless/cc-debian13:nonroot"
USER 65532:65532

# --- tilo-serveur -----------------------------------------------------------------------------
FROM execution AS tilo-serveur
LABEL org.opencontainers.image.title="tilo-serveur" \
      org.opencontainers.image.description="Serveur de stockage fiscal Tilo (ajout seul, mTLS) et outil tilo-catalogue" \
      org.opencontainers.image.licenses="LicenseRef-Tilo-Proprietaire"
COPY --from=builder /out/tilo-serveur /out/tilo-catalogue /usr/local/bin/
COPY --from=builder /out/tilo-serveur.version /usr/share/tilo/VERSION
# Écoute sur toutes les interfaces : autorisé avec mTLS seulement (TILO_SANS_TLS est refusé
# hors boucle locale). Santé : GET /sante (mTLS, certificat de poste exigé).
ENV TILO_ECOUTE=0.0.0.0:8443
EXPOSE 8443
ENTRYPOINT ["/usr/local/bin/tilo-serveur"]

# --- tilo-backoffice --------------------------------------------------------------------------
FROM execution AS tilo-backoffice
LABEL org.opencontainers.image.title="tilo-backoffice" \
      org.opencontainers.image.description="Back-office web Tilo (Laravel Rust + Inertia + React 19 + Astryx)" \
      org.opencontainers.image.licenses="LicenseRef-Tilo-Proprietaire"
WORKDIR /app
COPY --from=builder /out/tilo-backoffice /usr/local/bin/
COPY --from=builder /out/tilo-backoffice.version /usr/share/tilo/VERSION
COPY --from=front /front/apps/tilo-backoffice/public /app/public
COPY apps/tilo-backoffice/resources/views /app/resources/views
# Copie du parent : le répertoire « exports » lui-même appartient à l'utilisateur non root.
COPY --from=builder --chown=65532:65532 /etat/var/lib/tilo /var/lib/tilo
# Laravel Rust lit .env dans le répertoire courant : en démonstration, docker-compose.yml place
# le répertoire courant dans le volume d'amorçage (APP_KEY générée, jamais dans l'image).
ENV APP_BASE_PATH=/app \
    APP_ENV=production \
    SERVER_HOST=0.0.0.0 \
    SERVER_PORT=8000 \
    LOG_CHANNEL=stderr \
    TILO_EXPORTS_REPERTOIRE=/var/lib/tilo/exports
EXPOSE 8000
# Santé : GET /up (HTTP).
ENTRYPOINT ["/usr/local/bin/tilo-backoffice"]

# --- tilo-mcp ---------------------------------------------------------------------------------
FROM execution AS tilo-mcp
LABEL org.opencontainers.image.title="tilo-mcp" \
      org.opencontainers.image.description="Serveur MCP d'administration Tilo (stdio ; HTTP streamable en option, boucle locale)" \
      org.opencontainers.image.licenses="LicenseRef-Tilo-Proprietaire"
COPY --from=builder /out/tilo-mcp /usr/local/bin/
COPY --from=builder /out/tilo-mcp.version /usr/share/tilo/VERSION
ENTRYPOINT ["/usr/local/bin/tilo-mcp"]
CMD ["stdio"]

# --- tilo-borne -------------------------------------------------------------------------------
FROM execution AS tilo-borne
LABEL org.opencontainers.image.title="tilo-borne" \
      org.opencontainers.image.description="Borne de commande à table Tilo (F-RES-12) : backend axum et PWA (aucun calcul côté navigateur)" \
      org.opencontainers.image.licenses="LicenseRef-Tilo-Proprietaire"
COPY --from=builder /out/tilo-borne /usr/local/bin/
COPY --from=builder /out/tilo-borne.version /usr/share/tilo/VERSION
COPY --from=front /front/apps/tilo-borne/ui/dist /usr/share/tilo/borne-ui
COPY --from=front /front/apps/tilo-borne/ui-cuisine/dist /usr/share/tilo/borne-ui-cuisine
# HTTPS (TLS 1.3, ML-KEM-1024, ADR 0001) : certificat et clé montés (TILO_BORNE_TLS_CERT,
# TILO_BORNE_TLS_CLE). Écoute sur toutes les interfaces du conteneur.
ENV TILO_BORNE_ECOUTE=0.0.0.0:8444 \
    TILO_BORNE_UI=/usr/share/tilo/borne-ui \
    TILO_BORNE_UI_CUISINE=/usr/share/tilo/borne-ui-cuisine
EXPOSE 8444
ENTRYPOINT ["/usr/local/bin/tilo-borne"]

# --- tilo-site --------------------------------------------------------------------------------
FROM execution AS tilo-site
LABEL org.opencontainers.image.title="tilo-site" \
      org.opencontainers.image.description="Site de vente en ligne Tilo (Laravel Rust + Inertia + React 19 + Astryx), sans base ni clé fiscale" \
      org.opencontainers.image.licenses="LicenseRef-Tilo-Proprietaire"
WORKDIR /app
COPY --from=builder /out/tilo-site /usr/local/bin/
COPY --from=builder /out/tilo-site.version /usr/share/tilo/VERSION
COPY --from=front /front/apps/tilo-site/public /app/public
COPY apps/tilo-site/resources/views /app/resources/views
COPY --from=builder --chown=65532:65532 /etat/var/lib/tilo /var/lib/tilo
# HTTP derrière un mandataire TLS ; certificat client WEB-<site> et sa clé montés à l'exécution.
# Sessions chiffrées (APP_KEY) : volume conseillé, sinon les paniers se perdent au redémarrage.
ENV APP_BASE_PATH=/app \
    APP_ENV=production \
    SERVER_HOST=0.0.0.0 \
    SERVER_PORT=8000 \
    LOG_CHANNEL=stderr \
    INERTIA_SSR=false \
    TILO_SITE_SESSIONS=/var/lib/tilo/sessions
EXPOSE 8000
# Santé : GET /up (HTTP).
ENTRYPOINT ["/usr/local/bin/tilo-site"]

# --- tilo-verify (Apache-2.0 OR MIT) ----------------------------------------------------------
FROM execution AS tilo-verify
LABEL org.opencontainers.image.title="tilo-verify" \
      org.opencontainers.image.description="Vérificateur d'intégrité autonome des exports et archives Tilo (sans réseau ni secret)" \
      org.opencontainers.image.licenses="Apache-2.0 OR MIT"
COPY --from=builder /out/tilo-verify /usr/local/bin/
COPY --from=builder /out/tilo-verify.version /usr/share/tilo/VERSION
# Textes des licences : ceux de tilo-fiscal (même double licence, ADR 0003).
COPY crates/tilo-fiscal/LICENSE-APACHE crates/tilo-fiscal/LICENSE-MIT tools/tilo-verify/README.md /usr/share/doc/tilo-verify/
WORKDIR /donnees
ENTRYPOINT ["/usr/local/bin/tilo-verify"]
CMD ["--help"]

# --- tilo-outils : outils d'exploitation --------------------------------------------------------
# Lancés à la demande sur la machine qui détient l'autorité des postes ou les clés d'archivage,
# jamais en service permanent. Aucun ENTRYPOINT : le nom de l'outil est le premier argument.
FROM execution AS tilo-outils
LABEL org.opencontainers.image.title="tilo-outils" \
      org.opencontainers.image.description="Outils d'exploitation Tilo : certificats mTLS des postes et des sites, archivage fiscal" \
      org.opencontainers.image.licenses="LicenseRef-Tilo-Proprietaire"
COPY --from=builder /out/tilo-certificat-site /out/tilo-renouveler-certificat /out/tilo-archivage /usr/local/bin/
COPY --from=builder /out/tilo-certificat-site.version /out/tilo-renouveler-certificat.version /out/tilo-archivage.version /usr/share/tilo/
WORKDIR /donnees
CMD ["/usr/local/bin/tilo-archivage", "--help"]

# --- tilo-demo-amorcage : DÉMONSTRATION UNIQUEMENT ---------------------------------------------
# Clés de signature et certificats mTLS jetables, générés au premier lancement dans un volume.
# Jamais pour des données fiscales réelles (docs/deploiement/docker.md, « Production »).
FROM debian:trixie-slim@sha256:353279db7fe205451ab3aaf24621c31ce51c344b72fc8a1e9e8003dc03833747 AS tilo-demo-amorcage
ARG TILO_REVISION=inconnue
LABEL org.opencontainers.image.title="tilo-demo-amorcage" \
      org.opencontainers.image.description="DÉMONSTRATION UNIQUEMENT : clés et certificats jetables pour docker-compose.yml (jamais en production)" \
      org.opencontainers.image.licenses="LicenseRef-Tilo-Proprietaire" \
      org.opencontainers.image.source="https://github.com/Ecuance/tilo" \
      org.opencontainers.image.vendor="Ecuance" \
      org.opencontainers.image.revision="${TILO_REVISION}"
# hadolint ignore=DL3008
RUN apt-get update \
 && apt-get install -y --no-install-recommends openssl curl ca-certificates \
 && rm -rf /var/lib/apt/lists/*
COPY --from=builder /out/tilo-backoffice /usr/local/bin/
COPY --from=builder /out/tilo-backoffice.version /usr/share/tilo/VERSION
COPY --chmod=0755 docker/amorcage-demo.sh /usr/local/bin/tilo-amorcage-demo
COPY --from=builder --chown=65532:65532 /etat/var/lib/tilo /var/lib/tilo
USER 65532:65532
WORKDIR /tmp
ENTRYPOINT ["/usr/local/bin/tilo-amorcage-demo"]
CMD ["amorcer"]
