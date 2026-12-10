import { Link, router, usePage } from '@inertiajs/react';
import { createContext, type ReactNode, useContext, useEffect, useRef, useState } from 'react';

import { approvalStore } from '@/hooks/useApprovals';
import { runStore } from '@/hooks/useRunParts';
import { useI18n } from '@/lib/i18n';
import type { MessagePayload } from '@/types/messages';
import type { RunDelta } from '@/types/runs';

export type StreamKind =
    | 'message.created'
    | 'message.updated'
    | 'thread.updated'
    | 'read_marker.updated'
    | 'membership.changed'
    | 'device.updated'
    | 'agent.updated'
    | 'run.updated'
    | 'run.delta'
    | 'approval.updated'
    | 'session.reset'
    | 'board.updated'
    | 'wiki.updated';

type Handler = (data: unknown) => void;

const Handlers = createContext(new Map<StreamKind, Set<Handler>>());
const Gone = createContext(false);

const KINDS: StreamKind[] = [
    'message.created',
    'message.updated',
    'thread.updated',
    'read_marker.updated',
    'membership.changed',
    'device.updated',
    'agent.updated',
    'run.updated',
    'run.delta',
    'approval.updated',
    'session.reset',
    'board.updated',
    'wiki.updated',
];

/** Owns the `Workspace`'s one `EventSource` and passes each event to the handlers of its kind. */
export function WorkspaceStreamProvider({ workspaceId, children }: { workspaceId: number; children: ReactNode }) {
    const [handlers] = useState(() => new Map<StreamKind, Set<Handler>>());
    const [gone, setGone] = useState(false);
    const { conversation, task } = usePage<{
        task?: { thread_id: number } | null;
        conversation?: {
            channel: { id: number };
            thread: { id: number | null } | null;
        };
    }>().props;
    const channelId = conversation?.channel.id;
    const threadId = conversation?.thread?.id ?? task?.thread_id;
    const openQuery =
        channelId === undefined ? '' : `?channel=${channelId}${threadId === undefined ? '' : `&thread=${threadId}`}`;

    useEffect(() => {
        let source: EventSource | undefined;
        let retry: ReturnType<typeof setTimeout> | undefined;
        let stopped = false;
        setGone(false);

        const probe = () => {
            return fetch(`/workspaces/${workspaceId}/membership${openQuery}`, {
                headers: { Accept: 'application/json' },
                redirect: 'manual',
            });
        };

        // The stream is open before the reload, so a `Message` is either in the reload or on the stream.
        const catchUp = async () => {
            const response = await probe();
            if (stopped || !response.ok) {
                runStore.endRebase();

                return;
            }
            const { channel_visible } = (await response.json()) as {
                channel_visible: boolean;
            };
            if (channel_visible) {
                // Inertia keeps the old prop when the reload brings an equal value, so the page effect may not run.
                router.reload({
                    only: ['shell', 'conversation', 'board', 'task'],
                    onSuccess: (page) => {
                        const conversation = page.props.conversation as
                            | {
                                  messages: MessagePayload[];
                                  thread: { messages: MessagePayload[] } | null;
                              }
                            | undefined;
                        const task = page.props.task as { messages: MessagePayload[] } | null | undefined;
                        const messages = [
                            ...(conversation?.messages ?? []),
                            ...(conversation?.thread?.messages ?? []),
                            ...(task?.messages ?? []),
                        ];
                        runStore.rebase(messages);
                        approvalStore.rebase(messages);
                    },
                    onFinish: () => runStore.endRebase(),
                });
            } else {
                runStore.endRebase();
                router.visit(`/workspaces/${workspaceId}`);
            }
        };

        const reconnectLater = () => {
            if (!stopped) {
                retry = setTimeout(connect, 3000);
            }
        };

        const recover = async () => {
            const response = await probe().catch(() => null);
            if (stopped) {
                return;
            }
            if (response?.status === 404) {
                setGone(true);
            } else if (response?.status === 401 || response?.type === 'opaqueredirect') {
                window.location.assign('/login');
            } else {
                reconnectLater();
            }
        };

        const connect = () => {
            source = new EventSource(`/workspaces/${workspaceId}/stream${openQuery}`);
            source.onopen = () => {
                // Until the props arrive, the `run.delta`s wait: the props decide which of them still count.
                if (channelId !== undefined) {
                    runStore.beginRebase();
                }
                void catchUp().catch(() => runStore.endRebase());
            };
            // While `CONNECTING`, the browser retries on its own; `CLOSED` means the server refused it.
            source.onerror = () => {
                if (source?.readyState === EventSource.CLOSED) {
                    void recover();
                }
            };
            for (const kind of KINDS) {
                source.addEventListener(kind, (event) => {
                    const data: unknown = JSON.parse((event as MessageEvent<string>).data);
                    if (kind === 'run.delta') {
                        runStore.receive(data as RunDelta);
                    }
                    for (const handler of handlers.get(kind) ?? []) {
                        handler(data);
                    }
                });
            }
        };

        connect();

        return () => {
            stopped = true;
            clearTimeout(retry);
            source?.close();
        };
    }, [workspaceId, handlers, openQuery]);

    return (
        <Handlers.Provider value={handlers}>
            <Gone.Provider value={gone}>{children}</Gone.Provider>
        </Handlers.Provider>
    );
}

/** Shows the page, or the notice that the `User` left the `Workspace` once the stream says so. */
export function WorkspaceStreamGate({ children }: { children: ReactNode }) {
    const { t } = useI18n();
    if (!useContext(Gone)) {
        return children;
    }

    return (
        <div className="flex flex-1 flex-col items-center justify-center gap-4 p-6 text-center">
            <p className="font-display text-lg font-semibold">{t('workspace.gone')}</p>
            <Link href="/" className="flex min-h-11 items-center rounded-lg px-4 text-accent hover:underline">
                {t('workspace.go_home')}
            </Link>
        </div>
    );
}

/** Runs `handler` for each `kind` event of the `Workspace` stream while the component is mounted. */
export function useStreamEvent<T>(kind: StreamKind, handler: (data: T) => void) {
    const handlers = useContext(Handlers);
    const latest = useRef(handler);
    latest.current = handler;

    useEffect(() => {
        const listener: Handler = (data) => latest.current(data as T);
        const registered = handlers.get(kind) ?? new Set<Handler>();
        handlers.set(kind, registered.add(listener));

        return () => {
            registered.delete(listener);
        };
    }, [handlers, kind]);
}
