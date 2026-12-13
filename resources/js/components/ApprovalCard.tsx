import { useHttp, usePage } from '@inertiajs/react';
import { useEffect, useRef, useState } from 'react';

import Preview from '@/components/Preview';
import { approvalStore } from '@/hooks/useApprovals';
import { URGENT_MINUTES, shortHost, shortRoot, specificReason } from '@/lib/approvals';
import { useAgentCli } from '@/lib/clis';
import { formatDate, type Locale, translate, type Translate, useI18n } from '@/lib/i18n';
import { toolKind, toolName } from '@/lib/tools';
import type { ApprovalAction, ApprovalPayload } from '@/types/approvals';
import type { Shell } from '@/types/shell';

const MAX_REASON = 1000;

function asText(input: unknown): string {
    return typeof input === 'string' ? input : (JSON.stringify(input, null, 2) ?? '');
}

/** A gateway tool reads `server__tool`; the ones the CLI runs on the `Device` read `mcp__server__tool` or a bare name. */
function runsOnServer(action: ApprovalAction): boolean {
    return action.kind === 'tool' && action.name.includes('__') && !action.name.startsWith('mcp__');
}

export function title(action: ApprovalAction, t: Translate): string {
    switch (action.kind) {
        case 'command':
            return t('tool.command');
        case 'edit':
            return t('tool.edit');
        case 'tool': {
            const kind = toolKind(action.name);

            return kind ? t(kind) : t('approval.tool', { name: toolName(action.name, t) });
        }
    }
}

/** The file of a read or search of agy (`Path`) or claude (`file_path`), when the input names one. */
function toolPath(input: unknown): string | null {
    const fields = typeof input === 'object' && input !== null ? (input as Record<string, unknown>) : {};
    const found = ['Path', 'AbsolutePath', 'TargetFile', 'file_path', 'path'].map((field) => fields[field]);

    return (found.find((value) => typeof value === 'string') as string | undefined) ?? null;
}

/** The path as seen from the Raiz, which the card names on the line above. */
function fromRoot(path: string, root: string): string {
    const base = root.endsWith('/') ? root : `${root}/`;

    return path.startsWith(base) ? path.slice(base.length) : path;
}

/** The diff without the `---`/`+++` pair of each file and the "no newline" notes: a patch of many files keeps one
 * title line per file. */
export function compactDiff(diff: string, root: string): string {
    const lines = diff.split('\n');
    const header = (index: number) => lines[index]?.startsWith('--- ') && lines[index + 1]?.startsWith('+++ ');
    const files = lines.filter((_, index) => header(index)).length;

    return lines
        .flatMap((line, index) => {
            if (header(index) || line.startsWith('\\ No newline')) {
                return [];
            }
            if (header(index - 1)) {
                return files > 1 ? [`▸ ${fromRoot(line.slice(4).trim(), root)}`] : [];
            }

            return [line];
        })
        .join('\n');
}

function Content({ action, root, pending }: { action: ApprovalAction; root: string; pending: boolean }) {
    const { t } = useI18n();

    switch (action.kind) {
        case 'command':
            return (
                <div className="mt-2 rounded-md border border-line bg-canvas px-2.5 py-2">
                    <Preview
                        text={action.command}
                        className={`font-mono ${pending ? 'text-sm font-medium sm:text-base' : 'text-sm'}`}
                    />
                </div>
            );
        case 'edit':
            return (
                <>
                    <p className="break-all font-mono text-xs">
                        {action.path
                            .split(', ')
                            .map((path) => fromRoot(path, root))
                            .join(', ')}
                    </p>
                    <Preview text={action.diff ? compactDiff(action.diff, root) : asText(action.input)} />
                </>
            );
        case 'tool': {
            const path = toolPath(action.input);

            return path ? (
                <p className="break-all font-mono text-xs">{fromRoot(path, root)}</p>
            ) : (
                <Preview label={t('approval.input')} text={asText(action.input)} />
            );
        }
    }
}

/** The start of what the `Agent` asks to do, in one line, with the paths seen from the Raiz. */
export function summary(action: ApprovalAction, root: string): string {
    switch (action.kind) {
        case 'command':
            return action.command;
        case 'edit':
            return action.path
                .split(', ')
                .map((path) => fromRoot(path, root))
                .join(', ');
        case 'tool': {
            const path = toolPath(action.input);

            return path ? fromRoot(path, root) : asText(action.input);
        }
    }
}

/** The reason of the CLI, unless it only repeats the file the card already names. */
function cliReason(approval: ApprovalPayload): string | null {
    const reason = specificReason(approval.cli_reason);
    if (!reason) {
        return null;
    }

    return summary(approval.action, approval.root).split(', ').includes(fromRoot(reason, approval.root))
        ? null
        : reason;
}

