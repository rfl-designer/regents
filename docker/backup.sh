#!/bin/sh
# regents-backup <tipo>: grava banco, anexos e APP_KEY em $BACKUPS_PATH/<tipo>-<data> e mostra o nome.
# As chaves VAPID moram no banco, cifradas com a APP_KEY. Só os backups `daily` expiram: ficam os últimos 7.
set -eu
umask 077

kind=${1:?uso: regents-backup <tipo>}
cd "$BACKUPS_PATH"
name="$kind-$(date -u +%Y%m%dT%H%M%SZ)"
partial=".$name.partial"
trap 'rm -rf "$partial"' EXIT
mkdir "$partial"

pg_dump --format=custom --no-owner --file="$partial/database.dump"
# O tar sai com 1 quando um anexo some durante a leitura; o app continua no ar, e isso é normal.
tar -czf "$partial/attachments.tar.gz" -C "$ATTACHMENTS_PATH" . || [ $? -eq 1 ]
printf '%s\n' "$APP_KEY" >"$partial/app_key"
mv "$partial" "$name"

if [ "$kind" = daily ]; then
    find . -maxdepth 1 -name 'daily-*' | sort -r | tail -n +8 | while read -r old; do rm -rf "$old"; done
fi
echo "$name"
