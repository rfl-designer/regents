import '@xyflow/react/dist/style.css';

import dagre from '@dagrejs/dagre';
import {
    Background,
    Controls,
    type Edge,
    Handle,
    MarkerType,
    MiniMap,
    type Node,
    type NodeProps,
    Panel,
    Position,
    ReactFlow,
    type ReactFlowInstance,
} from '@xyflow/react';
import { useEffect, useRef, useState } from 'react';

import { PlanBar, usePlanActions } from '@/components/PlanBoard';
import { CheckIcon } from '@/components/Icons';
import PlanNodeCard, { KIND_LABELS, waitsForDecisions } from '@/components/PlanNodeCard';
import { useI18n } from '@/lib/i18n';
import { newlySettled, onFrontier, prefersMotion, settledIds, toAnswer } from '@/lib/plan';
import type { DecisionNode, Plan } from '@/types/board';

const WIDTH = 240;
const HEIGHT = 96;
const GAP = 24;
/** Below this many nodes the whole `Quadro` fits on the screen and a minimap only takes room. */
const MINIMAP_FROM = 12;
/** Below this zoom the title of a card is too small to read. */
const READABLE = 0.75;
const floating =
    'min-h-11 rounded-lg border border-line bg-panel px-3 text-sm font-medium text-ink shadow-sm press active:bg-ink/5 pointer-fine:hover:bg-ink/5';

type CardData = { node: DecisionNode; frontier: boolean; fresh: boolean };
type AreaData = { label: string };
type CanvasNode = Node<CardData, 'card'> | Node<AreaData, 'area'>;

const SITUATION_CLASS: Record<DecisionNode['situation'], string> = {
    open: 'border-line bg-panel',
    settled: 'border-accent/40 bg-[color-mix(in_oklab,var(--color-accent)_10%,var(--color-panel))]',
    fog: 'border-dashed border-line bg-canvas text-muted',
    out_of_scope: 'border-line bg-canvas text-muted',
    discarded: 'border-line bg-panel text-muted',
};

/**
 * The `Quadro` as a graph: one card per node in layers from the dependencies (top to bottom), an edge from each
 * dependency to the node that waits for it, a dashed edge from an `interview` ticket to each of its questions. The fog
 * and the nodes out of scope are two areas on the right.
 */
export function canvasGraph(plan: Plan, labels: { fog: string; outOfScope: string }) {
    const main = plan.nodes.filter((node) => node.situation !== 'fog' && node.situation !== 'out_of_scope');
    const graph = new dagre.graphlib.Graph();
    graph.setGraph({ rankdir: 'TB', nodesep: 32, ranksep: 56 });
    graph.setDefaultEdgeLabel(() => ({}));
    const ids = new Set(plan.nodes.map((node) => node.id));
    for (const node of main) {
        graph.setNode(String(node.id), { width: WIDTH, height: HEIGHT });
    }
    const edges: Edge[] = [];
    for (const node of plan.nodes) {
        for (const dependency of node.depends_on.filter((id) => ids.has(id))) {
            edges.push({
                id: `dependency-${dependency}-${node.id}`,
                source: String(dependency),
                target: String(node.id),
                markerEnd: { type: MarkerType.ArrowClosed, width: 16, height: 16 },
                style: { strokeWidth: 1.5 },
                selectable: false,
                focusable: false,
            });
            if (graph.hasNode(String(dependency)) && graph.hasNode(String(node.id))) {
                graph.setEdge(String(dependency), String(node.id));
            }
        }
        if (node.parent_id !== null && ids.has(node.parent_id)) {
            edges.push({
                id: `parent-${node.parent_id}-${node.id}`,
                source: String(node.parent_id),
                target: String(node.id),
                style: { strokeDasharray: '6 4', strokeWidth: 1.5 },
                selectable: false,
                focusable: false,
            });
            if (graph.hasNode(String(node.parent_id)) && graph.hasNode(String(node.id))) {
                graph.setEdge(String(node.parent_id), String(node.id));
            }
        }
    }
    dagre.layout(graph);

    const card = (node: DecisionNode, x: number, y: number): CanvasNode => {
        const frontier = onFrontier(node, plan.nodes);
        return {
            id: String(node.id),
            type: 'card',
            position: { x, y },
            data: { node, frontier, fresh: false },
            className: frontier ? 'plan-frontier' : undefined,
            draggable: false,
            connectable: false,
        };
    };
    const nodes: CanvasNode[] = main.map((node) => {
        const at = graph.node(String(node.id));
        return card(node, at.x - WIDTH / 2, at.y - HEIGHT / 2);
    });
    const right = Math.max(0, ...nodes.map((node) => node.position.x + WIDTH)) + 96;
    const areas: [string, string, DecisionNode[]][] = [
        ['fog', labels.fog, plan.nodes.filter((node) => node.situation === 'fog')],
        ['out_of_scope', labels.outOfScope, plan.nodes.filter((node) => node.situation === 'out_of_scope')],
    ];
    let column = right;
    for (const [key, label, members] of areas) {
        if (members.length === 0) {
            continue;
        }
        nodes.push({
            id: `area-${key}`,
            type: 'area',
            position: { x: column, y: -48 },
            data: { label },
            className: 'pointer-events-none',
            draggable: false,
            selectable: false,
        });
        members
            .sort((a, b) => a.id - b.id)
            .forEach((node, index) => nodes.push(card(node, column, index * (HEIGHT + GAP))));
        column += WIDTH + 48;
    }
    return { nodes, edges };
}

