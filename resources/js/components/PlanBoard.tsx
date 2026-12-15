import { type CSSProperties, useEffect, useRef, useState } from 'react';

import { CheckIcon } from '@/components/Icons';
import PlanNodeCard from '@/components/PlanNodeCard';
import { useI18n } from '@/lib/i18n';
import {
    draftCount,
    onFrontier,
    orderNodes,
    planAction,
    prefersMotion,
    recentSent,
    rememberSent,
    lockRound,
    roundLocked,
    useRoundLocked,
    settleDrafts,
    newlySettled,
    settledIds,
    toAnswer,
} from '@/lib/plan';
import type { DecisionNode, Plan } from '@/types/board';

/** The primary action shrinks and cuts its label; the secondary one never does (DESIGN.md, Interaction). */
const primary =
    'min-h-11 min-w-0 flex-1 truncate rounded-lg bg-accent px-4 text-sm font-semibold text-on-accent transition-[scale,opacity] duration-150 ease-ui enabled:active:scale-[0.98] disabled:opacity-50';
const secondary =
    'min-h-11 flex-none rounded-lg border border-line bg-panel px-4 text-sm font-semibold whitespace-nowrap text-ink transition-[scale] duration-150 ease-ui enabled:active:scale-[0.97]';

type Props = {
    plan: Plan;
    planUrl: string;
    onPlan: (plan: Plan) => void;
    /** The InteractivePlan has no `Agent`: no `Run` starts, so the `Quadro` stays as it is. */
    noAgent: boolean;
};

/**
 * The `Quadro` as a list of cards in the order of the dependencies, with the fixed bar of what a `Member` does now:
 * send the round, confirm or continue the end, or ask for the document again.
 */
