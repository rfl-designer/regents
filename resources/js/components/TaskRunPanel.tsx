import { useHttp } from '@inertiajs/react';
import { Fragment, useEffect, useState } from 'react';

import { askedOf, PartView, ringOf, statusLine } from '@/components/AgentMessage';
import AgentAvatar from '@/components/AgentAvatar';
import ApprovalCard from '@/components/ApprovalCard';
import CliChip from '@/components/CliChip';
import RunStatusChip from '@/components/RunStatusChip';
import { useApprovals } from '@/hooks/useApprovals';
import { useRunParts } from '@/hooks/useRunParts';
import { useI18n } from '@/lib/i18n';
import { elapsed } from '@/lib/runs';
import type { AgentAuthor, MessagePayload } from '@/types/messages';
import type { RunPayload } from '@/types/runs';

type Props = {
    message: MessagePayload & { run: RunPayload };
    author: AgentAuthor;
    runsUrl: string;
    onRun: (run: RunPayload) => void;
    onConversation: () => void;
};

/** The "Run" tab of a `Task` on a phone: the newest `Run` as a panel, with its reply, its plan and its steps apart. */
export default function TaskRunPanel({ message, author, runsUrl, onRun, onConversation }: Props) {
    const { t } = useI18n();
    const run = message.run;
    const parts = useRunParts(run.id, message.parts ?? []);
    const approvals = useApprovals(message.id, message.approvals ?? []);
    const http = useHttp<object, { run: RunPayload }>();
    const active = run.status === 'queued' || run.status === 'running';
    const [now, setNow] = useState(Date.now);

    useEffect(() => {
        if (!active) {
            return;
        }
        const timer = setInterval(() => setNow(Date.now()), 1000);

        return () => clearInterval(timer);
    }, [active]);

    const stop = () => void http.delete(`${runsUrl}/${run.id}`).then((response) => response && onRun(response.run));
    const plan = parts.findLast((part) => part.type === 'plan');
    const done = plan?.items.filter((item) => item.state === 'completed').length ?? 0;
    const pending = approvals.filter((approval) => approval.state === 'pending');
    const view = (index: number) => (
        <PartView
            part={parts[index]}
            ended={!active}
            stopped={run.status === 'stopped'}
            asked={askedOf(approvals, index)}
        />
    );
    const status = statusLine(run, t);

    return (
        <>
            <div className="min-h-0 flex-1 space-y-4 overflow-y-auto overscroll-contain px-4 py-3">
                <div className="flex items-center gap-3">
                    <span className={author.archived ? 'shrink-0 grayscale opacity-60' : 'shrink-0'}>
                        <AgentAvatar kit={author.kit} size={32} ring={ringOf(run)} agentId={author.agent_id} />
                    </span>
                    <div className="min-w-0 flex-1">
                        <p className="flex flex-wrap items-baseline gap-x-2 text-sm font-semibold">
                            <span className="min-w-0 break-words">{author.name}</span>{' '}
                            {run.cli && <CliChip cli={run.cli} />}
                        </p>
                        {status ? (
                            <p role="status" className="text-sm text-muted tabular-nums">
                                {status}
                                {run.started_at && ` · ${elapsed(run.started_at, now)}`}
                            </p>
                        ) : (
                            <RunStatusChip status={run.status} />
                        )}
                    </div>
                </div>
                {pending.map((approval) => (
                    <ApprovalCard key={approval.id} approval={approval} />
                ))}
                {parts.some((part) => part.type === 'text' && part.text !== '') && (
                    <section aria-label={t('task.reply')}>
                        {parts.map((part, index) =>
                            part.type === 'text' ? <Fragment key={index}>{view(index)}</Fragment> : null,
                        )}
                    </section>
                )}
                {plan && plan.items.length > 0 && (
                    <section>
                        <h3 className="text-xs font-semibold tracking-wide text-muted uppercase">
                            {t('task.plan_progress', { done, total: plan.items.length })}
                        </h3>
                        <div className="my-2 h-1 overflow-hidden rounded-full bg-line">
                            <div
                                className="h-full origin-left bg-accent transition-transform duration-200 ease-ui"
                                style={{ transform: `scaleX(${done / plan.items.length})` }}
                            />
                        </div>
                        <PartView part={plan} ended={!active} stopped={run.status === 'stopped'} />
                    </section>
                )}
                {parts.some((part) => part.type === 'tool') && (
                    <section>
                        <h3 className="text-xs font-semibold tracking-wide text-muted uppercase">{t('task.steps')}</h3>
                        {parts.map((part, index) =>
                            part.type === 'tool' ? <Fragment key={index}>{view(index)}</Fragment> : null,
                        )}
                    </section>
                )}
            </div>
            <div className="flex shrink-0 gap-2 border-t border-line px-4 py-3 pb-[max(0.75rem,env(safe-area-inset-bottom))]">
                {active && (
                    <button
                        type="button"
                        onClick={stop}
                        disabled={http.processing || run.stopping}
                        className="min-h-11 flex-1 rounded-lg border border-line px-3 text-sm font-medium text-danger transition-colors duration-200 ease-ui hover:bg-panel disabled:cursor-progress disabled:opacity-60"
                    >
                        {t('task.stop_run')}
                    </button>
                )}
                <button
                    type="button"
                    onClick={onConversation}
                    className="min-h-11 flex-1 rounded-lg bg-accent px-3 text-sm font-medium text-on-accent transition-colors duration-200 ease-ui hover:bg-accent/90"
                >
                    {t('task.answer')}
                </button>
            </div>
        </>
    );
}
