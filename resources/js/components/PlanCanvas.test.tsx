import { expect, test, vi } from 'vite-plus/test';

import { canvasGraph } from '@/components/PlanCanvas';
import { waitsForDecisions } from '@/components/PlanNodeCard';
import { toAnswer } from '@/lib/plan';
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
        question: '?',
        options: [],
        recommended: null,
        reason: null,
        resolution: null,
        answer_option: null,
        answer_text: null,
        answered_by: null,
        answered_round: null,
        draft: null,
        ...rest,
    };
}

const labels = { fog: 'Neblina', outOfScope: 'Fora do escopo' };

function plan(nodes: DecisionNode[], destination: string | null = null): Plan {
    return {
        id: 1,
        task_id: 7,
        style: 'desbravar',
        state: 'open',
        round: 0,
        destination,
        editable: true,
        here: true,
        wiki_page: null,
        nodes,
    };
}

test('one edge per dependency, a dashed one per parent, and the frontier marked', () => {
    const { nodes, edges } = canvasGraph(
        plan([
            node(1, { kind: 'interview' }),
            node(2, { parent_id: 1 }),
            node(3, { depends_on: [2], situation: 'open' }),
            node(4, { depends_on: [1, 3] }),
        ]),
        labels,
    );

    expect(edges.map((edge) => edge.id).sort()).toEqual([
        'dependency-1-4',
        'dependency-2-3',
        'dependency-3-4',
        'parent-1-2',
    ]);
    expect(edges.find((edge) => edge.id === 'parent-1-2')?.style).toMatchObject({ strokeDasharray: '6 4' });
    const frontier = nodes.filter((item) => item.className === 'plan-frontier').map((item) => item.id);
    expect(frontier).toEqual(['2']);
    const y = (id: string) => nodes.find((item) => item.id === id)?.position.y ?? 0;
    expect(y('2')).toBeLessThan(y('3'));
    expect(y('3')).toBeLessThan(y('4'));
});

test('the fog and the nodes out of scope sit on the right, the destination stays out of the graph', () => {
    const { nodes } = canvasGraph(
        plan([node(1), node(2, { situation: 'fog' }), node(3, { situation: 'out_of_scope' })], 'Uma Spec.'),
        labels,
    );
    const at = (id: string) => nodes.find((item) => item.id === id)?.position ?? { x: 0, y: 0 };

    expect(nodes.find((item) => item.id === 'destination')).toBeUndefined();
    expect(at('area-fog').x).toBeGreaterThan(at('1').x);
    expect(at('area-out_of_scope').x).toBeGreaterThan(at('area-fog').x);
    expect(at('2').x).toBe(at('area-fog').x);
});

test('the next questions are the open frontier nodes with no draft, in the order of the list', () => {
    const draft = { option: 'A', text: null, member: { id: 1, name: 'Ana' } };
    const nodes = [
        node(1, { situation: 'settled' }),
        node(2, { depends_on: [1] }),
        node(3, { draft }),
        node(4, { depends_on: [2] }),
        node(5),
        node(6, { kind: 'task', answered_round: 1, answer_text: 'Feito.' }),
    ];

    expect(toAnswer(plan(nodes)).map((item) => item.id)).toEqual([2, 5]);
    expect(toAnswer({ ...plan(nodes), state: 'closing' })).toEqual([]);
    expect(toAnswer({ ...plan(nodes), editable: false })).toEqual([]);
});

test('only a node a Member answers waits for other decisions, never a ticket the Agent resolves', () => {
    const nodes = [
        node(1, { kind: 'interview' }),
        node(2, { kind: 'research' }),
        node(3, { depends_on: [1] }),
        node(4, { kind: 'task', depends_on: [1] }),
        node(5),
        node(6, { depends_on: [1], situation: 'fog' }),
    ];

    expect(nodes.filter((item) => waitsForDecisions(item, nodes)).map((item) => item.id)).toEqual([3, 4]);
});
