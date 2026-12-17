//! The words of the server, in the two languages of the interface.
//!
//! The Portuguese text is the source: code writes it, and `TEXTS` maps it to English. A text with `{}` takes the
//! values at those places. Two edges translate for the reader: the middleware `localize` (validation errors and flash
//! notices of the session) and the places that build a payload or a push for one `User`. A text that `TEXTS` does not
//! know stays in Portuguese. The tests list every literal of `src` that needs an entry.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::LazyLock;

use serde_json::Value;

use crate::models::Locale;

/// The language the `Accept-Language` header prefers among the supported ones; `None` when it names none of them.
pub fn from_accept_language(header: &str) -> Option<Locale> {
    let mut choices: Vec<(f32, usize, Locale)> = header
        .split(',')
        .enumerate()
        .filter_map(|(index, part)| {
            let mut pieces = part.split(';');
            let tag = pieces.next()?.trim().to_ascii_lowercase();
            let quality = pieces
                .find_map(|piece| piece.trim().strip_prefix("q=")?.parse::<f32>().ok())
                .unwrap_or(1.0);
            let locale = match tag.split('-').next()? {
                "pt" => Locale::PtBr,
                "en" => Locale::En,
                _ => return None,
            };

            (quality > 0.0).then_some((quality, index, locale))
        })
        .collect();
    choices.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));

    choices.first().map(|(_, _, locale)| *locale)
}

/// `text` in `locale`. Portuguese is the source, so it comes back as it is.
pub fn tr(locale: Locale, text: &str) -> Cow<'_, str> {
    if locale == Locale::PtBr {
        return Cow::Borrowed(text);
    }
    if let Some(english) = INDEX.exact.get(text) {
        return Cow::Borrowed(english);
    }
    for (source, english) in &INDEX.templates {
        if let Some(values) = capture(source, text) {
            return Cow::Owned(fill(english, &values));
        }
    }

    Cow::Borrowed(text)
}

/// Whether `text` has an entry: the test of the scan uses it.
pub fn is_known(text: &str) -> bool {
    INDEX.exact.contains_key(text)
        || INDEX
            .templates
            .iter()
            .any(|(source, _)| capture(source, text).is_some())
}

/// `value` with every string of it translated: the errors and the flash data of the session are made of them.
pub fn tr_value(locale: Locale, value: &mut Value) {
    match value {
        Value::String(text) => {
            let translated = tr(locale, text).into_owned();
            *text = translated;
        }
        Value::Array(items) => items.iter_mut().for_each(|item| tr_value(locale, item)),
        Value::Object(map) => map.values_mut().for_each(|item| tr_value(locale, item)),
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

struct Index {
    exact: HashMap<&'static str, &'static str>,
    /// Longest literal first, so a specific text wins over a general one.
    templates: Vec<(&'static str, &'static str)>,
}

static INDEX: LazyLock<Index> = LazyLock::new(|| {
    let (templates, exact): (Vec<_>, Vec<_>) = TEXTS.iter().copied().partition(|(source, _)| source.contains("{}"));
    let mut templates = templates;
    templates.sort_by_key(|(source, _)| std::cmp::Reverse(source.replace("{}", "").len()));

    Index {
        exact: exact.into_iter().collect(),
        templates,
    }
});

/// The values at the `{}` of `template` that make it `text`, or `None` when `text` is another text.
fn capture<'a>(template: &str, text: &'a str) -> Option<Vec<&'a str>> {
    let mut pieces = template.split("{}");
    let first = pieces.next()?;
    let mut rest = text.strip_prefix(first)?;
    let mut values = Vec::new();
    let tails: Vec<&str> = pieces.collect();
    for (index, tail) in tails.iter().enumerate() {
        let end = match index + 1 == tails.len() {
            true => rest.strip_suffix(tail).map(str::len)?,
            false => rest.find(tail)?,
        };
        values.push(&rest[..end]);
        rest = &rest[end + tail.len()..];
    }

    Some(values)
}

fn fill(template: &str, values: &[&str]) -> String {
    let mut pieces = template.split("{}");
    let mut filled = pieces.next().unwrap_or_default().to_owned();
    for (piece, value) in pieces.zip(values) {
        filled.push_str(value);
        filled.push_str(piece);
    }

    filled
}

