#!/bin/sh
# regents-restore <nome>: troca o banco e os anexos pelos do backup. O banco volta inteiro ou fica como estava.
set -eu
umask 077

backup="$BACKUPS_PATH/${1:?uso: regents-restore <nome>}"
tar -tzf "$backup/attachments.tar.gz" >/dev/null
sql=$(mktemp)
trap 'rm -f "$sql"' EXIT

echo 'SET client_min_messages = warning; DROP SCHEMA public CASCADE; CREATE SCHEMA public;' >"$sql"
pg_restore --no-owner --file=- "$backup/database.dump" >>"$sql"
psql --no-psqlrc --quiet --single-transaction --set=ON_ERROR_STOP=1 --output=/dev/null --file="$sql"

find "$ATTACHMENTS_PATH" -mindepth 1 -delete
tar -xzf "$backup/attachments.tar.gz" -C "$ATTACHMENTS_PATH"
