# Cabeças — Opus (rodada 3, ticket #33)

Arquivo: `index.html` (autocontido; fontes via Google Fonts). Picker: `1`/`2`/`3`, `←`/`→`, `R` repete a entrada. `?v=N` guarda a variante.

A gramática é a mesma nas três: **cabeça (nunca círculo) → anel → visor escuro → só olhos**. Um único renderizador (`head()`) desenha tudo. Cada variante muda só o que cada camada *significa*.

## Variantes

| # | Variante | Eixo | Quando é a escolha certa | Custo |
| --- | --- | --- | --- | --- |
| 1 | **Farol** | Origem = semente · anel = **identidade** · olhos = **estado** (cor dos tokens + gesto) | O Workspace cresce sem curadoria e o usuário precisa achar "quem é quem" pela cor, de relance. Zero configuração. | O estado mora em olhos de 2–3 px quando o avatar tem 16 px. Na fila (`--fg-subtle`) e no visor apagado do offline, a leitura é sutil. A identidade não é escolhida: o usuário não "adota" o Agent. |
| 2 | **Aro** | Origem = kit escolhido · anel = **estado** (anel de presença) · olhos = personalidade | O estado é o que mais importa no dia a dia: o anel tem a mesma leitura em qualquer Agent e lê bem a 16 px. Quem configura o Agent escolhe a cara dele. | Exige uma escolha por Agent (o kit recusa gêmeos, mas alguém precisa escolher). No ócio, todos os anéis ficam iguais; a identidade depende da cor da cabeça e da forma. O tracejado da fila lembra uma engrenagem a 16 px. |
| 3 | **Casca** | Origem = upload (com semente de reserva) · anel = **os dois** (identidade; o estado toma um arco: 22% fila, 40% Run, 100% ApprovalRequest) · olhos = humor (forma e olhar) | O time quer marca própria (logo, adesivo do squad) sem perder a gramática de robô. A urgência fica proporcional: o ApprovalRequest pega o anel inteiro. | Mais regras para aprender (arco parcial × anel cheio). Uma imagem com a mesma cor do anel reduz o contraste (mitigado: a casca fica mais clara no LOD). A cor do anel pode não ser a da imagem quando a mais próxima já é de outro Agent. |

## O que vale nas três

- **`Member`** = círculo com a batuta a 32°. Nenhuma forma de cabeça é circular (quadrado, retângulo largo, retângulo alto, hexágono, tela, escudo, losango).
- **CLI** só em texto. O seletor de CLI no perfil prova que o desenho não muda.
- **Sem gêmeos**: Farol e Casca usam a semente com desvio de colisão (forma, cor do anel, olhos e padrão). Os 5 Agents têm formas e cores de anel diferentes. O kit do Aro recusa a combinação forma + cor que já é de outro Agent.
- **Estado único**: `agent.state` é lido pela sidebar, pelo chat, pela Task, pelo perfil e pela bancada. "Simular estado" e Aprovar/Rejeitar atualizam todas as telas.
- **LOD ≤ 24 px**: anel mais grosso, olhos maiores, sem padrão nem animação. Um único sinal de estado dentro da caixa (Farol: cor dos olhos; Aro: anel; Casca: arco).
- **Tokens**: Run = `--accent`, fila = `--fg-subtle`, ApprovalRequest = `--warn-fg`, offline = cinza neutro próprio (`--off-*`), nunca `--danger`.
- **Craft**: troca de Agent ou estado atualiza só os slots (sem nova entrada, o foco fica no botão). Piscar, varrer e girar só a partir de 32 px, com atrasos diferentes por Agent. `prefers-reduced-motion` para tudo. `role="img"` + `aria-label` com nome e estado.

## Como cada variante se diferencia das referências

- **Farol**: as referências usam um blob ou um quadrado com rosto fixo e uma cor de marca. Aqui a silhueta e a cor do anel vêm do id. Os olhos não têm boca e funcionam como luzes de estado, não como um rosto decorativo.
- **Aro**: os mascotes de chat usam o próprio corpo como marca e um ponto de status fora dele. Aqui o status *é* o anel, dentro da cabeça. O corpo pastel é escolhido num kit. Não há antena, orelha nem boca.
- **Casca**: nenhuma referência aceita a arte do usuário sem perder o personagem. Aqui a casca é do usuário, mas anel, visor e olhos continuam iguais. A imagem colore a cabeça e nunca substitui o rosto. Por isso o Agent não vira "retrato humano".

## Não verificado

- `prefers-reduced-motion` foi conferido só no CSS. O preview não emula essa preferência.
- Sem teste em largura de celular, além das media queries.
- Contraste do `--warn-fg` Light (`#b45309`) sobre o visor escuro: cerca de 3:1, no limite para um elemento gráfico.