function CardNode({ data, selected }: NodeProps<Node<CardData, 'card'>>) {
    const { node, frontier, fresh } = data;
    const { t } = useI18n();

    return (
        <div
            style={{ width: WIDTH, height: HEIGHT }}
            className={`flex cursor-pointer flex-col overflow-hidden rounded-xl px-3 py-2 text-left transition-colors duration-200 ease-ui text-ink shadow-sm ${frontier ? 'border border-l-4 border-accent bg-panel' : `border ${SITUATION_CLASS[node.situation]}`} ${selected ? 'outline-2 outline-offset-2 outline-ink' : ''}`}
        >
            <Handle type="target" position={Position.Top} className="opacity-0" isConnectable={false} />
            <span className="flex items-center gap-1 text-xs text-muted">
                {t(KIND_LABELS[node.kind])}
                {node.situation === 'settled' && (
                    <span
                        className={`ml-auto flex items-center gap-1 font-medium text-accent ${fresh ? 'plan-decided' : ''}`}
                    >
                        <CheckIcon />
                        {t('plan.decided')}
                    </span>
                )}
                {frontier && node.answered_round === null && (
                    <span className="ml-auto font-medium text-accent">{t('plan.ready')}</span>
                )}
                {frontier && node.answered_round !== null && (
                    <span className="ml-auto flex items-center gap-1 font-medium text-accent">
                        <CheckIcon />
                        {t('plan.sent_in', { round: node.answered_round })}
                    </span>
                )}
            </span>
            <span
                className={`line-clamp-2 text-sm font-semibold ${node.situation === 'discarded' ? 'line-through' : ''}`}
            >
                {node.title}
            </span>
            {node.draft && (
                <span className="mt-auto flex items-center gap-1.5 text-xs font-medium text-accent">
                    <span aria-hidden="true" className="size-1.5 rounded-full bg-accent" />
                    {t('plan.draft')}
                </span>
            )}
            <Handle type="source" position={Position.Bottom} className="opacity-0" isConnectable={false} />
        </div>
    );
}

function AreaNode({ data }: NodeProps<Node<AreaData, 'area'>>) {
    return <span className="text-xs font-semibold text-muted uppercase">{data.label}</span>;
}

const nodeTypes = { card: CardNode, area: AreaNode };

type Props = {
    plan: Plan;
    planUrl: string;
    onPlan: (plan: Plan) => void;
    noAgent: boolean;
    /** The whole `Quadro` does not read on this screen: the layer may show the list instead. */
    onCrowded?: () => void;
};

