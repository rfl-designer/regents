import { useState } from 'react';

import { CheckIcon, ChevronIcon } from '@/components/Icons';

import { type Key, useI18n } from '@/lib/i18n';
import { holdUnsaved, onFrontier, planAction, roundLocked, sendDraft, useRoundLocked, writing } from '@/lib/plan';
import type { DecisionNode, NodeKind, Plan } from '@/types/board';

export const KIND_LABELS: Record<NodeKind, Key> = {
    question: 'plan.kind_question',
    research: 'plan.kind_research',
    interview: 'plan.kind_interview',
    task: 'plan.kind_task',
};

/** A node a `Member` answers once the decisions before it settle. The `Agent` resolves `research` and `interview`. */
function waitsForDecisions(node: DecisionNode, nodes: DecisionNode[]): boolean {
    return (
        node.situation === 'open' && node.kind !== 'research' && node.kind !== 'interview' && !onFrontier(node, nodes)
    );
}

const field =
    'w-full rounded-lg border border-line bg-panel px-3 py-2 text-sm text-ink placeholder:text-muted focus:border-accent focus:outline-none';
const quiet =
    'flex min-h-11 shrink-0 items-center rounded-lg px-3 text-sm whitespace-nowrap text-muted press active:bg-ink/5 active:text-ink pointer-fine:hover:bg-ink/5 pointer-fine:hover:text-ink';

type Props = {
    node: DecisionNode;
    /** Every node of the `Quadro`: the card reads here what its node waits for. */
    nodes: DecisionNode[];
    /** The node takes an answer now: it is on the Fronteira and the `Quadro` is open. */
    answerable: boolean;
    /** A `Member` may ask a `Dúvida` here. */
    askable: boolean;
    depth: number;
    /** The node became `settled` just now: its mark gets the motion of a decision. */
    fresh?: boolean;
    planUrl: string;
    onPlan: (plan: Plan) => void;
    onError: (message: string) => void;
};

