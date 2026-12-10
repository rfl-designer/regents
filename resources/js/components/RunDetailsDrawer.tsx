import { Link, useHttp, usePage } from '@inertiajs/react';
import { type ReactNode, useEffect, useRef, useState } from 'react';

import { drawerClass } from '@/components/AgentFormParts';
import CliChip from '@/components/CliChip';
import { CheckIcon, CopyIcon } from '@/components/Icons';
import RunRetryButton from '@/components/RunRetryButton';
import RunStatusChip from '@/components/RunStatusChip';
import { formatDate, formatNumber, useI18n } from '@/lib/i18n';
import { durationSeconds, runDetailsText, TRIGGER_KEY } from '@/lib/runDetails';
import { knownZone } from '@/lib/routines';
import type { RunDetails, RunStatus } from '@/types/runs';
import type { Shell } from '@/types/shell';

type Props = {
    /** The `Run` in its conversation: `<channel>/runs/<run>`. Only a reader of the conversation gets an answer. */
    url: string;
    /** The zone of the `Workspace`, in which the times read. */
    timeZone: string;
    /** The page of the `Agent`, where its `Budget` and its model change. */
    agentHref?: string;
    onClose: () => void;
};

/** The `Run`s that "Reexecutar" retries: the ones that did not complete. */
const RETRYABLE: RunStatus[] = ['failed', 'interrupted', 'stopped'];

/** "Copiado" lasts this long, in milliseconds, before the button says "Copiar detalhes" again. */
const COPIED_FOR = 2000;

const PRIMARY =
    'flex min-h-11 items-center rounded-lg bg-accent px-4 text-sm font-medium text-on-accent transition-colors duration-200 ease-ui hover:bg-accent/85 disabled:cursor-progress disabled:opacity-60';
const SECONDARY =
    'flex min-h-11 items-center gap-1.5 rounded-lg border border-line px-4 text-sm font-medium transition-colors duration-200 ease-ui hover:bg-canvas';

function Group({ title, children }: { title: string; children: ReactNode }) {
    return (
        <section className="flex flex-col gap-2">
            <h3 className="text-xs font-medium tracking-wide text-muted uppercase">{title}</h3>
            <dl className="grid grid-cols-[minmax(0,7.5rem)_minmax(0,1fr)] gap-x-4 gap-y-1.5 text-sm">{children}</dl>
        </section>
    );
}

/** The shape of the panel while the `Run` loads: the chips, the reason and one group. */
function Skeleton() {
    return (
        <div aria-hidden="true" className="flex animate-pulse flex-col gap-3">
            <div className="flex gap-2">
                <span className="h-5 w-16 rounded-full bg-line" />
                <span className="h-5 w-20 rounded-full bg-line" />
            </div>
            <span className="h-14 rounded-lg bg-line" />
            <span className="h-24 rounded-lg bg-line" />
        </div>
    );
}

function Row({ label, children }: { label: string; children: ReactNode }) {
    return (
        <>
            <dt className="text-muted">{label}</dt>
            <dd className="min-w-0 break-words tabular-nums">{children}</dd>
        </>
    );
}

/** The "Detalhes do `Run`" panel of a `Message` of an `Agent`: the trigger, the `Device`, the CLI, the times, the tokens and
 * the end of the `stderr`, which only the readers of the conversation get. */
