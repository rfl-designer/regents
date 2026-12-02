# Primeiro uso do Regents · Sol

Abra [index.html](index.html). Selecione **Rota**, **Painel** ou **Guia** no picker. Use `1`–`3`, `←` e `→` para trocar e `R` para repetir a entrada. Use `?v=1`, `?v=2` ou `?v=3` para abrir uma variante direto. A troca de variante, o replay e **Reiniciar** começam de novo.

**Celular** limita a área do produto a 390 px. Uma janela de até 700 px também ativa o layout mobile. Em mobile, o Workspace abre em **Triagem**. Abra **#geral** pela navegação inferior. **Tema Light** e **Tema Dark** trocam o tema durante a jornada.

| # | Variante | Eixo | Quando é a escolha certa | Custo |
| --- | --- | --- | --- | --- |
| 1 | Rota | Sequência guiada antes do shell | O Owner tem os Devices à mão e quer seguir a ordem do setup até o primeiro Run. | O Owner conhece a Triagem e o Channel só ao sair da rota. |
| 2 | Painel | Lista de etapas na Triagem, com navegação livre | O Owner quer configurar o Workspace em sessões curtas e ver as dependências antes de agir. | A lista ocupa espaço na Triagem e empurra o formulário no celular. |
| 3 | Guia | Próxima ação junto às Messages em #geral | O Owner quer praticar no Channel em que vai fazer a primeira Mention. | O guia ocupa espaço acima das Messages enquanto há etapas abertas. |

## Ordem e retomada

1. A URL de setup cria o primeiro User e o primeiro Workspace, com papel Owner. A URL vale por 24 h e pode ser usada uma vez. Para recuperar uma URL expirada ou usada, rode `regents setup-link` na VPS. O botão de simulação representa a abertura da nova URL.
2. Confira e aprove a VPS pré-pareada. O daemon da VPS se apresenta após um intervalo. O Owner pode adiar a aprovação.
3. Pareie outro Device no navegador com a sessão aberta. O terminal simulado mostra a URL e um código. Se o código expirar, rode `regents-device pair` de novo. O Owner pode adiar o segundo Device.
4. Conceda um DeviceGrant para qualquer Device já pareado. A lista começa com um Device escolhido e uma raiz dentro do DeviceRoot. O teto inicial é **Edits allowed**. A restrição de ApprovalRequests ao dono vem ligada. O Budget é opcional.
5. Crie o Agent com uma CLI instalada e com login ativo no Device. Selecione a raiz fixa e um AutonomyLevel dentro do teto. O kit Aro propõe uma combinação pelo id do Agent. Forma, cor e olhos podem mudar. O AgentSecret é opcional e seu valor só aparece no campo de escrita.
6. Crie a Invitation com papel Member ou Admin. Copie e envie o link. A Invitation pode ficar pendente enquanto o Owner segue para o Run. Esta etapa também pode ficar para depois. A tela de aceite simula um request com header Tailscale e dá ao novo User a opção de remover o vínculo antes de aceitar.
7. Adicione o Agent ao Channel #geral. O compositor só sugere a Mention depois disso. Faça a primeira Mention. O exemplo pede uma leitura do README e mostra o ApprovalRequest para o comando com **Edits allowed**. O streaming altera o texto no lugar e preserva o foco no compositor.

O setup é condição para abrir o shell. Com os dois Devices adiados, o DeviceGrant espera pelo primeiro pareamento. Sem DeviceGrant, a criação do Agent espera. Sem Agent, o Channel aceita Messages de Members. A Rota permite abrir o Workspace durante o setup e retomar na Triagem. No Painel, selecione a etapa na lista. No Guia, abra **Todas as etapas** em #geral. A retomada nesta simulação vale durante a sessão na variante aberta.

## Estados iniciais da Bússola

- **Atenção imediata** mostra a lista vazia ou o ApprovalRequest da leitura. O item leva ao pedido na Message. A navegação mobile começa em Triagem.
- O Workspace começa com **#geral**, sem DirectMessages e sem Agents. O compositor recebe Messages de Members desde o início e informa quando o Channel ainda não tem Agent. O Guia é uma ajuda de setup para o Owner junto à conversa.
- O Channel começa sem **Board**. Depois de criado, há três Columns vazias. As pílulas mostram contagens, abrem a lista da Column e dão acesso à lente do Board. Em mobile, a faixa começa recolhida. Wiki, Routines e Budget têm estados vazios acessíveis pela navegação.
- Quando o Device fica **Offline**, o novo Run espera na fila e pode ser cancelado. Reconectar libera o Run e atualiza o inventário de CLIs. O formulário de Agent explica falhas de disponibilidade e de login.

## Verificação

- Chromium headless abriu o arquivo local e percorreu as sete etapas nas três variantes em Dark e Light, a 1440 × 900 e 390 × 844. A verificação inclui as URLs de setup expirada e usada, código incorreto e expirado, CLI ausente e sem login, nome de AgentSecret reservado, Device Offline e reconexão, Invitation expirada e revogada, login, envio da primeira Mention e streaming. O console ficou limpo nas execuções finais.
- Também testei adiar os dois Devices, enviar uma Message sem Agent, retomar pela VPS, adiar a Invitation e rejeitar o ApprovalRequest. Conferi o foco e o texto do compositor durante o streaming, a navegação mobile até Wiki e a faixa recolhida do Board. Capturei as três variantes em desktop e mobile para inspeção visual.
- Usei um instalador, URLs, versões de CLI e respostas de terminal de exemplo. O protótipo simula o tempo das operações e permite forçar expirações em **Cenários**. As verificações cobrem a UI. Daemon, CLIs, Tailscale, clipboard do sistema, autenticação real, revogação de Device, consumo do Budget e comunicação por SSE ficaram fora do teste. O kit Aro cria um único Agent neste fluxo. A validação de colisões entre vários Agents depende do catálogo do Workspace.
