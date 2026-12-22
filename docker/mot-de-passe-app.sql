-- Mot de passe du rôle applicatif (service « roles » de docker-compose.yml), lu dans l'environnement.
\getenv mdp MOT_DE_PASSE_APP
ALTER ROLE caisse_app PASSWORD :'mdp';
