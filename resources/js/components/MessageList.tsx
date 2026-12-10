import { useHttp, usePage } from '@inertiajs/react';
import { Fragment, memo, type RefObject, useLayoutEffect, useRef, useState } from 'react';

import AgentMessage from '@/components/AgentMessage';
import MemberAvatar from '@/components/MemberAvatar';
import MessageBody from '@/components/MessageBody';
import MessageMenu from '@/components/MessageMenu';
import RoutineRoot from '@/components/RoutineRoot';
import { currentThread, ThreadLink, type ThreadUpdate, ThreadReply } from '@/components/ThreadLink';
import { approvalStore } from '@/hooks/useApprovals';
import type { MessagePayload, PendingMessage, ThreadSummary } from '@/types/messages';
import type { RunPayload } from '@/types/runs';

const NOTICE_TIME = new Intl.DateTimeFormat('pt-BR', {
    day: '2-digit',
    month: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
});

type Props = {
    url: string;
    messages: MessagePayload[];
    hasOlder: boolean;
    pending: PendingMessage[];
    author: { member_id: number; name: string };
    onRetry: (clientId: string) => void;
    /** The `ReadMarker`'s sequence when the conversation opened with unread `Message`s; `null` without them. */
    marker: number | null;
    /** Set once the list took its opening position, so a remount keeps the reader where they are. */
    positioned: RefObject<boolean>;
    listRef: (element: HTMLElement | null) => void;
    onMarkUnread: (messageId: number) => void;
    /** The `runs` URL of the `Channel`, for "Parar" on a `Message` of an `Agent`. */
    runsUrl: string;
    onRun: (run: RunPayload) => void;
    /** Opens the `Thread` drawer of a `Message`; absent in the list of a `Thread`, where no `Message` has one. */
    onOpenThread?: (messageId: number) => void;
    /** What the stream changed in each `Thread` since the props, by `Thread` id. */
    threads?: Record<number, ThreadUpdate>;
};

type Page = { messages: MessagePayload[]; has_older: boolean };

export default function MessageList({
    url,
    messages,
    hasOlder: initialHasOlder,
    pending,
    author,
    onRetry,
    marker,
    positioned,
    listRef,
    onMarkUnread,
    runsUrl,
    onRun,
    onOpenThread,
    threads = {},
}: Props) {
    const [older, setOlder] = useState<MessagePayload[]>([]);
    const [hasOlder, setHasOlder] = useState(initialHasOlder);
    const http = useHttp<object, Page>();
    const loaded = [...older, ...messages];
    const top = useRef<HTMLOListElement>(null);
    const divider = useRef<HTMLLIElement>(null);
    // A search result opens as `?message=<id>`; a link from a push, as `#message-<id>`.
    const focused = new URLSearchParams(usePage().url.split('?')[1]).get('message');

    // The marker's `Message` is in the window, or the window starts right after it.
    const markerInWindow = marker !== null && loaded.length > 0 && marker >= loaded[0].sequence - 1;
    const firstNew = markerInWindow ? loaded.find((message) => message.sequence > marker)?.id : undefined;
    const manyNew = marker !== null && loaded.length > 0 && !markerInWindow;

    useLayoutEffect(() => {
        if (positioned.current) {
            return;
        }
        positioned.current = true;
        // A link from a push ends in `#message-<id>`: that `Message` opens in view.
        const linked = document.getElementById(
            focused
                ? `message-${focused}`
                : window.location.hash.startsWith('#message-')
                  ? window.location.hash.slice(1)
                  : '',
        );
        if (linked) {
            linked.scrollIntoView({ block: 'center' });
            linked.dataset.focused = 'true';
            window.setTimeout(() => delete linked.dataset.focused, 3000);

            return;
        }
        // Without unread `Message`s, `flex-col-reverse` already opens at the end.
        (divider.current ?? (manyNew ? top.current : null))?.scrollIntoView({
            block: 'start',
        });
    }, [positioned, manyNew, focused]);

    const loadOlder = () => {
        http.transform(() => ({ before: loaded[0].sequence }));
        void http.get(url).then((page) => {
            approvalStore.rebase(page.messages);
            setOlder((current) => [...page.messages, ...current]);
            setHasOlder(page.has_older);
        });
    };

    if (loaded.length === 0 && pending.length === 0) {
        return (
            <section aria-label="Mensagens" className="flex flex-1 items-center justify-center overflow-y-auto p-6">
                <p className="text-sm text-muted">Nenhuma mensagem ainda.</p>
            </section>
        );
    }

    return (
        // `flex-col-reverse` opens at the newest Message and keeps the position when older ones load.
        <section
            ref={listRef}
            aria-label="Mensagens"
            className="flex flex-1 flex-col-reverse overflow-y-auto bg-canvas"
        >
            <ol ref={top} className="flex flex-col gap-1 p-2 min-[821px]:p-4">
                {manyNew && hasOlder ? (
                    <li className="sticky top-0 z-10 flex justify-center">
                        <button
                            type="button"
                            onClick={loadOlder}
                            disabled={http.processing}
                            className="min-h-11 rounded-full bg-accent px-4 text-sm font-semibold text-on-accent shadow disabled:opacity-70"
                        >
                            {http.processing ? 'Carregando…' : 'Mais de 50 novas'}
                        </button>
                    </li>
                ) : (
                    hasOlder && (
                        <li className="flex justify-center">
                            <button
                                type="button"
                                onClick={loadOlder}
                                disabled={http.processing}
                                className="min-h-11 rounded-lg px-4 text-sm text-accent hover:underline disabled:text-muted"
                            >
                                {http.processing ? 'Carregando…' : 'Carregar anteriores'}
                            </button>
                        </li>
                    )
                )}
                {loaded.map((message) => (
                    <Fragment key={message.id}>
                        {message.id === firstNew && (
                            <li
                                ref={divider}
                                role="separator"
                                className="flex items-center gap-3 px-2 text-xs font-semibold text-danger"
                            >
                                <span className="h-px flex-1 bg-danger" />
                                Novas
                                <span className="h-px flex-1 bg-danger" />
                            </li>
                        )}
                        {message.author.type === 'system' ? (
                            <li id={`message-${message.id}`} className="px-2 py-1 text-center text-sm text-(--warn-fg)">
                                {message.body}{' '}
                                {/* A notice stays after its window turns: the date says which day it was about. */}
                                <time dateTime={message.created_at} className="text-xs whitespace-nowrap text-muted">
                                    · {NOTICE_TIME.format(new Date(message.created_at))}
                                </time>
                            </li>
                        ) : message.author.type === 'routine' ? (
                            <RoutineRoot
                                message={message}
                                author={message.author}
                                thread={currentThread(message, threads)}
                                onOpenThread={onOpenThread}
                            />
                        ) : message.author.type === 'agent' ? (
                            <AgentMessage
                                message={message}
                                author={message.author}
                                runsUrl={runsUrl}
                                onRun={onRun}
                                onMarkUnread={onMarkUnread}
                                thread={currentThread(message, threads)}
                                onOpenThread={onOpenThread}
                            />
                        ) : (
                            <MessageItem
                                author={message.author}
                                body={message.body}
                                messageId={message.id}
                                onMarkUnread={message.author.member_id === author.member_id ? undefined : onMarkUnread}
                                thread={currentThread(message, threads)}
                                onOpenThread={onOpenThread}
                            />
                        )}
                    </Fragment>
                ))}
                {pending.map((message) => (
                    <MessageItem
                        key={message.client_id}
                        author={author}
                        body={message.body}
                        clientId={message.client_id}
                        failed={message.failed}
                        onRetry={onRetry}
                    />
                ))}
            </ol>
        </section>
    );
}

