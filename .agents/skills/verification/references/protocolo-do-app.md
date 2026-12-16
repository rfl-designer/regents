# Protocolo reutilizável de verificação

Use quando a feature precisar ser conduzida novamente por outro agente. Atualize o runbook ou teste existente. Com Mapa de Features configurado, registre o protocolo no Arquivo de Feature: pré-condições e condução em `Como conduzir`, limpeza em `Armadilhas`. Senão, use a pasta de Protocolos configurada (`docs/verification/<feature>.md` como fallback). Guarde provas na pasta de Evidências configurada. Reutilize o destino acordado na sessão.

Registre somente o necessário:

1. **Ambiente:** versões e capacidades detectadas, comando de início, URL, health check e configuração de testes. Nunca grave credenciais.
2. **Estado inicial:** fábricas ou dados de seed e autenticação de teste, isolamento do banco e setup necessário ao probe.
3. **Ação e oráculo:** comandos exatos ou teste permanente, ação do usuário, sinal visível de conclusão e efeito esperado no servidor.
4. **Evidência:** saída, screenshots/logs, estado verificado e caminho dos artefatos. Diferencie probe, teste HTTP e navegador real. Use o nome estável e a validade da seção `Guardar a evidência` da skill.
5. **Limpeza:** remova apenas dados/processos criados para a prova. Preserve evidências fora de diretórios temporários limpos pelo runner.

Execute o protocolo pelo menos uma vez antes de apresentá-lo como validado. Registre qualquer etapa bloqueada. Para probes, guarde comandos reproduzíveis; não gere outra skill quando um teste ou runbook já atende.

## Regents: fluxo do Funnel (PublicAccess)

Use esta receita para provar no navegador uma tela que o Funnel serve: aceite de Invitation, setup, login e `/two-factor`. Ela foi executada em 2026-12-15.

**Ambiente.** Postgres local, `npm ci && npm run build` e um `.env` feito do `.env.example` com estas mudanças:
- `DATABASE_URL` aponta para um banco de desenvolvimento, não para o `_test`.
- `APP_URL=http://127.0.0.1:8000`.

Não escreva `REGENTS_PUBLIC_ACCESS` no `.env`: os testes leem o `.env`, e os testes que esperam o PublicAccess desligado falham. Depois, execute `cargo run -- key:generate`, `cargo run -- migrate --force` e `REGENTS_PUBLIC_ACCESS=true cargo run` (em segundo plano). Sem esta variável, o app responde 403 a todo pedido do Funnel. O servidor ouve em `127.0.0.1:8000`. Se o Redis não está ativo, o log mostra `couldn't subscribe to the Workspace stream`; o fluxo continua.

**Estado inicial.** `cargo run -q -- dev:funnel-links` mostra duas linhas:
```
Invitation: http://127.0.0.1:8000/invitations/<token>
Setup: http://127.0.0.1:8000/setup/<token>
```
O comando cria uma Invitation pendente (papel Member) e um setup token novo; o token anterior sem uso deixa de valer. Sem Owner no banco, ele cria antes o User `funnel-owner@regents.test` e o Workspace `Funnel`. O comando só executa com `APP_ENV=local` ou `testing`.

**Navegador pelo Funnel.** `node scripts/funnel-browser.mjs <url> [shot.png] [--state <arquivo.json>] [--tailnet] [--step "<ação>" ...]`
- O script põe `Tailscale-Funnel-Request: ?1` só nos pedidos para a origem do app, como o `tailscale serve`. Não use `extraHTTPHeaders` do Playwright: o header vai também para as fontes de outro host, e o CORS as recusa.
- `--tailnet` abre a mesma URL sem o header.
- `--state` guarda os cookies entre execuções. Use-o para continuar a mesma sessão depois de um comando no terminal.
- Passos: `fill <rótulo>=<valor>`, `click <nome do botão ou link>`, `wait <texto>`, `print <seletor css>`, `shot <arquivo.png>`.
- O script mostra o status do primeiro GET, os erros do console e a URL final.

**Código TOTP.** A tela de cadastro mostra o segredo em grupos de 4 letras. Leia-o com `--step "print code.select-all"`. Depois, execute `cargo run -q -- dev:totp "<segredo>"`; a saída é `<código> (<segundos> s)`. O comando aceita espaços e letras minúsculas. Se faltam menos de 5 s, espere o próximo código.

**Ação e oráculo (exemplo validado).**
1. `node scripts/funnel-browser.mjs "<Invitation>" shot.png --state s.json --step "fill Seu nome=Ana" --step "fill E-mail (é o seu login)=ana@regents.test" --step "fill Senha=uma-senha-bem-longa" --step "click Criar conta e aceitar" --step "wait Cadastre o app autenticador" --step "print code.select-all"`. A tela mostra o QR code, e o banco ainda não tem o User. Depois, `--step "fill Código de 6 dígitos=<código do dev:totp>" --step "click Confirmar"` termina em `/workspaces/<id>/channels/<id>`: o User, o TOTP ativo e o Member nascem juntos. O setup segue o mesmo caminho, com `fill Nome do Workspace=…` e `click Criar conta e Workspace`. Com `SESSION_DRIVER=database`, a coluna `sessions.payload` mostra o `PendingSignup`: só o hash da senha e o segredo cifrado.
2. Para um User que já existe, pela Tailnet: abra `/workspaces/<id>/notifications` com `--tailnet --state s.json --step "click Cadastrar app autenticador" --step "print code.select-all"`. Um cadastro pendente fica na tela: na próxima execução, não clique de novo no botão.
3. `--step "fill Código de 6 dígitos=<código>" --step "click Confirmar" --step "wait App autenticador ativo."`. Efeito no banco: `select confirmed_at from user_totps` não é nulo.
4. Login pelo Funnel com um `--state` novo: `/login`, `fill E-mail=…`, `fill Senha=…`, `click Entrar` termina em `/two-factor`. Com o código de `dev:totp`, `fill Código de 6 dígitos=…` e `click Entrar` terminam em `/workspaces/<id>/channels/<id>`.

**Evidência.** Screenshots na pasta de Evidências, com nome estável, por exemplo `funnel/invitation-accept.png`. Não grave o segredo TOTP nem a senha em artefatos.

**Limpeza.** Pare só o servidor que você iniciou. Os dados ficam no banco de desenvolvimento; para recomeçar, execute `cargo run -- migrate:fresh --force` nesse banco. Apague os arquivos de `--state`: eles têm o cookie da sessão.
