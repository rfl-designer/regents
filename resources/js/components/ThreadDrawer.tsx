import { router, useHttp, usePage } from '@inertiajs/react';
import { useCallback, useEffect, useRef, useState } from 'react';

import Composer from '@/components/Composer';
import MessageBody from '@/components/MessageBody';
import MessageList from '@/components/MessageList';
import { useReadMarker } from '@/hooks/useReadMarker';
import { useStreamEvent } from '@/hooks/useWorkspaceStream';
import type { ChannelAgent } from '@/types/agents';
import type { MessagePayload, PendingMessage, ThreadSummary } from '@/types/messages';
import type { RunPayload } from '@/types/runs';
import type { Shell } from '@/types/shell';

export type ThreadData = {
    parent: MessagePayload;
    /** `null` until the first reply creates the `Thread`. */
    id: number | null;
    /** The `Agent`s that answer a reply without a mention, as the server counts them. */
    agent_ids: number[];
    messages: MessagePayload[];
    has_older: boolean;
    read_marker: { sequence: number | null; message_id: number | null } | null;
};

type Props = {
    thread: ThreadData;
    /** The URL of the root conversation. */
    rootUrl: string;
    /** The name of the root conversation, under the title. */
    rootLabel: string;
    /** Why the `Member` can't reply, when they can't. */
    closedNotice: string | null;
    /** The `Agent`s the `@` autocomplete offers. */
    agents: ChannelAgent[];
    /** `@` autocomplete and the hint under the field, by the kind of the root. */
    composer: { mentions: boolean; hint: string | null };
    /** Shown above the field while the `Agent` of a `DirectMessage` is paused. */
    pausedNotice: string | null;
    onClose: () => void;
};

const dialogClass =
    'm-0 h-dvh max-h-dvh w-full max-w-full flex-col overflow-hidden border border-line bg-panel p-0 text-ink shadow-lg backdrop:bg-black/40 open:flex min-[431px]:ml-auto min-[431px]:w-[min(32rem,100vw)] min-[431px]:border-y-0 min-[431px]:border-r-0';