/// Portuguese source and English, one pair per text of the server that a person reads in a form, a flash notice or an
/// error. The first of each pair is the exact text of the code.
pub static TEXTS: &[(&str, &str)] = &[
    // Sign-up, sign-in, invitations, setup.
    ("Informe o seu nome.", "Enter your name."),
    (
        "O nome tem no máximo 80 caracteres.",
        "The name has at most 80 characters.",
    ),
    ("Informe o e-mail.", "Enter the email."),
    ("Informe um e-mail válido.", "Enter a valid email."),
    ("Informe a senha.", "Enter the password."),
    (
        "A senha tem no mínimo 12 caracteres.",
        "The password has at least 12 characters.",
    ),
    (
        "A senha tem no máximo 128 caracteres.",
        "The password has at most 128 characters.",
    ),
    ("Informe o nome do Workspace.", "Enter the name of the Workspace."),
    ("E-mail ou senha inválidos.", "Wrong email or password."),
    ("Este e-mail já tem conta.", "This email already has an account."),
    (
        "Este e-mail já tem conta. Entre para aceitar o convite.",
        "This email already has an account. Sign in to accept the invitation.",
    ),
    (
        "Você já faz parte deste Workspace.",
        "You are already in this Workspace.",
    ),
    (
        "Este convite não está mais pendente.",
        "This invitation is no longer pending.",
    ),
    ("Este convite já foi usado.", "This invitation was already used."),
    ("Este convite foi revogado.", "This invitation was revoked."),
    (
        "O Workspace precisa de pelo menos um Owner.",
        "The Workspace needs at least one Owner.",
    ),
    ("Fuso do Workspace: {}.", "Workspace timezone: {}."),
    // Channels, direct messages, messages, attachments.
    ("Informe o nome do canal.", "Enter the name of the channel."),
    ("Use letras, números e hífens.", "Use letters, numbers and hyphens."),
    (
        "Já existe um canal com este nome.",
        "A channel with this name already exists.",
    ),
    ("Escolha outra pessoa.", "Choose another person."),
    ("Escolha uma pessoa ou um Agent.", "Choose a person or an Agent."),
    ("Escreva a mensagem.", "Write the message."),
    (
        "A mensagem tem no máximo 40 000 caracteres.",
        "The message has at most 40,000 characters.",
    ),
    ("Anexe no máximo 10 arquivos.", "Attach at most 10 files."),
    ("Anexo repetido.", "Repeated attachment."),
    (
        "Um anexo não existe, não é seu ou já foi enviado.",
        "An attachment does not exist, is not yours or was already sent.",
    ),
    (
        "client_id já usado com outro conteúdo",
        "client_id already used with other content",
    ),
    ("Escolha um arquivo.", "Choose a file."),
    ("O arquivo tem no máximo 25 MB.", "The file has at most 25 MB."),
    ("Não há Thread dentro de Thread.", "A Thread cannot hold a Thread."),
    (
        "Escolha o nível: Todas, Menções ou Nada.",
        "Choose the level: All, Mentions or Nothing.",
    ),
    (
        "Escolha 1 hora, 8 horas ou até amanhã.",
        "Choose 1 hour, 8 hours or until tomorrow.",
    ),
    (
        "Só dá para silenciar por um tempo com o nível Nada.",
        "You can mute for a time only with the level Nothing.",
    ),
    // Account, notifications, do not disturb.
    ("Escolha o fuso.", "Choose the timezone."),
    ("Fuso desconhecido.", "Unknown timezone."),
    (
        "Fuso desconhecido. Use um nome IANA, como America/Sao_Paulo.",
        "Unknown timezone. Use an IANA name, like America/Sao_Paulo.",
    ),
    ("Escolha o idioma.", "Choose the language."),
    (
        "Escolha até amanhã ou até desligar.",
        "Choose until tomorrow or until turned off.",
    ),
    (
        "Escolha de 1 minuto a 7 dias, ou até amanhã, ou até desligar.",
        "Choose from 1 minute to 7 days, or until tomorrow, or until turned off.",
    ),
    ("Use horas no formato HH:MM.", "Use times in the format HH:MM."),
    (
        "Escolha início e fim diferentes e ao menos um dia da semana.",
        "Choose different start and end times and at least one weekday.",
    ),
    // Agents, Devices, DeviceGrants.
    (
        "Já existe um Agent com este nome.",
        "An Agent with this name already exists.",
    ),
    (
        "Já existe um Agent com este visual.",
        "An Agent with this look already exists.",
    ),
    (
        "Este DeviceGrant não está disponível.",
        "This DeviceGrant is not available.",
    ),
    (
        "O Device está offline. Inicie o daemon na máquina com regents-device service.",
        "The Device is offline. Start the daemon on the machine with regents-device service.",
    ),
    (
        "O {} não está instalado no Device.",
        "{} is not installed on the Device.",
    ),
    (
        "A raiz precisa ficar dentro de uma pasta do DeviceGrant.",
        "The root must be inside a folder of the DeviceGrant.",
    ),
    (
        "A pasta precisa ficar dentro de uma pasta do DeviceGrant.",
        "The folder must be inside a folder of the DeviceGrant.",
    ),
    (
        "A pasta tem até 4096 caracteres.",
        "The folder has at most 4096 characters.",
    ),
    (
        "Use letras, números, ponto, hífen, sublinhado e dois-pontos.",
        "Use letters, numbers, dot, hyphen, underscore and colon.",
    ),
    (
        "A descrição tem {} caracteres e o limite é 256.",
        "The description has {} characters and the limit is 256.",
    ),
    ("O teto do DeviceGrant é {}.", "The ceiling of the DeviceGrant is {}."),
    (
        "O AutonomyLevel do maestro desceu para {} por causa do limite do DeviceGrant.",
        "The maestro AutonomyLevel went down to {} because of the DeviceGrant limit.",
    ),
    (
        "Um Owner ou Admin precisa ligar o maestro a um Device.",
        "An Owner or Admin needs to bind the maestro to a Device.",
    ),
    ("Edições permitidas", "Edits allowed"),
    ("Autônomo", "Autonomous"),
    ("Este Agent está pausado.", "This Agent is paused."),
    ("O maestro não pode ser arquivado.", "The maestro cannot be archived."),
    (
        "O maestro não sai dos Channels.",
        "The maestro does not leave the Channels.",
    ),
    ("Este Agent está arquivado.", "This Agent is archived."),
    (
        "Escolha um Agent convidado para este canal.",
        "Choose an Agent invited to this channel.",
    ),
    ("Este Device foi revogado.", "This Device was revoked."),
    (
        "Defina um DeviceRoot na máquina com regents-device roots add <pasta>.",
        "Set a DeviceRoot on the machine with regents-device roots add <folder>.",
    ),
    ("Use de 1 a 20 pastas.", "Use 1 to 20 folders."),
    ("Caminho inválido: {}", "Invalid path: {}"),
    (
        "{} está fora dos DeviceRoots do Device.",
        "{} is outside the DeviceRoots of the Device.",
    ),
    ("{} está repetida.", "{} is repeated."),
    (
        "O dono do Device deixou o Workspace.",
        "The owner of the Device left the Workspace.",
    ),
    ("Informe o nome do Device.", "Enter the name of the Device."),
    ("O código não confere.", "The code does not match."),
    (
        "O código expirou. Rode regents-device pair de novo.",
        "The code expired. Run regents-device pair again.",
    ),
    (
        "Rode claude e faça login na máquina.",
        "Run claude and sign in on the machine.",
    ),
    ("Rode codex login na máquina.", "Run codex login on the machine."),
    (
        "Rode agy e faça login na máquina.",
        "Run agy and sign in on the machine.",
    ),
    (
        "Não há Session de @{} nesta conversa",
        "There is no Session of @{} in this conversation",
    ),
    (
        "Pare o Run de @{} antes de reiniciar",
        "Stop the Run of @{} before restarting",
    ),
    (
        "O teto vai de 1.000 a 1.000.000.000 tokens.",
        "The ceiling goes from 1,000 to 1,000,000,000 tokens.",
    ),
    (
        "O teto é um número inteiro a partir de 1.",
        "The cap is a whole number from 1.",
    ),
    ("Escolha a janela do Budget.", "Choose the window of the Budget."),
    ("Budget gravado.", "Budget saved."),
    ("Dê um nome à variável.", "Give the variable a name."),
    ("Informe o valor.", "Enter the value."),
    (
        "Use maiúsculas, números e _, sem começar com número.",
        "Use capitals, numbers and _, without starting with a number.",
    ),
    (
        "O valor tem um caractere inválido.",
        "The value has an invalid character.",
    ),
    (
        "Recarregue a página e grave de novo.",
        "Reload the page and save again.",
    ),
    (
        "A memória tem {} bytes e o teto é {}. Condense o texto: nada foi gravado.",
        "The memory has {} bytes and the ceiling is {}. Shorten the text: nothing was saved.",
    ),
    (
        "A memória mudou enquanto você editava: agora está na revisão {}. Nada foi gravado.",
        "The memory changed while you were editing: it is now at revision {}. Nothing was saved.",
    ),
    ("Memória gravada na revisão {}.", "Memory saved at revision {}."),
    (
        "As instruções têm {} bytes e o limite é {}. Nada foi gravado.",
        "The instructions have {} bytes and the limit is {}. Nothing was saved.",
    ),
    (
        "As instruções mudaram enquanto você editava: agora estão na revisão {}. Nada foi gravado.",
        "The instructions changed while you were editing: they are now at revision {}. Nothing was saved.",
    ),
    (
        "Instruções gravadas na revisão {}.",
        "Instructions saved at revision {}.",
    ),
    ("Escolha uma revisão da lista.", "Choose a revision from the list."),
    (
        "Revisão {} restaurada como revisão {}.",
        "Revision {} restored as revision {}.",
    ),
    // Approvals, MCP, tokens.
    ("O pedido já foi resolvido.", "The request was already resolved."),
    (
        "Este pedido não tem alcance de sessão.",
        "This request has no session scope.",
    ),
    ("Só a rejeição leva um motivo.", "Only a rejection takes a reason."),
    (
        "O motivo tem no máximo 1000 caracteres.",
        "The reason has at most 1000 characters.",
    ),
    ("Decisão desconhecida.", "Unknown decision."),
    ("Dê um nome ao servidor.", "Give the server a name."),
    ("Informe a URL.", "Enter the URL."),
    ("Informe o novo token.", "Enter the new token."),
    (
        "Use letras minúsculas, números e hífen, até 32 caracteres. `regents` é reservado.",
        "Use lowercase letters, numbers and hyphen, up to 32 characters. `regents` is reserved.",
    ),
    (
        "Já existe um servidor com este nome.",
        "A server with this name already exists.",
    ),
    ("o servidor não respondeu", "the server did not answer"),
    ("o servidor respondeu {}", "the server answered {}"),
    (
        "o servidor respondeu algo que não é MCP",
        "the server answered something that is not MCP",
    ),
    (
        "Use uma URL que começa com https:// ou http://, fora dos endereços link-local.",
        "Use a URL that starts with https:// or http://, outside link-local addresses.",
    ),
    (
        "Com token, use https://. O http:// só serve em localhost.",
        "With a token, use https://. http:// works only on localhost.",
    ),
    ("token inválido", "invalid token"),
    // Boards and Tasks.
    (
        "Já existe uma coluna com este nome.",
        "A column with this name already exists.",
    ),
    (
        "O destino precisa ser outra coluna deste Board.",
        "The destination must be another column of this Board.",
    ),
    (
        "Mova as Tasks desta coluna antes de removê-la.",
        "Move the Tasks of this column before removing it.",
    ),
    (
        "O Board precisa de pelo menos uma coluna.",
        "The Board needs at least one column.",
    ),
    ("Um Board tem no máximo 20 colunas.", "A Board has at most 20 columns."),
    (
        "O InteractivePlan é fixo: ele fica na primeira posição, com este nome e este tipo.",
        "The InteractivePlan is fixed: it stays first, with this name and this kind.",
    ),
    (
        "Este nó não aceita resposta agora: ele não está na Fronteira da entrevista.",
        "This node takes no answer now: it is not on the frontier of the interview.",
    ),
    (
        "A resposta não vale para este nó: escolha uma opção dele ou escreva de 1 a 8.000 caracteres.",
        "The answer is not valid for this node: choose one of its options or write 1 to 8,000 characters.",
    ),
    ("Não há rascunho para enviar.", "There is no draft to send."),
    (
        "O Agent já tem um Run na fila ou trabalhando nesta Task. Espere o fim dele.",
        "The Agent already has a Run queued or working on this Task. Wait until it ends.",
    ),
    (
        "O texto tem até 8000 caracteres.",
        "The text takes up to 8000 characters.",
    ),
    ("Escreva a Dúvida.", "Write the question."),
    (
        "A Dúvida tem até 8000 caracteres.",
        "The question takes up to 8000 characters.",
    ),
    (
        "A Task não está no InteractivePlan.",
        "The Task is not in the InteractivePlan.",
    ),
    (
        "O Quadro não aceita esta ação agora.",
        "The Quadro does not take this action now.",
    ),
    (
        "A esteira pronta é para um Board que ainda não tem essas colunas.",
        "The ready-made pipeline is for a Board that does not have these columns yet.",
    ),
    ("O limite vai de 1 a 100.", "The limit goes from 1 to 100."),
    ("Dê um nome à coluna.", "Give the column a name."),
    ("O nome tem até 40 caracteres.", "The name has up to 40 characters."),
    (
        "A instrução tem até 4000 caracteres.",
        "The instruction has up to 4000 characters.",
    ),
    (
        "A instrução tem até 8000 caracteres.",
        "The instruction has up to 8000 characters.",
    ),
    ("A Task já está nesta coluna.", "The Task is already in this column."),
    (
        "A Task não está numa coluna de revisão.",
        "The Task is not in a review column.",
    ),
    (
        "Configure o destino desta coluna para aprovar.",
        "Set the destination of this column to approve.",
    ),
    (
        "Escolha uma coluna pela qual a Task já passou.",
        "Choose a column the Task already passed through.",
    ),
    (
        "Escreva a instrução para quem vai receber a Task.",
        "Write the instruction for whoever receives the Task.",
    ),
    ("Dê um título à Task.", "Give the Task a title."),
    (
        "O título tem até 200 caracteres.",
        "The title has up to 200 characters.",
    ),
    (
        "A descrição tem até 8000 caracteres.",
        "The description has up to 8000 characters.",
    ),
    // Routines.
    ("Dê um nome à Routine.", "Give the Routine a name."),
    ("O nome vai até 80 caracteres.", "The name goes up to 80 characters."),
    ("Escreva a instrução.", "Write the instruction."),
    ("Escolha o Agent.", "Choose the Agent."),
    ("Escolha o destino.", "Choose the destination."),
    ("Escolha a agenda.", "Choose the schedule."),
    ("O cron vai até 100 caracteres.", "The cron goes up to 100 characters."),
    (
        "Escolha um Agent deste Workspace.",
        "Choose an Agent of this Workspace.",
    ),
    ("A instrução vai até 8 KB.", "The instruction goes up to 8 KB."),
    ("Routine criada.", "Routine created."),
    ("Routine salva.", "Routine saved."),
    ("Routine “{}” apagada.", "Routine “{}” deleted."),
    (
        "A agenda precisa de 5 campos de cron válidos (minuto hora dia mês dia-da-semana).",
        "The schedule needs 5 valid cron fields (minute hour day month weekday).",
    ),
    (
        "O intervalo mínimo entre duas execuções é 15 minutos.",
        "The minimum interval between two runs is 15 minutes.",
    ),
    ("Esta agenda nunca dispara.", "This schedule never fires."),
    (
        "Retome a Routine antes de executá-la agora.",
        "Resume the Routine before running it now.",
    ),
    (
        "Esta Routine já tem uma execução pendente ou em andamento.",
        "This Routine already has a run pending or in progress.",
    ),
    (
        "Este Agent não participa do destino escolhido.",
        "This Agent is not in the chosen destination.",
    ),
    (
        "Só quem criou a Routine, um Owner ou um Admin pode alterá-la.",
        "Only who created the Routine, an Owner or an Admin can change it.",
    ),
    ("Pausada por {}.", "Paused by {}."),
    ("O criador deixou o Workspace.", "The creator left the Workspace."),
    ("O Agent saiu do canal.", "The Agent left the channel."),
    (
        "O criador perdeu o acesso ao destino.",
        "The creator lost access to the destination.",
    ),
    (
        "Outra execução desta Routine ainda estava pendente ou em andamento.",
        "Another run of this Routine was still pending or in progress.",
    ),
    (
        "O acesso do Device do Agent foi revogado.",
        "The access of the Device of the Agent was revoked.",
    ),
    ("O Agent está arquivado.", "The Agent is archived."),
    (
        "O maestro não está ligado a um Device.",
        "The maestro is not bound to a Device.",
    ),
    ("A cada {} min", "Every {} min"),
    ("A cada hora", "Every hour"),
    ("Todo dia às {}", "Every day at {}"),
    ("Dias úteis às {}", "Weekdays at {}"),
    ("Toda segunda às {}", "Every Monday at {}"),
    // Wiki.
    ("Dê um título à página.", "Give the page a title."),
    ("Escreva o resumo em uma linha.", "Write the summary in one line."),
    (
        "Recarregue a página e apague de novo.",
        "Reload the page and delete again.",
    ),
    ("Página criada.", "Page created."),
    ("Página “{}” apagada.", "Page “{}” deleted."),
    ("Revisão {} gravada.", "Revision {} saved."),
    (
        "Já existe uma página com esse título neste escopo. Busque-a na Wiki, ou escolha outro título.",
        "A page with this title already exists in this scope. Look for it in the Wiki, or choose another title.",
    ),
    (
        "Esta página mudou: agora está na revisão {}. Nada foi apagado; leia a revisão nova antes de apagar.",
        "This page changed: it is now at revision {}. Nothing was deleted; read the new revision before deleting.",
    ),
    (
        "Esta página mudou enquanto você editava: agora está na revisão {}. Nada foi gravado.",
        "This page changed while you were editing: it is now at revision {}. Nothing was saved.",
    ),
    (
        "O título precisa de 1 a 120 caracteres, com ao menos uma letra ou um número, sem [, ] ou quebra de linha.",
        "The title needs 1 to 120 characters, with at least one letter or number, without [, ] or a line break.",
    ),
    (
        "O resumo precisa de 1 a 200 caracteres, numa linha só.",
        "The summary needs 1 to 200 characters, in one line.",
    ),
    (
        "O conteúdo tem no máximo 100.000 bytes, sem o caractere nulo.",
        "The content has at most 100,000 bytes, without the null character.",
    ),
    // Runs and Budgets (read from storage).
    (
        "a pasta está fora dos DeviceRoots do Device: {}",
        "the folder is outside the DeviceRoots of the Device: {}",
    ),
    (
        "a pasta não existe no Device: {}",
        "the folder does not exist on the Device: {}",
    ),
    // The two texts that `Run`s recorded before the reason came first.
    (
        "a pasta {} está fora dos DeviceRoots do Device",
        "the folder {} is outside the DeviceRoots of the Device",
    ),
    (
        "a pasta {} não existe no Device",
        "the folder {} does not exist on the Device",
    ),
    (
        "o {} não está disponível no Device",
        "{} is not available on the Device",
    ),
    ("o Device recusou o Run", "the Device refused the Run"),
    (
        "não criei o worktree da Task no Device",
        "couldn't create the Task's worktree on the Device",
    ),
    (
        "não criei o worktree da Task no Device: {}",
        "couldn't create the Task's worktree on the Device: {}",
    ),
    // Retrying a Run.
    (
        "Só dá para reexecutar um Run que falhou, foi interrompido ou foi parado.",
        "You can only retry a Run that failed, was interrupted or was stopped.",
    ),
    (
        "Só quem participa da conversa pode reexecutar.",
        "Only participants of the conversation can retry.",
    ),
    ("@{} está pausado.", "@{} is paused."),
    (
        "@{} não participa mais desta conversa.",
        "@{} is no longer in this conversation.",
    ),
    (
        "A Task saiu da Column deste Run; ele não roda de novo.",
        "The Task left the Column of this Run; it will not run again.",
    ),
    ("A Task está pausada.", "The Task is paused."),
    (
        "A Routine já tem um Run em aberto.",
        "The Routine already has an open Run.",
    ),
    (
        "@{} já tem um Run em aberto nesta conversa.",
        "@{} already has an open Run in this conversation.",
    ),
    (
        "A Message que pediu este Run foi apagada.",
        "The Message that asked for this Run was deleted.",
    ),
    ("CLI do host", "Host CLI"),
    ("A senha atual não confere.", "The current password is wrong."),
    ("Informe o código.", "Enter the code."),
    ("Código inválido.", "Invalid code."),
    ("Senha inválida.", "Invalid password."),
    (
        "O tempo para o código acabou. Digite a senha de novo.",
        "The time for the code ran out. Type the password again.",
    ),
    (
        "O tempo para o código acabou. Entre de novo.",
        "The time for the code ran out. Sign in again.",
    ),
    (
        "O tempo para o código acabou. Preencha os dados de novo.",
        "The time for the code ran out. Fill in your details again.",
    ),
    (
        "Pela internet, esta conta precisa de um app autenticador. Cadastre um na tela de preferências, a partir da Tailnet.",
        "Over the internet, this account needs an authenticator app. Set one up on the preferences page, from the Tailnet.",
    ),
    (
        "O app autenticador já está cadastrado.",
        "The authenticator app is already set up.",
    ),
    (
        "Muitas tentativas. Espere um minuto e tente de novo.",
        "Too many attempts. Wait a minute and try again.",
    ),
    (
        "Esta conexão não trouxe um login Tailscale.",
        "This connection brought no Tailscale login.",
    ),
    (
        "Este login Tailscale já está vinculado a outro User.",
        "This Tailscale login is already linked to another User.",
    ),
    (
        "O Budget de @{} está esgotado; o aviso está na conversa.",
        "The Budget of @{} is used up; the notice is in the conversation.",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_accept_language_picks_the_best_supported_language() {
        assert_eq!(from_accept_language("en-US,en;q=0.9"), Some(Locale::En));
        assert_eq!(from_accept_language("pt-BR,pt;q=0.9,en;q=0.8"), Some(Locale::PtBr));
        assert_eq!(from_accept_language("fr;q=0.9, en;q=0.5"), Some(Locale::En));
        assert_eq!(from_accept_language("en;q=0.3, pt;q=0.7"), Some(Locale::PtBr));
        assert_eq!(from_accept_language("fr-FR, de"), None);
        assert_eq!(from_accept_language("en;q=0"), None);
        assert_eq!(from_accept_language(""), None);
    }

    #[test]
    fn a_text_with_values_keeps_them_in_english() {
        assert_eq!(tr(Locale::En, "Revisão 3 gravada."), "Revision 3 saved.");
        assert_eq!(
            tr(Locale::En, "Revisão 2 restaurada como revisão 5."),
            "Revision 2 restored as revision 5."
        );
        assert_eq!(
            tr(Locale::En, "Página “Guia de Deploy” apagada."),
            "Page “Guia de Deploy” deleted."
        );
        assert_eq!(tr(Locale::PtBr, "Revisão 3 gravada."), "Revisão 3 gravada.");
    }

    #[test]
    fn an_unknown_text_stays_as_written() {
        assert_eq!(
            tr(Locale::En, "Texto que ninguém cadastrou"),
            "Texto que ninguém cadastrou"
        );
    }

    #[test]
    fn no_source_text_repeats_and_both_sides_hold_the_same_values() {
        let mut seen = std::collections::HashSet::new();
        for (pt, en) in TEXTS {
            assert!(seen.insert(*pt), "repeated entry: {pt}");
            assert_eq!(
                pt.matches("{}").count(),
                en.matches("{}").count(),
                "values differ in: {pt}"
            );
        }
    }
}