/** One node of the `Quadro`: the question, its options and consequences, the answer field and the `Dúvida`s. */
export default function PlanNodeCard({
    node,
    nodes,
    answerable,
    askable,
    depth,
    fresh = false,
    planUrl,
    onPlan,
    onError,
}: Props) {
    const { t } = useI18n();
    const [option, setOption] = useState(node.draft?.option ?? null);
    const [text, setText] = useState(node.draft?.text ?? '');
    const [typing, setTyping] = useState(false);
    const settled = node.situation === 'settled';
    const [failed, setFailed] = useState<string | null>(null);
    const [again, setAgain] = useState(false);
    // A ticket answered in an earlier round stays open for the Agent; a new answer is a choice, not the default.
    const sentBefore = !settled && node.answered_round !== null && node.draft === null && !again;
    // The card stays mounted across saves (focus stays where it is); a draft that changed on the server comes in here.
    const saved = `${node.draft?.option ?? ''}\n${node.draft?.text ?? ''}`;
    const [seen, setSeen] = useState(saved);
    if (seen !== saved) {
        setSeen(saved);
        setOption(node.draft?.option ?? null);
        if (!typing) {
            setText(node.draft?.text ?? '');
        }
    }
    const [asking, setAsking] = useState(false);
    const [doubt, setDoubt] = useState('');
    const nodeUrl = `${planUrl}/nodes/${node.id}`;
    const locked = useRoundLocked(planUrl);
    const discarded = node.situation === 'discarded';

    const act = (url: string, method: 'POST' | 'PUT' | 'DELETE', body?: Record<string, unknown>) =>
        planAction(url, method, body).then((outcome) => {
            if ('plan' in outcome) {
                onPlan(outcome.plan);
                return true;
            }
            onError(outcome.error);
            return false;
        });
    const saveDraft = (nextOption: string | null, nextText: string): Promise<boolean> => {
        holdUnsaved(planUrl, node.id, null);
        const clear = nextOption === null && nextText.trim() === '';
        if (clear && !node.draft && !writing(node.id)) {
            return Promise.resolve(true);
        }

        return sendDraft(planUrl, node.id, () =>
            (clear
                ? planAction(`${nodeUrl}/draft`, 'DELETE')
                : planAction(`${nodeUrl}/draft`, 'PUT', { option: nextOption, text: nextText.trim() || null })
            ).then((outcome) => {
                if ('plan' in outcome) {
                    setFailed(null);
                    onPlan(outcome.plan);
                    return true;
                }
                setFailed(outcome.error);
                return false;
            }),
        );
    };
    const chosen = node.options.find((item) => item.key === node.answer_option);

    return (
        <article
            aria-label={node.title}
            data-node={node.id}
            className={`rounded-xl border bg-panel p-3 wrap-anywhere transition-colors duration-200 ease-ui ${answerable ? 'border-accent/50' : 'border-line'} ${discarded ? 'opacity-55' : ''} ${depth > 0 ? 'ml-5' : ''}`}
        >
            <div className="flex items-center gap-2 text-xs text-muted">
                <span className="shrink-0 rounded-full bg-ink/5 px-2 leading-5 font-medium whitespace-nowrap">
                    {t(KIND_LABELS[node.kind])}
                </span>
                {settled && (
                    <span className={`flex items-center gap-1 font-medium text-accent ${fresh ? 'plan-decided' : ''}`}>
                        <CheckIcon />
                        {t('plan.decided')}
                    </span>
                )}
                {!settled && node.answered_round !== null && (
                    <span className="flex items-center gap-1 font-medium text-accent">
                        <CheckIcon />
                        {t('plan.sent_in', { round: node.answered_round })}
                    </span>
                )}
                {waitsForDecisions(node, nodes) && <span>{t('plan.waiting')}</span>}
            </div>
            <h4 className={`mt-1 font-display text-[15px] font-semibold ${discarded ? 'line-through' : ''}`}>
                {node.title}
            </h4>
            {node.question && <p className="mt-1 text-sm whitespace-pre-wrap">{node.question}</p>}
            {discarded && node.reason && (
                <p className="mt-1 text-sm text-muted">{t('plan.discarded', { reason: node.reason })}</p>
            )}

            {(node.answer_option || node.answer_text) && (
                <p className="mt-2 rounded-lg bg-canvas px-2 py-1.5 text-sm">
                    → {chosen ? `${chosen.key} (${chosen.label})` : ''}
                    {chosen && node.answer_text ? '. ' : ''}
                    {node.answer_text}
                    {node.answered_by && node.answered_round !== null && (
                        <span className="block text-xs text-muted">
                            {t('plan.answered_by', { name: node.answered_by.name, round: node.answered_round })}
                        </span>
                    )}
                </p>
            )}
            {node.options.length > 0 && !answerable && !settled && (
                <ul className="mt-2 flex flex-col gap-1.5">
                    {node.options.map((item) => (
                        <li
                            key={item.key}
                            className={`rounded-lg px-2 py-1 text-sm ${settled && item.key === node.answer_option ? 'bg-accent/10' : ''}`}
                        >
                            <span className="font-semibold">{item.key}.</span> {item.label}
                            {item.key === node.recommended && (
                                <span className="ml-2 text-xs whitespace-nowrap text-accent">
                                    {t('plan.recommended')}
                                </span>
                            )}
                            {item.consequence && <span className="block text-xs text-muted">{item.consequence}</span>}
                        </li>
                    ))}
                </ul>
            )}
            {node.options.length > 0 && settled && (
                <details className="group mt-1 text-sm">
                    <summary className="flex min-h-11 cursor-pointer list-none items-center gap-1 rounded-lg text-muted focus-visible:ring-2 focus-visible:ring-accent/40 focus-visible:outline-none pointer-fine:hover:text-ink [&::-webkit-details-marker]:hidden">
                        <span className="transition-[rotate] duration-150 ease-ui motion-reduce:transition-none group-open:rotate-90">
                            <ChevronIcon />
                        </span>
                        {t('plan.see_options')}
                    </summary>
                    <ul className="mt-2 flex flex-col gap-1.5">
                        {node.options.map((item) => (
                            <li
                                key={item.key}
                                className={`rounded-lg px-2 py-1 text-sm ${settled && item.key === node.answer_option ? 'bg-accent/10' : ''}`}
                            >
                                <span className="font-semibold">{item.key}.</span> {item.label}
                                {item.key === node.recommended && (
                                    <span className="ml-2 text-xs whitespace-nowrap text-accent">
                                        {t('plan.recommended')}
                                    </span>
                                )}
                                {item.consequence && (
                                    <span className="block text-xs text-muted">{item.consequence}</span>
                                )}
                            </li>
                        ))}
                    </ul>
                </details>
            )}

            {answerable && sentBefore && (
                <button
                    type="button"
                    disabled={locked}
                    onClick={() => setAgain(true)}
                    className={`${quiet} mt-1 -ml-3`}
                >
                    {t('plan.answer_again')}
                </button>
            )}
            {answerable && !sentBefore && (
                <fieldset disabled={locked} className="mt-2 flex min-w-0 flex-col gap-1.5 disabled:opacity-60">
                    <legend className="sr-only">{node.title}</legend>
                    {node.options.map((item) => (
                        <label
                            key={item.key}
                            className="flex min-h-11 cursor-pointer items-start gap-2 rounded-lg px-2 py-1.5 text-sm transition-colors duration-150 ease-ui has-checked:bg-accent/10 has-focus-visible:ring-2 has-focus-visible:ring-accent/40 active:bg-ink/5 pointer-fine:hover:bg-ink/5"
                        >
                            <input
                                type="radio"
                                name={`node-${node.id}`}
                                value={item.key}
                                checked={option === item.key}
                                onChange={() => {
                                    setOption(item.key);
                                    void saveDraft(item.key, text);
                                }}
                                className="mt-1 accent-(--accent)"
                            />
                            <span className="min-w-0">
                                <span className="font-semibold">{item.key}.</span> {item.label}
                                {item.key === node.recommended && (
                                    <span className="ml-2 text-xs whitespace-nowrap text-accent">
                                        {t('plan.recommended')}
                                    </span>
                                )}
                                {item.consequence && (
                                    <span className="block text-xs text-muted">{item.consequence}</span>
                                )}
                            </span>
                        </label>
                    ))}
                    <textarea
                        aria-label={t('plan.answer_placeholder')}
                        placeholder={t('plan.answer_placeholder')}
                        value={text}
                        rows={2}
                        maxLength={8000}
                        onChange={(event) => {
                            const typed = event.target.value;
                            setText(typed);
                            holdUnsaved(
                                planUrl,
                                node.id,
                                typed.trim() !== (node.draft?.text ?? '') ? () => saveDraft(option, typed) : null,
                            );
                        }}
                        onFocus={() => setTyping(true)}
                        onBlur={() => {
                            setTyping(false);
                            if (!roundLocked(planUrl) && text.trim() !== (node.draft?.text ?? '')) {
                                void saveDraft(option, text);
                            }
                        }}
                        className={field}
                    />
                    {failed && (
                        <div role="alert" className="flex flex-wrap items-center gap-x-2 text-sm text-danger">
                            <p className="min-w-0 flex-1 basis-48">{t('plan.not_saved', { error: failed })}</p>
                            <button
                                type="button"
                                onClick={() => void saveDraft(option, text)}
                                className={`${quiet} text-danger`}
                            >
                                {t('plan.save_again')}
                            </button>
                        </div>
                    )}
                    <div className="flex items-center gap-2 text-xs text-muted">
                        {node.draft && (
                            <span title={node.draft.member.name} className="min-w-0 flex-1 truncate">
                                {t('plan.draft_by', { name: node.draft.member.name })}
                            </span>
                        )}
                        {(node.draft || option || text) && (
                            <button
                                type="button"
                                onClick={() => {
                                    setOption(null);
                                    setText('');
                                    void saveDraft(null, '');
                                }}
                                className={`${quiet} ml-auto`}
                            >
                                {t('plan.clear')}
                            </button>
                        )}
                    </div>
                </fieldset>
            )}

            {node.resolution && (
                <p className="mt-2 text-sm">
                    <span className="font-semibold">{t('plan.resolution')}:</span> {node.resolution}
                </p>
            )}

            {(node.doubts ?? []).length > 0 && (
                <ul className="mt-2 flex flex-col gap-1 border-l-2 border-line pl-2">
                    {(node.doubts ?? []).map((item) => (
                        <li key={item.id} className={`text-sm ${item.from_agent ? 'text-ink' : 'text-muted'}`}>
                            <span className="font-medium">{item.author}:</span> {item.text}
                        </li>
                    ))}
                </ul>
            )}
            {askable &&
                (asking ? (
                    <form
                        className="mt-2 flex flex-col gap-1.5"
                        onSubmit={(event) => {
                            event.preventDefault();
                            void act(`${nodeUrl}/doubts`, 'POST', { text: doubt }).then((sent) => {
                                if (sent) {
                                    setDoubt('');
                                    setAsking(false);
                                }
                            });
                        }}
                    >
                        <textarea
                            aria-label={t('plan.doubt_placeholder')}
                            placeholder={t('plan.doubt_placeholder')}
                            value={doubt}
                            rows={2}
                            maxLength={8000}
                            autoFocus
                            onChange={(event) => setDoubt(event.target.value)}
                            className={field}
                        />
                        <div className="flex justify-end gap-2">
                            <button type="button" onClick={() => setAsking(false)} className={quiet}>
                                {t('common.cancel')}
                            </button>
                            <button
                                type="submit"
                                disabled={doubt.trim() === ''}
                                className="min-h-11 rounded-lg border border-line px-3 text-sm font-semibold whitespace-nowrap press disabled:opacity-50"
                            >
                                {t('plan.doubt_send')}
                            </button>
                        </div>
                    </form>
                ) : (
                    <button type="button" onClick={() => setAsking(true)} className={`${quiet} mt-1 -ml-3`}>
                        {t('plan.doubt')}
                    </button>
                ))}
        </article>
    );
}