/** The drawer of a `Thread`: full screen up to 430 px, on the right above. Keyed by the parent `Message`. */
export default function ThreadDrawer({
    thread,
    rootUrl,
    rootLabel,
    closedNotice,
    agents,
    composer,
    pausedNotice,
    onClose,
}: Props) {
    const { shell } = usePage<{ shell: Shell }>().props;
    const dialog = useRef<HTMLDialogElement>(null);
    const [sent, setSent] = useState<MessagePayload[]>([]);
    const [pending, setPending] = useState<PendingMessage[]>([]);
    const [runs, setRuns] = useState<Record<number, RunPayload>>({});
    const [loaded, setLoaded] = useState(thread.messages);
    // A reload brings the `Run`s as they are now, newer than any event the drawer held.
    if (loaded !== thread.messages) {
        setLoaded(thread.messages);
        setRuns({});
    }
    const positioned = useRef(false);
    const http = useHttp<object, { message: MessagePayload }>();
    const parentId = thread.parent.id;
    const threadUrl = thread.id === null ? '' : `/workspaces/${shell.workspace.id}/channels/${thread.id}`;

    useEffect(() => {
        dialog.current?.showModal();
    }, []);

    const confirm = useCallback((message: MessagePayload) => {
        setPending((current) => current.filter((item) => item.client_id !== message.client_id));
        setSent((current) =>
            current.some((item) => item.id === message.id)
                ? current
                : [...current, message].sort((a, b) => a.sequence - b.sequence),
        );
    }, []);

    useStreamEvent<MessagePayload>('message.created', (message) => {
        if (message.conversation.thread_parent_message_id === parentId) {
            confirm(message);
        }
    });
    const updateRun = useCallback(
        (run: RunPayload) => setRuns((current) => ({ ...current, [run.message_id]: run })),
        [],
    );
    useStreamEvent<RunPayload>('run.updated', (run) => {
        if (thread.id !== null && run.channel_id === thread.id) {
            updateRun(run);
        }
    });
    // A reply of someone else created the `Thread` while the drawer was open: the page needs its id.
    useStreamEvent<ThreadSummary>('thread.updated', (summary) => {
        if (summary.parent_message_id === parentId && thread.id === null) {
            router.reload({ only: ['conversation'] });
        }
    });

    const publish = useCallback(
        ({ client_id, body }: { client_id: string; body: string }) => {
            const mark = (failed: boolean) =>
                setPending((current) =>
                    current.map((message) => (message.client_id === client_id ? { ...message, failed } : message)),
                );
            mark(false);
            http.transform(() => ({ body, client_id }));
            http.post(`${rootUrl}/messages/${parentId}/replies`).then(
                (response) => {
                    if (!response) {
                        return mark(true);
                    }
                    confirm(response.message);
                    if (thread.id === null) {
                        router.reload({ only: ['conversation'] });
                    }
                },
                () => mark(true),
            );
        },
        [http, rootUrl, parentId, thread.id, confirm],
    );

    const lastLoaded = thread.messages.at(-1)?.sequence ?? 0;
    const withRun = (message: MessagePayload) => (runs[message.id] ? { ...message, run: runs[message.id] } : message);
    const messages = [...thread.messages, ...sent.filter((message) => message.sequence > lastLoaded)].map(withRun);
    const shown = new Set(messages.map((message) => message.client_id));
    const readMarker = useReadMarker(
        threadUrl,
        thread.id ?? 0,
        thread.id === null ? undefined : messages.at(-1)?.id,
        thread.read_marker,
    );

    const send = (message: { client_id: string; body: string }) => {
        readMarker.resume();
        setPending((current) => [...current, { ...message, failed: false }]);
        publish(message);
    };

    const retry = (clientId: string) => {
        const message = pending.find((item) => item.client_id === clientId);
        if (message) {
            publish(message);
        }
    };

    return (
        <dialog ref={dialog} aria-labelledby="thread-title" onClose={onClose} className={dialogClass}>
            <header className="flex min-h-14 items-center gap-2 border-b border-line px-4">
                <div className="min-w-0 flex-1 leading-tight">
                    <h2 id="thread-title" className="font-display text-lg font-semibold">
                        Thread
                    </h2>
                    <p className="truncate text-xs text-muted">{rootLabel}</p>
                </div>
                <button
                    type="button"
                    onClick={onClose}
                    className="flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink"
                >
                    Fechar
                </button>
            </header>
            <div className="max-h-[40%] shrink-0 overflow-y-auto border-b border-line">
                <ol className="p-2">
                    <ParentMessage message={thread.parent} />
                </ol>
            </div>
            <MessageList
                key={thread.messages.at(-1)?.id ?? 0}
                url={thread.id === null ? '' : `${threadUrl}/messages`}
                messages={messages}
                hasOlder={thread.has_older}
                pending={pending.filter((message) => !shown.has(message.client_id))}
                author={{ member_id: shell.member.id, name: shell.member.name }}
                onRetry={retry}
                marker={null}
                positioned={positioned}
                listRef={readMarker.track}
                onMarkUnread={readMarker.markUnread}
                runsUrl={`${threadUrl}/runs`}
                onRun={updateRun}
            />
            {closedNotice ? (
                <p className="border-t border-line p-4 text-center text-sm text-muted">{closedNotice}</p>
            ) : (
                <>
                    {pausedNotice && (
                        <p role="status" className="border-t border-line bg-canvas px-4 py-2 text-sm text-muted">
                            {pausedNotice}
                        </p>
                    )}
                    <Composer
                        draftKey={`regents:draft:thread:${parentId}`}
                        placeholder="Responder nesta Thread…"
                        agents={agents}
                        mentions={composer.mentions}
                        hint={composer.hint}
                        onSend={send}
                    />
                </>
            )}
        </dialog>
    );
}

/** The `Message` that the `Thread` answers, read-only: who wrote it and its text. */
function ParentMessage({ message }: { message: MessagePayload }) {
    const streamed = (message.parts ?? []).flatMap((part) => (part.type === 'text' ? [part.text] : [])).join('\n\n');

    return (
        <li className="rounded-lg px-2 py-1.5">
            <p className="text-sm font-semibold">{message.author.name}</p>
            <MessageBody body={streamed === '' ? message.body : streamed} />
        </li>
    );
}
