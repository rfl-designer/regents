# Robôs-músicos — Council: Opus (rodada 2)

Ticket: wayfinder #33. Protótipo: `index.html` (autocontido, tokens Maestro). Picker: `1`–`3`, `←`/`→`, `R` repete a animação; `?v=N` na URL.

Metáfora: o **Regent** (`Member`) rege com a batuta a 32°; os `Agent`s são robôs-músicos da orquestra. O eixo das 3 variantes é a **relação robô × instrumento**: o robô *é* o instrumento, o robô *é a voz*, o robô *é uma peça* do instrumento do Regent. Cada relação traz a sua própria origem de identidade.

## Variantes (Fase 5)

| # | Variante | Eixo | Quando vence | Custo |
| --- | --- | --- | --- | --- |
| 1 | **Caixinha** | O robô **é** o instrumento: caixinha de música com tampa, manivela e cilindro de pinos. A semente de cada `Agent` gera laca, fechaduras (olhos), base e uma **melodia de 8 notas** nos pinos, que dá para ouvir. | Você quer identidade automática, sem trabalho do usuário, e com um “segredo” fofo: cada `Agent` tem a sua música. Também quando a fofura deve vir do objeto, não de um rosto. | Silhueta igual para todos: em 16px os `Agent`s se separam só pela cor da laca. A tampa aberta em 16–24px ainda pode ser lida como “caixa com alça”. A melodia é um detalhe de perfil, não de lista. |
| 2 | **Passarinho** | O robô **é a voz**: pássaro autômato de corda sobre um pedestal, com chave de corda nas costas e bico de metal. Identidade montada pelo usuário com um **kit por `Agent`** (7 plumagens × 3 cristas × 3 asas × 3 caudas). | O time gosta de personalizar e quer o personagem mais fofo e expressivo. É a silhueta que menos se confunde com um ícone de arquivo em 16px. | Exige uma decisão do usuário (ou “montar ao acaso”). Combinações podem repetir em Workspaces grandes. Um pássaro fica perto do território de mascotes, e a chave de corda tem de carregar o “robô”. |
| 3 | **Pianola** | O robô **é uma peça** do piano do Regent: rolo de pianola com engrenagens. A identidade é o **padrão de furos 6×4**, vindo da semente ou de uma **imagem enviada por `Agent`**, que vira furos. A cara são fendas de cartão perfurado. | Você quer upload sem quebrar o traço da marca: a foto nunca aparece, só o padrão. Também é a leitura mais “Regents”: o Agent é literalmente uma partitura que o maestro carrega. | Em 16–24px o rolo pode ser lido como documento ou calendário. O badge do canto cobre parte da engrenagem direita. Os furos são pequenos demais para diferenciar `Agent`s em lista; a cor do rolo ajuda. |

## Como cada variante se diferencia das referências (OpenBot, Grok bot, Dots, mascotes de chat)

**Caixinha**
- Não tem cabeça, antena nem olhos de LED: a silhueta é caixa + tampa + manivela, um objeto de música.
- A cara vem da anatomia da caixinha: duas fechaduras (clássica, coração ou gota) e o pente de lâminas como boca.
- A identidade gerada é uma melodia, não um padrão visual aleatório. Nenhuma referência tem isso.

**Passarinho**
- É um autômato de corda do século XIX (pássaro cantor), não um robô de ficção científica: pedestal, chave de corda, bico de metal.
- O olho é uma engrenagem que gira quando o `Agent` toca. Não há dois pontos nem sorriso colados.
- A montagem por kit é de peças musicais e mecânicas (crista de parafuso, asa de engrenagem), sem acessórios genéricos.

**Pianola**
- O robô é uma peça de instrumento, um rolo perfurado com engrenagens. Não há corpo humanoide.
- A cara são fendas do próprio papel perfurado: olhos e boca são furos.
- O upload vira furos: a imagem do usuário entra na identidade sem trazer um estilo estranho à marca.

## Decisões comuns às 3 (lições da rodada 1)

- **Member = círculo + batuta** a 32°, em todos os tamanhos, com arte mais grossa em 16–24px. `Agent` nunca é circular.
- **A CLI não entra no robô.** No perfil, um seletor troca a CLI e o robô não muda (testado). A CLI fica só em texto.
- **LOD ≤ 24px**: arte dedicada, sem cara, com a silhueta reforçada.
- **Um único sinal de estado dentro da caixa** (canto superior direito), com corte na cor da superfície. O badge cresce com o avatar (42% até 24px, 30% depois).
- **Tokens por estado**: Run = `--accent` (barras de equalizador); fila = `--fg-subtle` (três pontos); `ApprovalRequest` = `--warn-fg` com **fermata**; offline = tokens de cinza próprios (`--off-*`), sem opacidade, com contorno `#475569` no Light.
- **Por que fermata, e não a batuta pedindo a deixa:** a batuta é a marca do humano. Se aparecer num `Agent`, ela apaga a diferença `Agent × Member` que o sistema inteiro protege. A fermata é o sinal do lado do músico: “segure até o regente liberar”.
- **Semente, kit e upload valem POR `Agent`.** Testado: sortear a semente de um `Agent` não muda os outros, e um upload que termina depois de você trocar de `Agent` continua no `Agent` que o iniciou.
- Os robôs em execução animam no mesmo compasso (2400 ms e seus divisores), sem perder a fase quando a tela é redesenhada.
- As animações usam só `transform` e `opacity`. Com `prefers-reduced-motion` todas param; o badge e a pose continuam dizendo o estado.
- O foco do teclado volta ao mesmo controle depois de cada redesenho.
- Não há emoji do sistema: tudo é vetor no mesmo traço.

## Verificação

- Chromium headless, as 3 variantes, Dark e Light: renderizam com o console limpo (0 erros, 0 avisos).
- Interações testadas via CDP:
  - os 5 estados, aprovar (uma vez / até o fim do Run), recusar e nova `ApprovalRequest`;
  - seleção de `Agent` e troca de CLI (o robô fica igual);
  - semente (digitar, sortear, voltar ao id), “Ouvir a melodia”;
  - kit (cor, crista, asa, ao acaso);
  - furos (sortear, voltar), upload de uma imagem PNG gerada pelo teste, com troca de `Agent` no meio da leitura;
  - foco mantido; teclas `1–3`, `→` e `R`.
- Não testado: Safari e Firefox, o seletor de arquivo nativo (o teste chama o mesmo caminho com um `File` gerado) e o som com alto-falante real (o `AudioContext` roda sem erro no headless).
