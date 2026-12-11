#!/bin/sh
# O app vive na rede do container `tailscale`. Se aquele reinicia, o app fica numa rede morta, só com `lo`,
# e o Docker não faz nada. Sair aqui basta: o `restart` sobe o app na rede nova.
[ -e /sys/class/net/eth0 ] || kill -TERM 1
exec curl -fsS -o /dev/null "http://$SERVER_HOST:$SERVER_PORT/up"
