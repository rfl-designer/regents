import { renderToStaticMarkup } from 'react-dom/server';
import { expect, test, vi } from 'vite-plus/test';

import PlanBoard from '@/components/PlanBoard';
import { lockRound } from '@/lib/plan';
import type { DecisionNode, Plan } from '@/types/board';

vi.mock('@inertiajs/react', () => ({
    usePage: () => ({ props: { locale: 'pt-BR' } }),
    Link: 'a',
}));

function node(id: number, rest: Partial<DecisionNode> = {}): DecisionNode {
    return {
        id,
        kind: 'question',
        situation: 'open',
        parent_id: null,
        depends_on: [],
        title: `Nó ${id}`,
        question: `Pergunta ${id}?`,
        options: [
            { key: 'A', label: 'Senha', consequence: 'Mais um formulário.' },
            { key: 'B', label: 'Link', consequence: 'Depende do e-mail.' },
        ],
        recommended: 'B',
        reason: null,
        resolution: null,
        answer_option: null,
        answer_text: null,
        answered_by: null,
        answered_round: null,
        draft: null,
        doubts: [],
        ...rest,
    };
}

function plan(nodes: DecisionNode[], rest: Partial<Plan> = {}): Plan {
    return {
        id: 1,
        task_id: 7,
        style: 'desbravar',
        state: 'open',
        round: 0,
        destination: null,
        editable: true,
        here: true,
        closing_summary: null,
        wiki_page: null,
        nodes,
        ...rest,
    };
}

function render(value: Plan, noAgent = false) {
    return renderToStaticMarkup(<PlanBoard plan={value} planUrl="/plan" onPlan={() => {}} noAgent={noAgent} />);
}

const order = (html: string) => [...html.matchAll(/data-node="(\d+)"/g)].map((match) => Number(match[1]));

test('the list follows the dependencies, puts the questions under their ticket and the fog apart', () => {
    const html = render(
        plan([
            node(1, { depends_on: [3] }),
            node(2, { situation: 'fog', question: '' }),
            node(3, { kind: 'interview', options: [], recommended: null }),
            node(4, { parent_id: 3 }),
            node(5, { situation: 'out_of_scope' }),
            node(6),
        ]),
    );

    expect(order(html)).toEqual([3, 4, 1, 6, 2, 5]);
    expect(html.indexOf('Neblina')).toBeLessThan(html.indexOf('data-node="2"'));
    expect(html.indexOf('Fora do escopo')).toBeLessThan(html.indexOf('data-node="5"'));
    expect(html).toMatch(/data-node="4" class="[^"]*ml-5/);
});

test('an interview ticket shows its label with its questions right under it', () => {
    const html = render(
        plan([
            node(1, { parent_id: 3 }),
            node(2),
            node(3, { kind: 'interview', options: [], recommended: null }),
            node(4, { parent_id: 3 }),
        ]),
    );
    const ticket = html.slice(html.indexOf('data-node="3"'), html.indexOf('data-node="1"'));

    expect(order(html)).toEqual([2, 3, 1, 4]);
    expect(ticket).toContain('Entrevista');
    expect(ticket).not.toContain('Espera outras decisões');
});

test('only a node a Member answers waits for other decisions, never a ticket the Agent resolves', () => {
    const nodes = [
        node(1, { kind: 'interview' }),
        node(2, { kind: 'research', depends_on: [1] }),
        node(3, { depends_on: [1] }),
        node(4, { kind: 'task', depends_on: [1] }),
        node(5),
        node(6, { depends_on: [1], situation: 'fog' }),
    ];
    const cards = render(plan(nodes)).split('data-node="').slice(1);
    const waiting = cards.filter((card) => card.includes('Espera outras decisões')).map((card) => parseInt(card));

    expect(waiting).toEqual([3, 4]);
});

