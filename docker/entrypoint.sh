#!/bin/sh
# Lê os segredos como root, porque no host eles são 0600, e larga o privilégio antes do comando.
set -eu

APP_KEY=$(cat /run/secrets/app_key)
PGPASSWORD=$(cat /run/secrets/postgres_password)
DATABASE_URL="postgres://$PGUSER:$PGPASSWORD@$PGHOST/$PGDATABASE"
export APP_KEY PGPASSWORD DATABASE_URL

chown regents: "$ATTACHMENTS_PATH"
# Um backup que a pessoa copiou para o host pertence ao root até aqui.
[ ! -d "$BACKUPS_PATH" ] || chown -R regents: "$BACKUPS_PATH"

exec setpriv --reuid=regents --regid=regents --init-groups "$@"
