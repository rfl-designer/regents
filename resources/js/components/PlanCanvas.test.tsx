import { expect, test, vi } from 'vite-plus/test';

import { canvasGraph } from '@/components/PlanCanvas';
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

const labels = { fog: 'Neblina', outOfScope: 'Fora do escopo', destination: 'Destino' };

function plan(nodes: DecisionNode[], destination: string | null = null): Plan {
    return {
        id: 1,
        task_id: 7,
        style: 'wayfinder',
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
            node(1, { kind: 'grilling' }),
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
    expect(edges.find((edge) => edge.id === 'parent-1-2')?.style).toEqual({ strokeDasharray: '6 4' });
    const frontier = nodes.filter((item) => item.className === 'plan-frontier').map((item) => item.id);
    expect(frontier).toEqual(['2']);
    const y = (id: string) => nodes.find((item) => item.id === id)?.position.y ?? 0;
    expect(y('2')).toBeLessThan(y('3'));
    expect(y('3')).toBeLessThan(y('4'));
});

test('the destination sits on top, the fog and the nodes out of scope on the right', () => {
    const { nodes } = canvasGraph(
        plan([node(1), node(2, { situation: 'fog' }), node(3, { situation: 'out_of_scope' })], 'Uma Spec.'),
        labels,
    );
    const at = (id: string) => nodes.find((item) => item.id === id)?.position ?? { x: 0, y: 0 };

    expect(at('destination').y).toBeLessThan(at('1').y);
    expect(at('area-fog').x).toBeGreaterThan(at('1').x);
    expect(at('area-out_of_scope').x).toBeGreaterThan(at('area-fog').x);
    expect(at('2').x).toBe(at('area-fog').x);
});
