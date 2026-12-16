#!/usr/bin/env bash
# Roda o TLC no modelo do PendingSignup. Quando uma invariante quebra, mostra o trace (só as ações), tira essa
# invariante e roda de novo, até as restantes valerem. Sai com 1 se alguma quebrou.
# Uso: verify/tla/check.sh [never|always|same] [UniqueAsTaken] [RevokeRechecks]
# ReuseSecret: never | always | same. Padrão: same TRUE TRUE, o código com as correções.
# never FALSE FALSE: o código antes delas. always TRUE TRUE: a primeira versão da correção 1, em que o código da
# aba A criava a conta da aba B.
# Precisa de Java 11+ e do tla2tools.jar em $TLA2TOOLS (padrão: verify/tla/tla2tools.jar, fora do git):
#   curl -L -o verify/tla/tla2tools.jar https://github.com/tlaplus/tlaplus/releases/latest/download/tla2tools.jar
set -euo pipefail
cd "$(dirname "$0")"
jar="$(realpath "${TLA2TOOLS:-tla2tools.jar}")"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
cp PendingSignup.tla "$work/"
sed -e "s/ReuseSecret = .*/ReuseSecret = \"${1:-same}\"/" -e "s/UniqueAsTaken = .*/UniqueAsTaken = ${2:-TRUE}/" \
  -e "s/RevokeRechecks = .*/RevokeRechecks = ${3:-TRUE}/" \
  PendingSignup.cfg > "$work/run.cfg"
failed=0
while :; do
  out="$(cd "$work" && java -XX:+UseParallelGC -cp "$jar" tlc2.TLC -deadlock -workers auto -metadir "$work/meta" \
    -config run.cfg PendingSignup.tla 2>&1 | grep -v JAVA_TOOL || true)"
  rm -rf "$work/meta" "$work"/PendingSignup_TTrace_*
  broken="$(grep -oE 'Invariant [A-Za-z]+ is violated' <<<"$out" | awk '{print $2}' || true)"
  if [[ -n "$broken" ]]; then
    failed=1
    echo "VIOLATED $broken"
    grep -oE '^State [0-9]+: <[A-Za-z]+(\([^)]*\))?' <<<"$out" | sed 's/^/  /'
    sed -i "/^    $broken\$/d" "$work/run.cfg"
  elif grep -q "No error has been found" <<<"$out"; then
    echo "holds:" $(sed -n '/^INVARIANTS/,$p' "$work/run.cfg" | tail -n +2)
    grep -E 'distinct states found|depth of the complete' <<<"$out"
    break
  else
    echo "$out" | tail -30
    exit 2
  fi
done
exit $failed