test('a Quadro alinhar with only questions shows no destination and no fog', () => {
    const settled = node(2, { situation: 'settled', answer_option: 'A' });
    const html = render(plan([node(1), settled], { style: 'alinhar' }));

    expect(order(html)).toEqual([1, 2]);
    expect(html).not.toContain('Destino');
    expect(html).not.toContain('Neblina');
});

test('a Quadro alinhar with a node in the fog shows the fog', () => {
    const html = render(plan([node(1), node(2, { situation: 'fog' })], { style: 'alinhar' }));

    expect(html.indexOf('Neblina')).toBeGreaterThan(html.indexOf('data-node="1"'));
    expect(html.indexOf('Neblina')).toBeLessThan(html.indexOf('data-node="2"'));
});

test('only a node of the frontier shows the answer field', () => {
    const html = render(plan([node(1), node(2, { depends_on: [1] })]));

    expect(html).toContain('name="node-1"');
    expect(html).not.toContain('name="node-2"');
    expect(html).toContain('Espera outras decisões');
});

test('a read-only Quadro shows no field, no Dúvida and no bar', () => {
    const html = render(plan([node(1)], { editable: false, here: false }));

    expect(html).not.toContain('name="node-1"');
    expect(html).not.toContain('>Dúvida<');
    expect(html).not.toContain('Enviar respostas');
    expect(html).toContain('Só leitura');
});

test('the bar counts the drafts', () => {
    const member = { id: 1, name: 'Ana' };
    const html = render(
        plan([
            node(1, { draft: { option: 'A', text: null, member } }),
            node(2, { draft: { option: null, text: 'Sim', member } }),
            node(3),
        ]),
    );

    expect(html).toContain('Enviar respostas (2)');
    expect(html).toContain('Próxima a responder (1)');
});

test('with no draft the bar asks for an answer and offers no send button', () => {
    const html = render(plan([node(1)]));

    expect(html).toContain('Escolha uma resposta para enviar');
    expect(html).not.toContain('Enviar respostas');
});

test('the closing card confirms or continues, the confirmed card asks for the document', () => {
    const closing = render(plan([], { state: 'closing', closing_summary: 'Tudo decidido.' }));
    expect(closing).toContain('O Agent propõe o fim');
    expect(closing).toContain('Tudo decidido.');
    expect(closing).toContain('Confirmar fim');
    expect(closing).toContain('>Continuar<');
    expect(closing).not.toContain('Enviar respostas');

    const confirmed = render(plan([], { state: 'confirmed', editable: false }));
    expect(confirmed).toContain('Aguardando o DecisionDocument');
    expect(confirmed).toContain('Pedir o documento de novo');
    expect(confirmed).toContain('>Continuar<');
    expect(confirmed).not.toContain('Confirmar fim');
});

test('an InteractivePlan without an Agent says so instead of an empty Quadro', () => {
    expect(render(plan([]), true)).toContain('Sem Agent nesta Column');
});

test('while a round is on the way the cards take no new answer', () => {
    const member = { id: 1, name: 'Ana' };
    const draft = plan([node(1, { draft: { option: 'A', text: null, member } }), node(2)]);
    expect(render(draft)).not.toMatch(/<fieldset disabled/);

    lockRound('/plan', true);
    try {
        const html = render(draft);
        expect(html.match(/<fieldset disabled/g)).toHaveLength(2);
        // A bar mounted mid-request (Grafo to Lista) reads the same lock and offers no second send.
        expect(html).toMatch(/<button[^>]*disabled=""[^>]*aria-busy="true"[^>]*>Enviando/);
    } finally {
        lockRound('/plan', false);
    }
    expect(render(draft)).not.toMatch(/<fieldset disabled/);
});

test('the list keeps the way to the next question above the history', () => {
    const html = render(plan([node(1)], { destination: 'Login sem senha.' }));

    expect(html.indexOf('Próxima a responder (1)')).toBeLessThan(html.indexOf('Login sem senha.'));
    expect(html).toMatch(/class="sticky[^"]*"><button[^>]*>Próxima a responder/);
});
