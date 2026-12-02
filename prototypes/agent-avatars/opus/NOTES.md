# Avatares de Agent — Council: Opus

Ticket: wayfinder #33. Protótipo: `index.html` (autocontido, tokens Maestro). Picker: `1`–`3`, `←`/`→`, `R` repete a animação.

Metáfora: o **Regent** (Member humano) rege; os `Agent`s são a **orquestra**. A batuta a 32° é o sinal do humano. Ela só aparece num `Agent` quando ele precisa de um humano (`ApprovalRequest`).

## Variantes (Fase 5)

| # | Variante | Eixo | Quando vence | Custo |
| --- | --- | --- | --- | --- |
| 1 | **Naipe** | Origem gerada da semente (id). A CLI escolhe o instrumento (claude = cordas/violino, codex = metais/trompete, agy = percussão/tambor). O estado aparece no corpo: ele balança e solta ondas de som, mostra “…” na fila, recebe a batuta âmbar da deixa e vai para o estojo quando o Device está offline. | O produto quer personagem forte e zero trabalho do usuário. Ler a CLI pela silhueta é útil quando o Workspace mistura runtimes. | O usuário não pode trocar a forma, só a semente. Dois Agents com a mesma CLI têm a mesma silhueta e se separam só pela cor e pelo rosto. Em 16px a “fila” depende do “…” pequeno. Trocar a CLI troca o instrumento. |
| 2 | **Estante** | Origem combinada: imagem enviada › emoji curado › monograma. Moldura fixa da plataforma (quadrado suave sobre uma estante) + selo da CLI (`C/X/A`, `cl/cx/ag` a partir de 40px). O estado aparece na luz da estante: anel girando, tracejado com posição na fila, âmbar com batuta, apagado. | O time quer personalizar e reconhecer “o meu Agent” pela foto ou pelo emoji. É o sistema de estados mais previsível (anel + badge, padrão conhecido). | É a menos fofa por padrão: a fofura depende do que o usuário escolhe. Moldura, anel, selo e badge disputam espaço abaixo de 24px. Um upload parecido com um rosto humano só é separado pela estante. |
| 3 | **Partitura** | Origem num conjunto curado de figuras com rosto (colcheia, bemol, sustenido, diapasão, clave de fá). A marca fica invertida: o Agent não tem moldura e **o Member leva a batuta**. A CLI não entra no ícone. O estado é notação musical: ♪ vivace, pausa, fermata âmbar, tacet cinza. | A identidade deve sobreviver à troca de CLI. Também vence se a marca quiser que a batuta seja só do humano, em todo lugar. A semântica dos estados é a mais rica (“fermata” = segure até o Regent liberar). | Sem moldura, a figura pode parecer um ícone de canal ou um emoji. O conjunto curado é pequeno, então há repetição em Workspaces grandes. Os humanos ganham um selo em todo avatar. A notação exige aprender um vocabulário. |

## Como cada variante se diferencia das referências (chat bots, OpenBot, Grok bot, Dots)

- **Naipe**: não é um blob com olhos. Cada Agent é um instrumento com silhueta própria (violino, trompete, tambor). A silhueta codifica a CLI, e o estado vem de uma ação musical (tocar, contar pausas, esperar a deixa, ir para o estojo), não de um anel genérico.
- **Estante**: não é um mascote da plataforma. O rosto é do usuário (imagem, emoji ou monograma), e a marca do Regents é o objeto em volta: estante de partitura, luz de estante e selo da CLI. Nenhuma das referências usa moldura de objeto.
- **Partitura**: os personagens são símbolos da notação musical, não criaturas genéricas. A diferenciação é inversa à das referências: quem ganha a marca é o humano (batuta), e o Agent fica livre. Os estados usam termos reais de partitura (vivace, pausa, fermata, tacet).

## Decisões comuns às 3

- O Member é sempre um retrato em círculo. Só a Partitura acrescenta a batuta.
- Todo estado tem uma pista estática (forma, cor e marca). O movimento só reforça; com `prefers-reduced-motion` o estado continua legível.
- Os Agents em execução se animam no mesmo tempo: a orquestra toca no mesmo compasso.
- A CLI sempre aparece também em texto (`claude · macbook-pro-m4`) na mensagem; o ícone não é a única fonte.

## Verificação

- As 3 variantes renderizam em Chromium headless sem erros de console.
- Interações testadas via CDP: estado no perfil, aprovar, recusar e nova ApprovalRequest, seleção de Agent, tema, semente (digitar, sortear, voltar ao id), emoji, monograma, aba de upload, escolha de figura, teclas `1–3`, `→` e `R`.
- Não testado: upload real de arquivo (o seletor de arquivo exige uma pessoa) e Safari/Firefox.