type ItemProps = {
    author: { member_id: number; name: string };
    body: string;
    clientId?: string;
    failed?: boolean;
    onRetry?: (clientId: string) => void;
    messageId?: number;
    onMarkUnread?: (messageId: number) => void;
    thread?: ThreadSummary | null;
    onOpenThread?: (messageId: number) => void;
};

const MessageItem = memo(function MessageItem({
    author,
    body,
    clientId,
    failed,
    onRetry,
    messageId,
    onMarkUnread,
    thread = null,
    onOpenThread,
}: ItemProps) {
    return (
        <li
            id={messageId === undefined ? undefined : `message-${messageId}`}
            className="group grid scroll-mt-4 grid-cols-[auto_minmax(0,1fr)] gap-x-3 rounded-lg px-2 py-1.5 transition-colors duration-500 data-[focused=true]:bg-accent/15 data-[focused=true]:ring-2 data-[focused=true]:ring-accent/50 lg:grid-cols-[auto_minmax(0,1fr)_auto]"
        >
            <MemberAvatar memberId={author.member_id} name={author.name} size={36} />
            <div className="min-w-0 flex-1">
                <div className="flex items-center">
                    <p className="text-sm font-semibold">{author.name}</p>
                    {messageId !== undefined && (
                        <MessageMenu
                            messageId={messageId}
                            onReply={!thread && onOpenThread ? () => onOpenThread(messageId) : undefined}
                            onMarkUnread={onMarkUnread ? () => onMarkUnread(messageId) : undefined}
                        />
                    )}
                </div>
                <div className={clientId && !failed ? 'text-muted' : undefined}>
                    <MessageBody body={body} />
                </div>
                {messageId !== undefined && thread && onOpenThread && (
                    <ThreadLink messageId={messageId} thread={thread} onOpen={onOpenThread} />
                )}
                {clientId &&
                    (failed ? (
                        <button
                            type="button"
                            onClick={() => onRetry?.(clientId)}
                            className="min-h-11 text-sm text-danger underline"
                        >
                            Não enviada — tentar de novo
                        </button>
                    ) : (
                        <p className="text-xs text-muted">Enviando…</p>
                    ))}
            </div>
            {/* Below the text on a phone, so a mention keeps the full width. */}
            <div className="col-start-2 -ml-2 flex flex-wrap lg:col-start-3 lg:row-start-1 lg:ml-0 lg:flex-col lg:items-end lg:self-start">
                {messageId !== undefined && !thread && onOpenThread && (
                    <ThreadReply messageId={messageId} onOpen={onOpenThread} />
                )}
                {onMarkUnread && messageId !== undefined && (
                    <button
                        type="button"
                        onClick={() => onMarkUnread(messageId)}
                        className="min-h-11 rounded-lg px-2 text-xs text-muted transition-colors duration-200 ease-ui hover:text-ink max-lg:hidden pointer-fine:opacity-0 group-hover:opacity-100 focus-visible:opacity-100"
                    >
                        Marcar como não lida
                    </button>
                )}
            </div>
        </li>
    );
});
