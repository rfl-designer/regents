import { useHttp } from '@inertiajs/react';
import { type ReactNode, useEffect, useRef, useState } from 'react';

import { MoreIcon } from '@/components/Icons';
import { useAgentCli } from '@/lib/clis';

export type SessionAgent = { id: number; name: string };

type Props = {
    /** The `/agents` URL of the conversation; "Reiniciar" deletes `<url>/<agent id>/session`. */
    url: string;
    agents: SessionAgent[];
    /** The server says the `Session` is gone, so the list of `Agent`s is stale. */
    onMissing: () => void;
    /** Header actions that do not fit below `lg`: they show first in the menu, and only there. */
    children?: ReactNode;
    /** The action that takes the `Member` out, last in the menu and apart from the rest. */
    leave?: ReactNode;
};

const FAILED = 'Não foi possível reiniciar a Session.';

function reasonOf(error: unknown): string {
    const data = (error as { response?: { data?: string } }).response?.data;
    try {
        return (JSON.parse(data ?? '') as { error?: string }).error ?? FAILED;
    } catch {
        return FAILED;
    }
}

/** The "⋯" menu of the header: resets the `Session` of an `Agent`, after the confirmation. */
export default function SessionMenu({ url, agents, onMissing, children, leave }: Props) {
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
            setError(reasonOf(failure));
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
                aria-label="Mais ações"
                className={`flex min-h-11 min-w-11 items-center justify-center rounded-lg text-muted transition-colors duration-200 ease-ui hover:bg-canvas hover:text-ink ${agents.length === 0 ? 'lg:hidden' : ''}`}
            >
                <MoreIcon />
            </button>
            <div
                id="session-menu"
                popover="auto"
                aria-label="Mais ações"
                className="inset-auto top-14 right-2 m-0 max-h-[calc(100dvh-4.5rem)] w-[min(18rem,calc(100vw-1rem))] overflow-y-auto rounded-xl border border-line bg-panel p-2 text-ink shadow-lg max-sm:inset-x-2 max-sm:w-auto"
            >
                {children && <div className="flex flex-col lg:hidden">{children}</div>}
                {children && agents.length > 0 && <hr className="my-1 border-line lg:hidden" />}
                {agents.length > 0 &&
                    agents.map((agent) => (
                        <button key={agent.id} type="button" onClick={() => choose(agent)} className={style}>
                            Reiniciar Session de @{agent.name}
                        </button>
                    ))}
                {leave && (
                    <div className="flex flex-col lg:hidden">
                        <hr className="my-1 border-line" />
                        {leave}
                    </div>
                )}
            </div>
            <dialog
                ref={dialog}
                onClose={() => setTarget(null)}
                aria-labelledby="reset-session-title"
                className="m-auto w-[min(26rem,calc(100vw-2rem))] max-w-full rounded-xl border border-line bg-panel p-5 text-ink shadow-lg backdrop:bg-black/40"
            >
                <h2 id="reset-session-title" className="font-display text-lg font-semibold">
                    Reiniciar a Session de @{target?.name}
                </h2>
                <p className="mt-2 text-sm text-muted">
                    @{target?.name} começa uma conversa nova no {cli ?? 'CLI'}, sem o histórico desta conversa. O
                    histórico continua visível aqui.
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
                        Cancelar
                    </button>
                    <button
                        type="button"
                        onClick={reset}
                        disabled={http.processing}
                        className="min-h-11 rounded-lg border border-danger px-4 text-sm font-medium text-danger transition-colors duration-200 ease-ui hover:bg-danger/10 disabled:cursor-progress disabled:opacity-60"
                    >
                        Reiniciar Session
                    </button>
                </div>
            </dialog>
        </>
    );
}
