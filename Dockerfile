# syntax=docker/dockerfile:1
# A imagem do app, do worker e do scheduler. O workflow de release põe antes em `dist/device` os binários do
# `regents-device` e o SHA256SUMS deles; a instância os serve em /device.

FROM node:24-trixie-slim AS assets
WORKDIR /src
COPY package.json package-lock.json ./
RUN npm ci
COPY vite.config.ts tsconfig.json ./
COPY resources resources
COPY public public
RUN npm run build

FROM rust:1-trixie AS server
WORKDIR /src
COPY Cargo.toml Cargo.lock build.rs ./
COPY protocol protocol
COPY device device
COPY database database
COPY src src
RUN CARGO_PROFILE_RELEASE_STRIP=true cargo build --locked --release --package laravel-rust-app

FROM debian:trixie-slim
# pg_dump e pg_restore precisam ser da mesma versão do servidor; o Debian 13 só tem a 17.
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl postgresql-common \
    && /usr/share/postgresql-common/pgdg/apt.postgresql.org.sh -y \
    && apt-get install -y --no-install-recommends postgresql-client-18 \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --home-dir /app --shell /usr/sbin/nologin regents
WORKDIR /app
COPY --from=server /src/target/release/laravel-rust-app /usr/local/bin/regents-server
COPY --chmod=755 docker/entrypoint.sh /usr/local/bin/regents-entrypoint
COPY --chmod=755 docker/backup.sh /usr/local/bin/regents-backup
COPY --chmod=755 docker/restore.sh /usr/local/bin/regents-restore
COPY --chmod=755 docker/health.sh /usr/local/bin/regents-health
COPY resources/views resources/views
COPY --from=assets /src/public public
COPY dist/device public/device
RUN mkdir -p storage/app storage/logs && chown -R regents: storage
ENTRYPOINT ["regents-entrypoint"]
CMD ["regents-server"]