/** The seconds left until `expiresAt`, once a second; only the card that shows it renders again. */
export function useSecondsLeft(expiresAt: string, active: boolean): number {
    const left = () => Math.max(0, Math.ceil((new Date(expiresAt).getTime() - Date.now()) / 1000));
    const [seconds, setSeconds] = useState(left);

    useEffect(() => {
        if (!active) {
            return;
        }
        setSeconds(left());
        const timer = setInterval(() => setSeconds(left()), 1000);

        return () => clearInterval(timer);
    }, [expiresAt, active]);

    return seconds;
}

export function clock(seconds: number): string {
    const minutes = String(Math.floor(seconds / 60)).padStart(2, '0');

    return `${minutes}:${String(seconds % 60).padStart(2, '0')}`;
}

function outcome(approval: ApprovalPayload, locale: Locale): string {
    const t: Translate = (key, params) => translate(locale, key, params);
    const at = approval.decided_at
        ? formatDate(locale, approval.decided_at, { hour: '2-digit', minute: '2-digit' })
        : '';
    const when = at ? ` ${t('approval.at', { time: at })}` : '';
    const name = approval.decided_by ?? '';

    switch (approval.state) {
        case 'approved':
            return `${t(approval.scope === 'run' ? 'approval.approved_run' : 'approval.approved', { name })}${when}`;
        case 'rejected':
            return `${t('approval.rejected', { name })}${when}${approval.rejection_reason ? ` — ${approval.rejection_reason}` : ''}`;
        case 'expired':
            return `${t('approval.expired')}${when}`;
        default:
            return t('approval.canceled');
    }
}

const BUTTON = 'min-h-11 w-full rounded-lg border border-line px-3 py-1 text-sm hover:bg-canvas disabled:opacity-60';
const FLASH_MS = 1300;

/** Brings the card of an `ApprovalRequest` into view with a short ring, for a link that ends in `#approval-<id>`. */
export function flashApproval(id: number) {
    const card = document.getElementById(`approval-${id}`);
    if (!card) {
        return;
    }
    card.scrollIntoView({ block: 'center' });
    // A keyboard or a screen reader goes on from the card, not from the top of the page.
    card.focus({ preventScroll: true });
    card.classList.remove('approval-flash');
    void card.offsetWidth;
    card.classList.add('approval-flash');
    setTimeout(() => card.classList.remove('approval-flash'), FLASH_MS);
}