export default function PlanBoard({ plan, planUrl, onPlan, noAgent }: Props) {
    const { t } = useI18n();
    const { error, setError, act } = usePlanActions(onPlan);
    const { main, fog, outOfScope } = orderNodes(plan.nodes);
    const open = plan.editable && plan.state === 'open';
    const askable = plan.editable && (plan.state === 'open' || plan.state === 'closing');
    const list = useRef<HTMLDivElement>(null);
    const last = useRef<number | null>(null);
    const waiting = toAnswer(plan);
    const seen = useRef<Set<number> | null>(null);
    const fresh = newlySettled(seen.current, plan);
    useEffect(() => {
        seen.current = settledIds(plan);
    });
    // The list opens on the first node to answer, so the ready answer is on screen before the history.
    useEffect(() => {
        const first = waiting[0];
        if (first) {
            last.current = first.id;
            list.current?.querySelector<HTMLElement>(`[data-node="${first.id}"]`)?.scrollIntoView({ block: 'start' });
        }
        // Only when the list opens: a later round must not move the screen under the Member.
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, []);
    const nextQuestion = () => {
        const after = waiting.findIndex((item) => item.id === last.current);
        const next = waiting[(after + 1) % waiting.length];
        last.current = next.id;
        const article = list.current?.querySelector<HTMLElement>(`[data-node="${next.id}"]`);
        article?.scrollIntoView({ block: 'start', behavior: prefersMotion() ? 'smooth' : 'auto' });
        article?.querySelector<HTMLElement>('input, textarea')?.focus({ preventScroll: true });
    };
    const card = (node: DecisionNode, depth: number) => {
        const frontier = onFrontier(node, plan.nodes);

        return (
            <PlanNodeCard
                key={`${node.id}:${node.situation}`}
                node={node}
                answerable={open && frontier}
                askable={askable && node.situation !== 'discarded'}
                waiting={
                    node.situation === 'open' && !frontier && node.kind !== 'research' && node.kind !== 'interview'
                }
                depth={depth}
                fresh={fresh.has(node.id)}
                planUrl={planUrl}
                onPlan={(next) => {
                    setError(null);
                    onPlan(next);
                }}
                onError={setError}
            />
        );
    };

    return (
        <div className="flex min-h-0 flex-1 flex-col">
            <div ref={list} className="min-h-0 flex-1 scroll-pt-14 overflow-y-auto overscroll-contain px-3 py-3">
                {!plan.here && <p className="mb-3 text-sm text-muted">{t('plan.read_only')}</p>}
                {waiting.length > 0 && (
                    <div className="sticky -top-3 z-10 -mx-3 -mt-3 mb-1 flex justify-end border-b border-line bg-panel px-3 py-1.5">
                        <button type="button" onClick={nextQuestion} className={secondary}>
                            {t('plan.next_question')} ({waiting.length})
                        </button>
                    </div>
                )}
                {plan.destination && (
                    <section className="mb-3 rounded-xl bg-canvas px-3 py-2">
                        <h4 className="text-xs font-semibold text-muted uppercase">{t('plan.destination')}</h4>
                        <p className="text-sm whitespace-pre-wrap">{plan.destination}</p>
                    </section>
                )}
                {plan.nodes.length === 0 && (
                    <p className="py-8 text-center text-sm text-muted">
                        {noAgent && plan.here ? t('plan.no_agent') : t('plan.empty')}
                    </p>
                )}
                <ol className="flex flex-col gap-2">
                    {main.map(({ node, depth }, index) => (
                        <li key={node.id} className="plan-arrive" style={{ '--i': index } as CSSProperties}>
                            {card(node, depth)}
                        </li>
                    ))}
                </ol>
                {fog.length > 0 && (
                    <section className="mt-4">
                        <h4 className="mb-2 text-xs font-semibold text-muted uppercase">{t('plan.fog')}</h4>
                        <ol className="flex flex-col gap-2">
                            {fog.map((node) => (
                                <li key={node.id}>{card(node, 0)}</li>
                            ))}
                        </ol>
                    </section>
                )}
                {outOfScope.length > 0 && (
                    <section className="mt-4">
                        <h4 className="mb-2 text-xs font-semibold text-muted uppercase">{t('plan.out_of_scope')}</h4>
                        <ol className="flex flex-col gap-2">
                            {outOfScope.map((node) => (
                                <li key={node.id}>{card(node, 0)}</li>
                            ))}
                        </ol>
                    </section>
                )}
            </div>
            <PlanBar plan={plan} planUrl={planUrl} error={error} act={act} />
        </div>
    );
}

/** An action of the bar: the new `Quadro`, or the refusal shown above the bar. */
export function usePlanActions(onPlan: (plan: Plan) => void) {
    const [error, setError] = useState<string | null>(null);
    const act = (url: string, method: 'POST' | 'DELETE', body?: Record<string, unknown>) =>
        planAction(url, method, body).then((outcome) => {
            if ('plan' in outcome) {
                setError(null);
                onPlan(outcome.plan);
                return true;
            }
            setError(outcome.error);
            return false;
        });

    return { error, setError, act };
}

/** The fixed bar at the bottom of the `Quadro`. */
export function PlanBar({
    plan,
    planUrl,
    error,
    act,
}: {
    plan: Plan;
    planUrl: string;
    error: string | null;
    act: (url: string, method: 'POST' | 'DELETE', body?: Record<string, unknown>) => Promise<boolean>;
}) {
    const { t } = useI18n();
    const [continuing, setContinuing] = useState(false);
    const [text, setText] = useState('');
    // The action in progress lives outside the bar: switching between Grafo and Lista mounts a new bar mid-request.
    const pending = useRoundLocked(planUrl);
    const sending = pending;
    const busy = pending;
    const [sent, setSent] = useState<number | null>(() => recentSent(plan.id)?.round ?? null);
    useEffect(() => {
        const receipt = recentSent(plan.id);
        if (!receipt) {
            return;
        }
        const timer = window.setTimeout(() => setSent(null), receipt.left);
        return () => window.clearTimeout(timer);
    }, [plan.id, sent]);
    const drafts = draftCount(plan);
    const answerable = toAnswer(plan).length;
    const run = (url: string, method: 'POST' | 'DELETE', body?: Record<string, unknown>) => {
        lockRound(planUrl, true);
        return act(url, method, body).finally(() => lockRound(planUrl, false));
    };
    const send = async () => {
        if (roundLocked(planUrl)) {
            return;
        }
        lockRound(planUrl, true);
        const done = () => lockRound(planUrl, false);
        if (!(await settleDrafts(planUrl))) {
            done();
            document.querySelector<HTMLElement>('[data-node] [role="alert"]')?.scrollIntoView({ block: 'center' });
            return;
        }
        const round = plan.round + 1;
        if (await act(`${planUrl}/rounds`, 'POST')) {
            rememberSent(plan.id, round);
            setSent(round);
        }
        done();
    };
    const here = plan.editable || (plan.here && plan.state === 'confirmed');
    if (!here && !error) {
        return null;
    }
    const proceed = (
        <button type="button" disabled={busy} onClick={() => setContinuing(true)} className={secondary}>
            {t('plan.continue')}
        </button>
    );

    return (
        <div className="flex shrink-0 flex-col gap-2 border-t border-line bg-panel px-3 pt-2 pb-[calc(8px+env(safe-area-inset-bottom))]">
            {error && (
                <p role="alert" className="text-sm text-danger">
                    {error}
                </p>
            )}
            {here && plan.state === 'open' && drafts === 0 && !sending && (
                <p
                    role="status"
                    className={`flex min-h-11 items-center justify-center gap-1.5 rounded-lg px-4 text-sm transition-colors duration-200 ease-ui ${sent ? 'plan-arrive bg-accent/10 font-medium text-accent' : 'bg-ink/5 text-muted'}`}
                >
                    {sent ? (
                        <>
                            <CheckIcon />
                            {t('plan.sent', { round: sent })}
                        </>
                    ) : answerable > 0 ? (
                        t('plan.pick_to_send')
                    ) : (
                        t('plan.agent_turn')
                    )}
                </p>
            )}
            {here && plan.state === 'open' && (drafts > 0 || sending) && (
                <button
                    type="button"
                    disabled={sending}
                    aria-busy={sending}
                    onClick={() => void send()}
                    title={sending ? t('plan.sending') : t('plan.send', { count: drafts })}
                    className={primary}
                >
                    {sending ? t('plan.sending') : t('plan.send', { count: drafts })}
                </button>
            )}
            {here && plan.state === 'closing' && (
                <section aria-label={t('plan.closing_title')} className="flex flex-col gap-2">
                    <h4 className="text-sm font-semibold">{t('plan.closing_title')}</h4>
                    {plan.closing_summary && (
                        <p className="max-h-32 overflow-y-auto text-sm whitespace-pre-wrap text-muted">
                            {plan.closing_summary}
                        </p>
                    )}
                    {!continuing && (
                        <div className="flex items-center gap-2">
                            <button
                                type="button"
                                disabled={busy}
                                aria-busy={busy}
                                onClick={() => void run(`${planUrl}/closing`, 'POST')}
                                title={t('plan.confirm')}
                                className={primary}
                            >
                                {busy ? t('plan.busy') : t('plan.confirm')}
                            </button>
                            {proceed}
                        </div>
                    )}
                </section>
            )}
            {here && plan.state === 'confirmed' && (
                <section aria-label={t('plan.waiting_document')} className="flex flex-col gap-2">
                    <h4 className="text-sm font-semibold">{t('plan.waiting_document')}</h4>
                    {!continuing && (
                        <div className="flex items-center gap-2">
                            <button
                                type="button"
                                disabled={busy}
                                aria-busy={busy}
                                onClick={() => void run(`${planUrl}/document`, 'POST')}
                                title={t('plan.request_document')}
                                className={primary}
                            >
                                {busy ? t('plan.busy') : t('plan.request_document')}
                            </button>
                            {proceed}
                        </div>
                    )}
                </section>
            )}
            {continuing && (
                <form
                    className="flex flex-col gap-2"
                    onSubmit={(event) => {
                        event.preventDefault();
                        void run(`${planUrl}/closing`, 'DELETE', { text: text.trim() || null }).then((done) => {
                            if (done) {
                                setContinuing(false);
                                setText('');
                            }
                        });
                    }}
                >
                    <textarea
                        aria-label={t('plan.continue_placeholder')}
                        placeholder={t('plan.continue_placeholder')}
                        value={text}
                        rows={2}
                        maxLength={8000}
                        autoFocus
                        onChange={(event) => setText(event.target.value)}
                        className="w-full rounded-lg border border-line bg-panel px-3 py-2 text-sm focus:border-accent focus:outline-none"
                    />
                    <div className="flex items-center gap-2">
                        <button
                            type="submit"
                            disabled={busy}
                            aria-busy={busy}
                            title={t('plan.continue_send')}
                            className={primary}
                        >
                            {busy ? t('plan.busy') : t('plan.continue_send')}
                        </button>
                        <button
                            type="button"
                            disabled={busy}
                            onClick={() => setContinuing(false)}
                            className={secondary}
                        >
                            {t('common.cancel')}
                        </button>
                    </div>
                </form>
            )}
        </div>
    );
}
