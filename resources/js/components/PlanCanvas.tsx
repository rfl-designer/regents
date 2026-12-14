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
import { useState } from 'react';

import { PlanBar, usePlanActions } from '@/components/PlanBoard';
import { CheckIcon } from '@/components/Icons';
import PlanNodeCard, { KIND_LABELS } from '@/components/PlanNodeCard';
import { useI18n } from '@/lib/i18n';
import { onFrontier, toAnswer } from '@/lib/plan';
import type { DecisionNode, Plan } from '@/types/board';

const WIDTH = 240;
const HEIGHT = 96;
const GAP = 24;
/** Below this many nodes the whole `Quadro` fits on the screen and a minimap only takes room. */
const MINIMAP_FROM = 12;
/** Below this zoom the title of a card is too small to read. */
const READABLE = 0.75;

type CardData = { node: DecisionNode; frontier: boolean };
type AreaData = { label: string };
type CanvasNode = Node<CardData, 'card'> | Node<AreaData, 'area'>;

const SITUATION_CLASS: Record<DecisionNode['situation'], string> = {
    open: 'border-line bg-panel',
    settled: 'border-accent/40 bg-accent/10',
    fog: 'border-dashed border-line bg-canvas text-muted',
    out_of_scope: 'border-line bg-canvas text-muted',
    discarded: 'border-line bg-panel opacity-50',
};

/**
 * The `Quadro` as a graph: one card per node in layers from the dependencies (top to bottom), an edge from each
 * dependency to the node that waits for it, a dashed edge from a `grilling` ticket to each of its questions. The fog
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
                markerEnd: { type: MarkerType.ArrowClosed },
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
                style: { strokeDasharray: '6 4' },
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
            data: { node, frontier },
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
    const { node, frontier } = data;
    const { t } = useI18n();

    return (
        <div
            style={{ width: WIDTH, height: HEIGHT }}
            className={`flex cursor-pointer flex-col overflow-hidden rounded-xl px-3 py-2 text-left transition-colors duration-200 ease-ui text-ink shadow-sm ${frontier ? 'border-2 border-accent bg-panel ring-4 ring-accent/20' : `border ${SITUATION_CLASS[node.situation]}`} ${selected ? 'outline-2 outline-offset-2 outline-ink' : ''}`}
        >
            <Handle type="target" position={Position.Top} className="opacity-0" isConnectable={false} />
            <span className="flex items-center gap-1 text-xs text-muted">
                {t(KIND_LABELS[node.kind])}
                {node.situation === 'settled' && (
                    <span className="ml-auto flex items-center gap-1 font-medium text-accent">
                        <CheckIcon />
                        {t('plan.decided')}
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
};

/** The `Quadro` on a desktop: a canvas with pan and zoom, the card of the clicked node beside it, and the fixed bar. */
export default function PlanCanvas({ plan, planUrl, onPlan, noAgent }: Props) {
    const { t } = useI18n();
    const [selected, setSelected] = useState<number | null>(null);
    const [flow, setFlow] = useState<ReactFlowInstance<CanvasNode> | null>(null);
    const { error, setError, act } = usePlanActions(onPlan);
    const { nodes, edges } = canvasGraph(plan, {
        fog: t('plan.fog'),
        outOfScope: t('plan.out_of_scope'),
    });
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
            if (instance.getZoom() < READABLE && frontier.length > 0) {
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
        setSelected(next.id);
        void flow?.fitView({ nodes: [{ id: String(next.id) }], maxZoom: 1, duration: 200 });
    };

    return (
        <div className="flex min-h-0 flex-1 flex-col">
            {plan.destination && (
                <section className="shrink-0 border-b border-line bg-canvas px-4 py-2">
                    <h4 className="text-xs font-semibold text-muted uppercase">{t('plan.destination')}</h4>
                    <p className="line-clamp-2 text-sm">{plan.destination}</p>
                </section>
            )}
            <div className="flex min-h-0 flex-1">
                <div className="relative min-w-0 flex-1">
                    {plan.nodes.length === 0 && (
                        <p className="absolute inset-x-0 top-8 z-10 text-center text-sm text-muted">
                            {noAgent && plan.here ? t('plan.no_agent') : t('plan.empty')}
                        </p>
                    )}
                    <ReactFlow
                        nodes={nodes.map((item) => (item.id === String(selected) ? { ...item, selected: true } : item))}
                        edges={edges}
                        nodeTypes={nodeTypes}
                        nodesDraggable={false}
                        nodesConnectable={false}
                        elementsSelectable
                        onNodeClick={(_, clicked) => clicked.type === 'card' && setSelected(Number(clicked.id))}
                        onPaneClick={() => setSelected(null)}
                        onInit={opening}
                        minZoom={0.2}
                        proOptions={{ hideAttribution: true }}
                    >
                        <Background gap={24} />
                        <Controls showInteractive={false} className="plan-controls" />
                        {plan.nodes.length >= MINIMAP_FROM && <MiniMap pannable zoomable ariaLabel={null} />}
                        {waiting.length > 0 && (
                            <Panel position="top-right">
                                <button
                                    type="button"
                                    onClick={nextQuestion}
                                    className="min-h-11 rounded-lg border border-line bg-panel px-3 text-sm font-medium text-ink shadow-sm pointer-fine:hover:bg-ink/5"
                                >
                                    {t('plan.next_question')} ({waiting.length})
                                </button>
                            </Panel>
                        )}
                    </ReactFlow>
                </div>
                {node && (
                    <aside
                        aria-label={node.title}
                        className="flex w-[min(26rem,40vw)] shrink-0 flex-col gap-2 overflow-y-auto border-l border-line p-3"
                    >
                        <button
                            type="button"
                            onClick={() => setSelected(null)}
                            className="ml-auto min-h-11 rounded-lg px-3 text-sm text-muted pointer-fine:hover:bg-ink/5"
                        >
                            {t('common.close')}
                        </button>
                        <PlanNodeCard
                            key={`${node.id}:${node.draft?.option ?? ''}:${node.draft?.text ?? ''}:${node.situation}`}
                            node={node}
                            answerable={open && frontier}
                            askable={
                                plan.editable &&
                                (plan.state === 'open' || plan.state === 'closing') &&
                                node.situation !== 'discarded'
                            }
                            waiting={node.situation === 'open' && !frontier}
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