/** The `ApprovalRequest` of a tool call: what the `Agent` asks to do and, while it waits, who may answer. */
export default function ApprovalCard({
    approval,
    onDecided,
}: {
    approval: ApprovalPayload;
    onDecided?: (approval: ApprovalPayload) => void;
}) {
    const { t, locale } = useI18n();
    const { shell } = usePage<{ shell: Shell }>().props;
    const http = useHttp<{ decision: string; reason: string | null }, { approval: ApprovalPayload }>();
    const [rejecting, setRejecting] = useState(false);
    const [reason, setReason] = useState('');
    const reasonField = useRef<HTMLTextAreaElement>(null);
    const [failed, setFailed] = useState(false);
    const pending = approval.state === 'pending';
    const seconds = useSecondsLeft(approval.expires_at, pending);
    const cli = useAgentCli(approval.agent.id);
    const reasonOfCli = cliReason(approval);
    const urgent = seconds <= URGENT_MINUTES * 60;

    // A link from "Atenção imediata" ends in `#approval-<id>`: the card scrolls into view once it exists.
    useEffect(() => {
        const target = `#approval-${approval.id}`;
        const show = () => window.location.hash === target && flashApproval(approval.id);
        const timer = setTimeout(show, 50);
        window.addEventListener('hashchange', show);

        return () => {
            clearTimeout(timer);
            window.removeEventListener('hashchange', show);
        };
    }, [approval.id]);

    useEffect(() => {
        if (rejecting) {
            reasonField.current?.focus();
        }
    }, [rejecting]);

    useEffect(() => {
        if (!failed) {
            return;
        }
        const timer = setTimeout(() => setFailed(false), 4000);

        return () => clearTimeout(timer);
    }, [failed]);

    const send = (decision: string, reason: string | null) => {
        http.transform(() => ({ decision, reason }));
        const fail = () => setFailed(true);
        http.post(`/workspaces/${shell.workspace.id}/approvals/${approval.id}/decision`).then((response) => {
            if (!response) {
                return fail();
            }
            approvalStore.apply(response.approval);
            onDecided?.(response.approval);
        }, fail);
    };

    return (
        <section
            id={`approval-${approval.id}`}
            tabIndex={-1}
            aria-label={title(approval.action, t)}
            className={`my-1 scroll-mt-4 rounded-lg border p-3 outline-none text-sm ${pending ? 'border-(--warn-border) bg-(--warn-bg)' : 'border-line bg-panel'}`}
        >
            <div className="flex items-baseline justify-between gap-3">
                <p className="font-medium">{title(approval.action, t)}</p>
                {pending && (
                    <p
                        className={`shrink-0 text-xs tabular-nums ${urgent ? 'rounded-full bg-(--warn-badge-bg) px-2 py-0.5 font-medium text-(--warn-fg)' : 'text-(--warn-fg)'}`}
                    >
                        {t('approval.expires', { clock: clock(seconds) })}
                    </p>
                )}
            </div>
            <p className="text-xs break-words text-muted" title={`${approval.device_name} · ${approval.root}`}>
                {runsOnServer(approval.action)
                    ? t('approval.gateway')
                    : `${shortHost(approval.device_name)} · ${shortRoot(approval.root)}`}
            </p>
            <Content action={approval.action} root={approval.root} pending={pending} />
            {reasonOfCli && <p className="mt-1 text-xs text-muted">{reasonOfCli}</p>}
            {!pending && (
                <p className={`mt-2 text-xs ${approval.state === 'rejected' ? 'text-danger' : 'text-muted'}`}>
                    {outcome(approval, locale)}
                </p>
            )}
            {pending && (
                <>
                    {approval.can_decide ? (
                        <div className="mt-3 flex flex-col gap-2 sm:max-w-md">
                            {rejecting ? (
                                <div className="flex flex-col gap-2">
                                    <textarea
                                        ref={reasonField}
                                        value={reason}
                                        onChange={(event) => setReason(event.target.value)}
                                        maxLength={MAX_REASON}
                                        aria-label={t('approval.reason')}
                                        placeholder={t('approval.reason')}
                                        className="field-sizing-content min-h-11 resize-none rounded-lg border border-line bg-panel px-3 py-2.5 text-sm outline-none focus:border-accent"
                                    />
                                    {cli && cli !== 'claude' && (
                                        <p className="text-xs text-muted">{t('approval.cli_no_reason', { cli })}</p>
                                    )}
                                    <div className="grid grid-cols-2 gap-2">
                                        <button
                                            type="button"
                                            onClick={() => setRejecting(false)}
                                            disabled={http.processing}
                                            className={BUTTON}
                                        >
                                            {t('common.cancel')}
                                        </button>
                                        <button
                                            type="button"
                                            onClick={() => send('reject', reason.trim() === '' ? null : reason.trim())}
                                            disabled={http.processing}
                                            className={BUTTON}
                                        >
                                            {t('approval.confirm_reject')}
                                        </button>
                                    </div>
                                </div>
                            ) : (
                                <>
                                    <button
                                        type="button"
                                        onClick={() => send('approve_once', null)}
                                        disabled={http.processing}
                                        className="min-h-11 w-full rounded-lg bg-accent px-4 text-sm font-medium text-on-accent press disabled:opacity-60"
                                    >
                                        {t('approval.approve')}
                                    </button>
                                    <div className="grid grid-cols-2 items-start gap-2">
                                        {approval.session_rules.length > 0 && (
                                            <button
                                                type="button"
                                                onClick={() => send('approve_run', null)}
                                                disabled={http.processing}
                                                aria-describedby={`approval-${approval.id}-scope`}
                                                className={BUTTON}
                                            >
                                                {t('approval.approve_run')}
                                            </button>
                                        )}
                                        <button
                                            type="button"
                                            onClick={() => setRejecting(true)}
                                            disabled={http.processing}
                                            className={`${BUTTON} ${approval.session_rules.length > 0 ? '' : 'col-span-2'}`}
                                        >
                                            {t('approval.reject')}
                                        </button>
                                        {approval.session_rules.length > 0 && (
                                            <p
                                                id={`approval-${approval.id}-scope`}
                                                className="col-span-2 break-words text-xs text-muted"
                                            >
                                                {t('approval.permits', {
                                                    tools: approval.session_rules
                                                        .map((rule) => toolName(rule, t))
                                                        .join(', '),
                                                })}
                                            </p>
                                        )}
                                    </div>
                                </>
                            )}
                        </div>
                    ) : (
                        <p className="mt-2 text-xs text-muted">
                            {t('approval.waiting', { name: approval.owner_name })}
                        </p>
                    )}
                    {failed && (
                        <p role="alert" className="mt-1 text-xs text-danger">
                            {t('approval.failed')}
                        </p>
                    )}
                </>
            )}
        </section>
    );
}
