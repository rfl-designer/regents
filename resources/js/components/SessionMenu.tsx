import { useHttp } from '@inertiajs/react';
import { type ReactNode, useEffect, useRef, useState } from 'react';

import { MoreIcon } from '@/components/Icons';
import { useAgentCli } from '@/lib/clis';
import { useI18n } from '@/lib/i18n';
import { closeOnBackdrop } from '@/lib/dialogs';

export type SessionAgent = { id: number; name: string };

type Props = {
    /** The `/agents` URL of the conversation; "Reset" deletes `<url>/<agent id>/session`. */
    url: string;
    agents: SessionAgent[];
    /** The server says the `Session` is gone, so the list of `Agent`s is stale. */
    onMissing: () => void;
    /** Header actions that do not fit below `lg`: they show first in the menu, and only there. */
    children?: ReactNode;
    /** The action that takes the `Member` out, last in the menu and apart from the rest. */
    leave?: ReactNode;
};

function reasonOf(error: unknown, fallback: string): string {
    const data = (error as { response?: { data?: string } }).response?.data;
    try {
        return (JSON.parse(data ?? '') as { error?: string }).error ?? fallback;
    } catch {
        return fallback;
    }
}

/** The "⋯" menu of the header: resets the `Session` of an `Agent`, after the confirmation. */
export default function SessionMenu({ url, agents, onMissing, children, leave }: Props) {
    const { t } = useI18n();
    const dialog = useRef<HTMLDialogElement>(null);
    const [target, setTarget] = useState<SessionAgent | null>(null);
    const cli = useAgentCli(target?.id ?? 0);
    const [error, setError] = useState<string | null>(null);
    const http = useHttp<object, unknown>();
    const style =
        'flex min-h-11 w-full items-center rounded-lg px-2 text-left text-sm transition-colors duration-200 ease-ui hover:bg-canvas';

    useEffect(() => {
        if (target && !dialog.current?.open) {
            dialog.current?.showModal();
        }
    }, [target]);

    const choose = (agent: SessionAgent) => {
        document.getElementById('session-menu')?.hidePopover();
        setError(null);
        setTarget(agent);
    };

    const close = () => {
        dialog.current?.close();
        setTarget(null);
    };

    const reset = () => {
        if (!target) {
            return;
        }
        setError(null);
        http.delete(`${url}/${target.id}/session`).then(close, (failure: unknown) => {
            setError(reasonOf(failure, t('session.failed')));
            if ((failure as { response?: { status?: number } }).response?.status === 404) {
                onMissing();
            }
        });
    };

    return (
        <>
            <button
                type="button"
                popoverTarget="session-menu"
                aria-label={t('session.more_actions')}
                className={`flex min-h-11 min-w-11 items-center justify-center rounded-lg text-muted transition-colors duration-200 ease-ui hover:bg-canvas hover:text-ink ${agents.length === 0 ? 'roomy:hidden' : ''}`}
            >
                <MoreIcon />
            </button>
            <div
                id="session-menu"
                popover="auto"
                aria-label={t('session.more_actions')}
                className="inset-auto top-14 right-2 m-0 max-h-[calc(100dvh-4.5rem)] w-[min(18rem,calc(100vw-1rem))] overflow-y-auto rounded-xl border border-line bg-panel p-2 text-ink shadow-lg max-sm:inset-x-2 max-sm:w-auto"
            >
                {children && <div className="flex flex-col roomy:hidden">{children}</div>}
                {children && agents.length > 0 && <hr className="my-1 border-line roomy:hidden" />}
                {agents.length > 0 &&
                    agents.map((agent) => (
                        <button key={agent.id} type="button" onClick={() => choose(agent)} className={style}>
                            {t('session.reset_agent', { name: agent.name })}
                        </button>
                    ))}
                {leave && (
                    <div className="flex flex-col roomy:hidden">
                        <hr className="my-1 border-line" />
                        {leave}
                    </div>
                )}
            </div>
            <dialog
                ref={dialog}
                onClose={() => setTarget(null)}
                aria-labelledby="reset-session-title"
                {...closeOnBackdrop}
                className="m-auto w-[min(26rem,calc(100vw-2rem))] max-w-full rounded-xl border border-line bg-panel p-5 text-ink shadow-lg backdrop:bg-black/40"
            >
                <h2 id="reset-session-title" className="font-display text-lg font-semibold">
                    {t('session.reset_title', { name: target?.name ?? '' })}
                </h2>
                <p className="mt-2 text-sm text-muted">
                    {t('session.reset_body', { name: target?.name ?? '', cli: cli ?? 'CLI' })}
                </p>
                {error && (
                    <p role="alert" className="mt-2 text-sm text-danger">
                        {error}
                    </p>
                )}
                <div className="mt-4 flex justify-end gap-2">
                    <button
                        type="button"
                        onClick={close}
                        className="min-h-11 rounded-lg px-4 text-sm text-muted transition-colors duration-200 ease-ui hover:text-ink"
                    >
                        {t('common.cancel')}
                    </button>
                    <button
                        type="button"
                        onClick={reset}
                        disabled={http.processing}
                        className="min-h-11 rounded-lg border border-danger px-4 text-sm font-medium text-danger transition-colors duration-200 ease-ui hover:bg-danger/10 disabled:cursor-progress disabled:opacity-60"
                    >
                        {t('session.reset')}
                    </button>
                </div>
            </dialog>
        </>
    );
}
