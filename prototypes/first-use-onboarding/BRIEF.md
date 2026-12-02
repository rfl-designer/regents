Protótipo do ticket wayfinder #26 do repositório `rfl-designer/regents`: **Prototipar onboarding de primeiro uso (setup, aprovação de Device e primeiro Agent)**. Você é um dos 3 modelos de um Council (Opus, Neon, Sol). Os outros 2 fazem o mesmo brief em paralelo, e depois 6 judges cruzados avaliam os protótipos. Escreva em pt-BR (ASD-STE100); termos de domínio e código em inglês.

## Pergunta do ticket
Como é a jornada guiada do primeiro uso, desde a URL de setup até o primeiro `Run`? Ela passa por:
1. Abrir a URL de setup (token de uso único) e criar o primeiro `User` e o primeiro `Workspace`.
2. Aprovar a VPS pré-pareada como `Device`.
3. Parear outro `Device` (`regents-device pair` + código).
4. Conceder um `DeviceGrant` ao `Workspace`.
5. Criar o primeiro `Agent` com o inventário de CLIs do `Device`.
6. Convidar o primeiro `Member`.
7. Chegar ao primeiro `Run` (uma `@menção` ao `Agent` num `Channel`, com streaming).

As regras já estão decididas. **Este ticket decide a forma:** as etapas, a ordem, o que pode ficar para depois (pular e voltar) e os estados vazios do shell quando o usuário pula etapas.

Nesta run, a "peça de UI" é a jornada inteira: não reduza o escopo a um só componente (exceção à Fase 1 da skill). As 7 etapas acima são o conteúdo realista que toda variante precisa mostrar funcionando. As variantes divergem no eixo de fluxo, por exemplo: wizard linear em tela cheia antes do shell; checklist progressiva dentro do shell, com etapas que podem ficar para depois; guia conversacional dentro de um `Channel`; ou outra resposta que você defenda. Nomeie o eixo de cada variante.

