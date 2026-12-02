# Avatares dos `Agent`s — Rodada 3: Cabeças (`neon`)

Arquivo do protótipo: `prototypes/agent-avatars/cabecas/neon/index.html`

## Gramática comum da rodada

Todas as 3 variantes obedecem rigorosamente à mesma gramática 2D flat (sem brilho 3D, sem corpo, sem boca, sem nariz, sem antena e sem orelha):

- **Cabeça externa não-circular** em 6 formas geométricas distintas (`Bloco`, `Monitor`, `Totem`, `Prisma`, `Casulo`, `Escudo`), garantindo contraste imediato contra o **círculo neutro com batuta a 32°** exclusivo do `Member` humano.
- **Dois círculos concêntricos dentro da cabeça**: o anel externo (que muda de cor conforme a tese da variante) envolvendo um **visor circular escuro** fixo.
- **Expressão 100% nos olhos**: 6 famílias de olhos flat 2D (`Pílulas`, `Curiosos`, `Arcos`, `Botões`, `Gotinhas`, `Facetas`) cuja postura, tamanho, cor e piscada calma comunicam fofura e os 4 estados vivos (`Run`, `Na fila`, `ApprovalRequest` e `Device offline`).
- **LOD dedicado em `<= 24 px`**: preserva a silhueta geométrica da cabeça (evitando gêmeos na sidebar), engrossa o anel e amplia/simplifica os olhos dentro da caixa `64×64`, sem selos externos que extravasam o mention.
- **CLI apenas em texto**: `claude`, `codex` e `agy` aparecem sempre fora do desenho; trocar a CLI não altera nenhum pixel do avatar.

## Comparação das variantes (Fase 5)

| # | Variante | Eixo | Quando vence | Custo |
|---|---|---|---|---|
| 1 | **Sinal** | Semente determinística (`hash(id)`) + anel como telemetria pura de estado vivo | Quando o time cria `Agent`s com frequência, quer zero configuração e precisa ler `Run`, `Na fila`, `ApprovalRequest` e `Device offline` num único relance pela cor do anel na sidebar | A cor do anel muda com o estado; a identificação individual depende da forma da cabeça + olhos + tom de porcelana (sem cor fixa escolhida pelo usuário) |
| 2 | **Paleta** | Kit curado por `Agent` + anel de identidade fixa + estado vivo inteiro nos olhos | Quando a equipe quer reconhecer cada `Agent` pela mesma cor fixa em todas as telas (sidebar, mentions, `Board`) sem que o estado apague sua cor de identidade | Em `16 px`, o estado depende dos olhos dentro do visor escuro (e do aro interno âmbar no `ApprovalRequest`), tendo área menor de cor semântica do que um anel inteiro |
| 3 | **Estúdio** | Casca personalizável (padrões ou upload por `Agent`) + anel bipartido (identidade + arco de estado) | Quando times querem dar personalidade visual ou marca própria à casca de cada `Agent` sem quebrar a gramática de robô nem esconder o estado vivo | Maior densidade visual no anel bipartido e exige cuidado ao enviar imagens muito carregadas na casca (embora o anel + visor protejam a leitura em `<= 24 px`) |

## Como cada variante se diferencia das referências

- **Sinal**: abandona o brilho 3D e o ovo flutuante de EVE e foge dos blobs/caixas com antena de OpenBot, Grok bot e Dots usando **cabeças geométricas chapadas em porcelana** geradas por hash (retângulo largo, totem vertical, hexágono, trapézio, chanfro) onde o **anel concêntrico funciona como telemetria Maestro** (`--accent`, `--fg-subtle`, `--warn-fg`, cinza neutro).
- **Paleta**: em vez de depender de mascotes de corpo inteiro ou rostos com boca/sorriso colado, concentra a identidade na **combinação molde da cabeça + anel circular de cor fixa** (calibrado para nunca colidir com âmbar de `ApprovalRequest` nem `danger`), deixando os **olhos sem boca** carregarem sozinhos a fofura e a mudança de postura dos 4 estados vivos.
- **Estúdio**: resolve o risco clássico de uploads virarem fotos genéricas ou imitarem humanos mantendo a **casca customizada/enviada recortada atrás do anel bipartido e do visor circular escuro**, unindo expressão ocular reativa com uma moldura geométrica inconfundivelmente diferente do círculo de batuta 32° do `Member`.