export default function RunDetailsDrawer({ url, timeZone, agentHref, onClose }: Props) {
    const { t, locale } = useI18n();
    const { shell } = usePage<{ shell: Shell }>().props;
    const dialog = useRef<HTMLDialogElement>(null);
    const http = useHttp<object, { run: RunDetails }>();
    const [run, setRun] = useState<RunDetails | null>(null);
    const [unavailable, setUnavailable] = useState(false);
    const [copy, setCopy] = useState<'idle' | 'copied' | 'failed'>('idle');

    useEffect(() => {
        dialog.current?.showModal();
        void http.get(url).then((response) => {
            if (response) {
                setRun(response.run);
            } else {
                setUnavailable(true);
            }
        });
    }, [url]);

    useEffect(() => {
        if (copy !== 'copied') {
            return;
        }
        const timer = window.setTimeout(() => setCopy('idle'), COPIED_FOR);

        return () => window.clearTimeout(timer);
    }, [copy]);

    const zone = knownZone(timeZone);
    const when = (moment: string) =>
        formatDate(locale, moment, { dateStyle: 'short', timeStyle: 'medium', timeZone: zone });
    const seconds = run ? durationSeconds(run) : null;
    const budgetStop = run?.cause === 'budget' && agentHref !== undefined;

    const copyDetails = async () => {
        if (!run) {
            return;
        }
        try {
            await navigator.clipboard.writeText(runDetailsText(locale, run, zone));
            setCopy('copied');
        } catch {
            setCopy('failed');
        }
    };

    return (
        <dialog ref={dialog} aria-labelledby="run-details-title" onClose={onClose} className={drawerClass}>
            <div className="flex flex-col gap-5">
                <div className="flex items-center justify-between gap-2">
                    <h2 id="run-details-title" className="min-w-0 font-display text-lg font-semibold">
                        {t('run.details_title')}
                    </h2>
                    <button
                        type="button"
                        onClick={() => dialog.current?.close()}
                        className="min-h-11 shrink-0 rounded-lg px-3 text-sm text-muted transition-colors duration-200 ease-ui hover:bg-canvas hover:text-ink"
                    >
                        {t('common.close')}
                    </button>
                </div>
                {run === null ? (
                    unavailable ? (
                        <p role="alert" className="text-sm text-danger">
                            {t('run.details_unavailable')}
                        </p>
                    ) : (
                        <Skeleton />
                    )
                ) : (
                    <>
                        <div className="flex flex-col gap-3">
                            <div className="flex flex-wrap items-center gap-2 text-sm">
                                <RunStatusChip status={run.status} />
                                <CliChip cli={run.cli} />
                            </div>
                            {run.error ? (
                                <p className="rounded-lg border border-danger/30 bg-danger/10 px-3 py-2 text-sm break-words text-danger">
                                    <span className="font-medium">{t('run.error')}: </span>
                                    {run.error}
                                </p>
                            ) : (
                                run.cause === 'budget' && (
                                    <p className="rounded-lg border border-danger/30 bg-danger/10 px-3 py-2 text-sm font-medium text-danger">
                                        {t('run.footer_tokens', {
                                            end: t('run.budget_exhausted'),
                                            total: formatNumber(
                                                locale,
                                                run.tokens.input + run.tokens.cache_write + run.tokens.output,
                                            ),
                                        })}
                                    </p>
                                )
                            )}
                            <div className="flex flex-col gap-1">
                                <h3 className="text-sm font-medium">{t('run.stderr')}</h3>
                                {run.stderr ? (
                                    <pre className="max-h-80 overflow-auto rounded-lg border border-line bg-canvas p-3 font-mono text-xs break-words whitespace-pre-wrap">
                                        {run.stderr}
                                    </pre>
                                ) : (
                                    <p className="text-sm text-muted">{t('run.no_stderr')}</p>
                                )}
                            </div>
                        </div>
                        <Group title={t('run.section_run')}>
                            <Row label={t('run.trigger')}>{t(TRIGGER_KEY[run.trigger])}</Row>
                            <Row label={t('run.device')}>{run.device_name}</Row>
                            <Row label={t('run.model')}>{run.model ?? '—'}</Row>
                            <Row label={t('run.exit_code')}>{run.exit_code ?? '—'}</Row>
                        </Group>
                        <Group title={t('run.section_times')}>
                            <Row label={t('run.triggered')}>{when(run.triggered_at)}</Row>
                            <Row label={t('run.started')}>{run.started_at ? when(run.started_at) : '—'}</Row>
                            <Row label={t('run.finished')}>{run.finished_at ? when(run.finished_at) : '—'}</Row>
                            <Row label={t('run.duration')}>
                                {seconds === null ? '—' : t('run.duration_seconds', { seconds })}
                            </Row>
                        </Group>
                        <Group title={t('run.section_tokens')}>
                            <Row label={t('run.tokens_input')}>{formatNumber(locale, run.tokens.input)}</Row>
                            <Row label={t('run.tokens_output')}>{formatNumber(locale, run.tokens.output)}</Row>
                            <Row label={t('run.tokens_cache_write')}>
                                {formatNumber(locale, run.tokens.cache_write)}
                            </Row>
                            <Row label={t('run.tokens_cache_read')}>{formatNumber(locale, run.tokens.cache_read)}</Row>
                        </Group>
                        {(RETRYABLE.includes(run.status) || shell.run_copy || agentHref) && (
                            <div className="sticky -bottom-5 -mx-5 flex flex-col gap-2 border-t border-line bg-panel px-5 py-3">
                                <div className="flex flex-wrap items-center gap-2">
                                    {budgetStop && (
                                        <Link href={`${agentHref}#budget`} className={PRIMARY}>
                                            {t('run.adjust_budget')}
                                        </Link>
                                    )}
                                    {RETRYABLE.includes(run.status) && (
                                        <RunRetryButton
                                            url={`${url}/retries`}
                                            className={budgetStop ? SECONDARY : PRIMARY}
                                            onQueued={() => dialog.current?.close()}
                                        />
                                    )}
                                    {shell.run_copy && (
                                        <button type="button" onClick={copyDetails} className={SECONDARY}>
                                            {copy === 'copied' ? <CheckIcon /> : <CopyIcon />}
                                            {copy === 'copied' ? t('run.copied') : t('run.copy')}
                                        </button>
                                    )}
                                    {agentHref && !budgetStop && (
                                        <Link
                                            href={agentHref}
                                            className="flex min-h-11 items-center text-sm text-accent underline decoration-accent/40 transition-colors duration-200 ease-ui hover:decoration-accent"
                                        >
                                            {t('run.edit_agent')}
                                        </Link>
                                    )}
                                </div>
                                {copy === 'failed' && (
                                    <p role="status" className="text-sm break-words text-danger">
                                        {t('run.copy_failed')}
                                    </p>
                                )}
                            </div>
                        )}
                    </>
                )}
            </div>
        </dialog>
    );
}