## Decisões já fechadas (respeite)
- **Setup e autenticação** (ticket #11, ADR 0007):
  - O primeiro `Owner` e o primeiro `Workspace` nascem por uma URL de setup com token de uso único, válida por 24 h. Token expirado ou já usado: a tela manda rodar `regents setup-link` no host.
  - Login por e-mail e senha, sem SMTP e sem 2FA no v1. "Lembrar-me" vem marcado. Não há cadastro público.
  - Um `User` novo só entra por `Invitation`: link de uso único, 7 dias, revogável, papel `Member` ou `Admin` (`Owner` só por promoção). O link não fica preso a um e-mail (sem SMTP, a pessoa copia e envia o link). O autor vê o estado: pendente, aceito ou expirado. Na tela de aceite, a caixa "Vincular meu login Tailscale" vem marcada quando o request traz o header.
  - O vínculo do `Tailscale-User-Login` é sempre explícito, feito no perfil. Nunca por e-mail igual.
- **Device** (ticket #12, ADR 0004; ticket #11):
  - O instalador `curl` pergunta "Usar esta VPS como Device?". Com "sim", ele instala o daemon `regents-device` no host (usuário não-root, `systemd --user`) e já inicia o `pair`. A tela de setup mostra o passo "Aprovar esta VPS como Device".
  - Outro `Device`: a instância serve o instalador do daemon (macOS/Linux, amd64/arm64). O instalador pede ao menos um `DeviceRoot` antes do `pair` e recusa `/` e `$HOME` inteiro. O `regents-device pair <url>` mostra uma URL e um código (*device authorization*), e o `User` aprova no navegador já logado.
  - A UI avisa no pareamento: o `DeviceRoot` **não** é sandbox, a CLI ainda pode rodar shell fora da pasta.
  - Estados do `Device`: `Online`, `Offline`, `Revoked` (offline após 45 s sem ping). A cada conexão, o daemon reporta o inventário das CLIs (`claude`, `codex`, `agy`): instalada ou não, versão e login.
  - A UI **bloqueia** a criação de um `Agent` com CLI ausente ou sem login no `Device` (mostre o motivo e o comando para resolver na máquina).
- **DeviceGrant** (ADR 0001, ticket #14, ADR 0011): só o dono do `Device` concede. Allowlist de raízes **dentro** dos `DeviceRoot`s, teto de `AutonomyLevel` (padrão `Edits allowed`), trava de aprovação para só o dono (ligada por padrão) e `Budget` opcional do `DeviceGrant`.
- **Agent**: pertence ao `Workspace`, fica preso a uma raiz fixa dentro de um `DeviceGrant` e escolhe a CLI pelo inventário. `AutonomyLevel` nunca acima do teto do `DeviceGrant`. `AgentSecret`s opcionais, só de escrita (nomes reservados recusados). Um `Agent` precisa ser convidado a um `Channel` para ser `@mencionado`.
- **Ícones de `Agent`: direção Aro** (ticket #33). Cabeça de robô 2D flat, nunca círculo → anel → visor escuro → só olhos. O anel mostra só o estado vivo (repouso neutro; `Run` = `--accent`; fila = `--fg-subtle`; `ApprovalRequest` = `--warn-fg` + filete âmbar; `Device` offline = cinza próprio). Identidade = forma × cor da cabeça × família de olhos, num **kit por `Agent`** que começa pela semente do id e recusa gêmeos: a criação do `Agent` é o lugar natural do kit. `Member` humano = círculo com a batuta a 32°. CLI só em texto ao lado do nome. Referência: `prototypes/agent-avatars/cabecas/opus/index.html` (`?v=2`) e o `NOTES.md` dele.
- **Shell: direção Bússola** (ticket #18). O onboarding termina (ou mora) no shell Bússola: rail de `Workspace`, sidebar com "Atenção imediata" no topo, faixa de pílulas do `Board` na conversa, mobile que abre em Triagem. Referência: `prototypes/workspace-shell/neon/index.html` (`?v=3`) e a resolução do ticket #18 (`gh issue view 18 --comments`), incluindo as correções obrigatórias (sem re-render total, foco preservado, alvos de toque ≥ 44 px). Os estados vazios que você mostrar são os estados vazios **desse** shell.
- **Identidade visual Maestro**: tokens Dark/Light em `prototypes/brand-direction/index.html` (`#0A0D12`/`#22D3EE` Dark, `#F4F7FA`/`#0284C7` Light), `Bricolage Grotesque` + `Inter` + `IBM Plex Mono`, raios suaves, logo com batuta a 32°. Suporte Dark e Light.
- **Domínio**: leia `GLOSSARY.md` e as ADRs em `docs/adr/` (sobretudo 0001, 0004, 0007, 0009, 0011). Use só os termos canônicos do glossário (ex.: nunca "host", "runner", "bot", "convite de time").

## Entrega (regras)
- Siga as Fases 1–5 da skill `prototype` e **pare na Fase 5**: não execute a Fase 6, não toque em código de produção.
- Saída **somente** em `prototypes/first-use-onboarding/<modelo>/` (`opus`, `neon` ou `sol`): um `index.html` autocontido (CSS/JS inline; só Google Fonts como externo) e um `NOTES.md` com a tabela da Fase 5 (# · Variante · Eixo · Quando é a escolha certa · Custo), as decisões comuns (ordem das etapas, o que pode ficar para depois, estados vazios) e o que você verificou e não verificou. Não edite nada fora dessa pasta (outros modelos trabalham em pastas irmãs no mesmo checkout). Não faça commit, push nem PR.
- Picker verbatim de `.agents/skills/prototype/PICKER.md`. Adicione `?v=N` para abrir uma variante direto.
- Cada variante percorre a jornada inteira, de ponta a ponta, e funciona em desktop e em largura de celular (PWA): ofereça um alternador de viewport ou layout responsivo testável, e diga no `NOTES.md` como ver o mobile.
- Simule com timers o que acontece fora do navegador: o daemon da VPS conectando, o `pair` do segundo `Device` mostrando o código, o inventário de CLIs chegando, a `Invitation` sendo aceita e o streaming do primeiro `Run`. Mostre também os desvios: token de setup expirado, código de pareamento expirado, `Device` offline, CLI sem login. Ofereça um botão para reiniciar a jornada. Conteúdo realista (ex.: VPS `regents-vps`, `macbook-pro-m4`, raiz `~/code/regents`, comandos reais). Nada de lorem ipsum nem botão morto.
- Não faça perguntas: o usuário não está nesta thread. Decida e registre as escolhas no `NOTES.md`.
- Verifique no navegador (Chromium headless ou ferramenta de preview disponível): todas as variantes renderizam, a jornada completa e os desvios respondem, console limpo, em Dark e Light, desktop e mobile.
- Na resposta final, dê o caminho do arquivo e a tabela da Fase 5.