/** The `Quadro` on a desktop: a canvas with pan and zoom, the card of the clicked node beside it, and the fixed bar. */
export default function PlanCanvas({ plan, planUrl, onPlan, noAgent, onCrowded }: Props) {
    const { t } = useI18n();
    // The canvas opens on the first question to answer, so the Member sees the work that opened it.
    const [selected, setSelected] = useState<number | null>(() => toAnswer(plan)[0]?.id ?? null);
    const [flow, setFlow] = useState<ReactFlowInstance<CanvasNode> | null>(null);
    const [cropped, setCropped] = useState(false);
    const panel = useRef<HTMLElement>(null);
    const duration = prefersMotion() ? 200 : 0;
    const { error, setError, act } = usePlanActions(onPlan);
    const { nodes, edges } = canvasGraph(plan, {
        fog: t('plan.fog'),
        outOfScope: t('plan.out_of_scope'),
    });
    const seen = useRef<Set<number> | null>(null);
    const fresh = newlySettled(seen.current, plan);
    useEffect(() => {
        seen.current = settledIds(plan);
    });
    const shown: CanvasNode[] = nodes.map((item) =>
        item.type === 'card'
            ? {
                  ...item,
                  selected: item.id === String(selected),
                  data: { ...item.data, fresh: fresh.has(Number(item.id)) },
              }
            : item,
    );
    const node = plan.nodes.find((item) => item.id === selected);
    const open = plan.editable && plan.state === 'open';
    const frontier = node ? onFrontier(node, plan.nodes) : false;
    const waiting = toAnswer(plan);
    // The whole `Quadro` when it still reads; past that, the nodes to answer at a zoom that reads. The fit button
    // still shows the whole `Quadro`.
    const opening = (instance: ReactFlowInstance<CanvasNode>) => {
        setFlow(instance);
        const frontier = plan.nodes.filter((item) => item.situation === 'open' && onFrontier(item, plan.nodes));
        void instance.fitView({ maxZoom: 1 }).then(() => {
            if (instance.getZoom() < READABLE && onCrowded) {
                onCrowded();
                return;
            }
            if (instance.getZoom() < READABLE && frontier.length > 0) {
                setCropped(true);
                void instance.fitView({
                    nodes: frontier.map((item) => ({ id: String(item.id) })),
                    minZoom: READABLE,
                    maxZoom: 1,
                });
            }
        });
    };

    const nextQuestion = () => {
        const after = waiting.findIndex((item) => item.id === selected);
        const next = waiting[(after + 1) % waiting.length];
        choose(next.id, true);
        void flow?.fitView({ nodes: [{ id: String(next.id) }], maxZoom: 1, duration });
    };
    // A node opened from the keyboard moves the focus into its card; closing the card gives it back to the node.
    const choose = (id: number, fromKeyboard: boolean) => {
        setSelected(id);
        if (fromKeyboard) {
            requestAnimationFrame(() => panel.current?.querySelector<HTMLElement>('input, textarea, button')?.focus());
        }
    };
    const close = () => {
        const id = selected;
        setSelected(null);
        requestAnimationFrame(() => document.querySelector<HTMLElement>(`.react-flow__node[data-id="${id}"]`)?.focus());
    };

    return (
        <div className="flex min-h-0 flex-1 flex-col">
            {plan.destination && (
                <section className="shrink-0 border-b border-line bg-canvas px-4 py-2">
                    <h4 className="text-xs font-semibold text-muted uppercase">{t('plan.destination')}</h4>
                    <p className="line-clamp-2 text-sm wrap-anywhere" title={plan.destination}>
                        {plan.destination}
                    </p>
                </section>
            )}
            <div className="flex min-h-0 flex-1">
                <div
                    className="relative min-w-0 flex-1"
                    onKeyDown={(event) => {
                        const target = (event.target as HTMLElement).closest<HTMLElement>('.react-flow__node-card');
                        if (target && (event.key === 'Enter' || event.key === ' ')) {
                            event.preventDefault();
                            choose(Number(target.dataset.id), true);
                        }
                    }}
                >
                    {plan.nodes.length === 0 && (
                        <p className="absolute inset-x-0 top-8 z-10 text-center text-sm text-muted">
                            {noAgent && plan.here ? t('plan.no_agent') : t('plan.empty')}
                        </p>
                    )}
                    <ReactFlow
                        nodes={shown}
                        edges={edges}
                        nodeTypes={nodeTypes}
                        nodesDraggable={false}
                        nodesConnectable={false}
                        elementsSelectable
                        onNodeClick={(_, clicked) => clicked.type === 'card' && choose(Number(clicked.id), false)}
                        onPaneClick={() => setSelected(null)}
                        onInit={opening}
                        minZoom={0.2}
                        proOptions={{ hideAttribution: true }}
                    >
                        <Background gap={24} />
                        <Controls showInteractive={false} className="plan-controls" />
                        {(cropped || plan.nodes.length >= MINIMAP_FROM) && (
                            <MiniMap pannable zoomable ariaLabel={null} />
                        )}
                        <Panel position="top-right" className="flex gap-2">
                            {plan.nodes.length > 0 && (
                                <button
                                    type="button"
                                    onClick={() => void flow?.fitView({ maxZoom: 1, duration })}
                                    className={floating}
                                >
                                    {t('plan.fit')}
                                </button>
                            )}
                            {waiting.length > 0 && (
                                <button type="button" onClick={nextQuestion} className={floating}>
                                    {t('plan.next_question')} ({waiting.length})
                                </button>
                            )}
                        </Panel>
                    </ReactFlow>
                </div>
                {node && (
                    <aside
                        ref={panel}
                        aria-label={node.title}
                        className="flex w-[min(26rem,40vw)] shrink-0 flex-col gap-2 overflow-y-auto border-l border-line p-3"
                    >
                        <button
                            type="button"
                            onClick={close}
                            className="ml-auto min-h-11 rounded-lg px-3 text-sm text-muted press active:bg-ink/5 pointer-fine:hover:bg-ink/5"
                        >
                            {t('common.close')}
                        </button>
                        <PlanNodeCard
                            key={`${node.id}:${node.situation}`}
                            node={node}
                            answerable={open && frontier}
                            askable={
                                plan.editable &&
                                (plan.state === 'open' || plan.state === 'closing') &&
                                node.situation !== 'discarded'
                            }
                            waiting={waitsForDecisions(node, plan.nodes)}
                            depth={0}
                            planUrl={planUrl}
                            onPlan={(next) => {
                                setError(null);
                                onPlan(next);
                            }}
                            onError={setError}
                        />
                    </aside>
                )}
            </div>
            <PlanBar plan={plan} planUrl={planUrl} error={error} act={act} />
        </div>
    );
}
