import { Link, useHttp, usePage } from '@inertiajs/react';
import {
    Fragment,
    memo,
    type ReactNode,
    type RefObject,
    useCallback,
    useLayoutEffect,
    useRef,
    useState,
    type KeyboardEvent,
} from 'react';

import AgentMessage from '@/components/AgentMessage';
import Attachments from '@/components/Attachments';
import BudgetAdvice from '@/components/BudgetAdvice';
import MemberAvatar from '@/components/MemberAvatar';
import MessageBody from '@/components/MessageBody';
import { PaperclipIcon } from '@/components/Icons';
import MessageMenu, { hoverAction, hoverBar } from '@/components/MessageMenu';
import RoutineRoot from '@/components/RoutineRoot';
import { currentThread, ThreadLink, type ThreadUpdate, ThreadReply } from '@/components/ThreadLink';
import { approvalStore } from '@/hooks/useApprovals';
import { useMessageChange } from '@/hooks/useMessageChange';
import { useStreamEvent } from '@/hooks/useWorkspaceStream';
import { useI18n } from '@/lib/i18n';
import { applyChange } from '@/lib/messageChanges';
import type { AttachmentPayload, MessageChange, MessagePayload, PendingMessage, ThreadSummary } from '@/types/messages';
import type { RunPayload } from '@/types/runs';
import type { Shell } from '@/types/shell';
import { focusMessage } from '@/lib/focusMessage';
import { queryParam } from '@/lib/query';
import { budgetNoticeAgent, isMaestroUnboundNotice, retriesOf } from '@/lib/runs';

const NOTICE_TIME: Intl.DateTimeFormatOptions = {
    day: '2-digit',
    month: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
};

const CLOCK: Intl.DateTimeFormatOptions = { hour: '2-digit', minute: '2-digit' };

type Props = {
    /** The `messages` URL of the conversation. */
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
    /** What a conversation without any `Message` shows below the sentence that says so. */
    empty?: ReactNode;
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
    empty,
}: Props) {
    const { date, t } = useI18n();
    const [older, setOlder] = useState<MessagePayload[]>([]);
    const [hasOlder, setHasOlder] = useState(initialHasOlder);
    const http = useHttp<object, Page>();
    const { shell } = usePage<{ shell: Shell }>().props;
    // What edits and deletions changed since the page loaded, over the `Message`s it holds.
    const [changes, setChanges] = useState<Record<number, MessageChange>>({});
    const keep = useCallback(
        (change: MessageChange) => setChanges((current) => ({ ...current, [change.id]: change })),
        [],
    );
    useStreamEvent<MessageChange>('message.updated', keep);
    const { edit, remove } = useMessageChange(url, keep);
    const moderates = shell.member.role !== 'member';
    const loaded = [...older, ...messages].map((message) => applyChange(message, changes[message.id]));
    const retries = retriesOf(loaded);
    const top = useRef<HTMLOListElement>(null);
    const divider = useRef<HTMLLIElement>(null);
    // A search result opens as `?message=<id>`; a link from a push, as `#message-<id>`.
    const focused = queryParam(usePage().url, 'message');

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
        if (focusMessage(focused ?? /^#message-(\d+)$/.exec(window.location.hash)?.[1] ?? '')) {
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
            <section
                aria-label={t('messages.label')}
                className="flex flex-1 flex-col items-center justify-center gap-4 overflow-y-auto p-6"
            >
                <p className="text-sm text-muted">{t('messages.none')}</p>
                {empty}
            </section>
        );
    }

    return (
        // `flex-col-reverse` opens at the newest Message and keeps the position when older ones load.
        <section
            ref={listRef}
            aria-label={t('messages.label')}
            className="flex flex-1 flex-col-reverse overflow-y-auto bg-canvas"
        >
            <ol ref={top} className="flex flex-col gap-1 p-2 min-[821px]:p-4 lg:pointer-fine:pt-10">
                {manyNew && hasOlder ? (
                    <li className="sticky top-0 z-10 flex justify-center">
                        <button
                            type="button"
                            onClick={loadOlder}
                            disabled={http.processing}
                            className="min-h-11 rounded-full bg-accent px-4 text-sm font-semibold text-on-accent press shadow disabled:opacity-70"
                        >
                            {http.processing ? t('messages.loading') : t('messages.more_than_50')}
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
                                {http.processing ? t('messages.loading') : t('messages.load_older')}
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
                                {t('messages.new')}
                                <span className="h-px flex-1 bg-danger" />
                            </li>
                        )}
                        {message.deleted_at ? (
                            <DeletedMessage
                                message={message}
                                thread={currentThread(message, threads)}
                                onOpenThread={onOpenThread}
                            />
                        ) : message.author.type === 'system' ? (
                            <li id={`message-${message.id}`} className="px-2 py-1 text-center text-sm text-(--warn-fg)">
                                {message.body}{' '}
                                {/* A notice stays after its window turns: the date says which day it was about. */}
                                <BudgetLine body={message.body}>
                                    <time
                                        dateTime={message.created_at}
                                        className="text-xs whitespace-nowrap text-muted"
                                    >
                                        · {date(message.created_at, NOTICE_TIME)}
                                    </time>
                                </BudgetLine>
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
                                retry={message.run ? retries.get(message.run.id) : undefined}
                                runsUrl={runsUrl}
                                onRun={onRun}
                                onMarkUnread={onMarkUnread}
                                onDelete={moderates ? remove : undefined}
                                thread={currentThread(message, threads)}
                                onOpenThread={onOpenThread}
                            />
                        ) : (
                            <MessageItem
                                author={message.author}
                                body={message.body}
                                attachments={message.attachments}
                                messageId={message.id}
                                createdAt={message.created_at}
                                editedAt={message.edited_at}
                                onEdit={message.author.member_id === author.member_id ? edit : undefined}
                                onDelete={
                                    message.author.member_id === author.member_id || moderates ? remove : undefined
                                }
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
                        pendingFiles={message.attachment_ids.length}
                        failed={message.failed}
                        onRetry={onRetry}
                    />
                ))}
            </ol>
        </section>
    );
}

function authorName(message: MessagePayload) {
    return message.author.type === 'system'
        ? 'Regents'
        : message.author.type === 'routine'
          ? `Routine · ${message.author.name}`
          : message.author.name;
}

/** What stays of a deleted `Message`: its author and date. The `Thread` anchored in it stays too. */
function DeletedMessage({
    message,
    thread,
    onOpenThread,
}: {
    message: MessagePayload;
    thread: ThreadSummary | null;
    onOpenThread?: (messageId: number) => void;
}) {
    const { date, t } = useI18n();

    return (
        <li id={`message-${message.id}`} className="scroll-mt-4 px-2 py-1.5 text-sm text-muted">
            <p>
                <span className="italic">{t('message.deleted')}</span> · {authorName(message)} ·{' '}
                <time dateTime={message.deleted_at ?? undefined}>
                    {date(message.deleted_at ?? message.created_at, NOTICE_TIME)}
                </time>
            </p>
            {thread && onOpenThread && <ThreadLink messageId={message.id} thread={thread} onOpen={onOpenThread} />}
        </li>
    );
}

type ItemProps = {
    author: { member_id: number; name: string };
    body: string;
    attachments?: AttachmentPayload[];
    createdAt?: string;
    editedAt?: string | null;
    /** Present for the author: saves the new text; `true` when the server took it. */
    onEdit?: (messageId: number, body: string) => Promise<boolean>;
    onDelete?: (messageId: number) => void;
    clientId?: string;
    /** Files of a pending `Message`, still on their way. */
    pendingFiles?: number;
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
    attachments = [],
    createdAt,
    editedAt,
    onEdit,
    onDelete,
    clientId,
    pendingFiles = 0,
    failed,
    onRetry,
    messageId,
    onMarkUnread,
    thread = null,
    onOpenThread,
}: ItemProps) {
    const { date, t } = useI18n();
    const [editing, setEditing] = useState(false);
    const [draft, setDraft] = useState(body);
    const [refused, setRefused] = useState(false);
    const startEditing = () => {
        setDraft(body);
        setRefused(false);
        setEditing(true);
    };
    const save = () => {
        if (messageId === undefined || !onEdit) {
            return;
        }
        if (draft === body) {
            return setEditing(false);
        }
        void onEdit(messageId, draft).then((saved) => (saved ? setEditing(false) : setRefused(true)));
    };
    const onKeyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
        if (event.key === 'Escape') {
            setEditing(false);
        } else if (event.key === 'Enter' && !event.shiftKey && !event.nativeEvent.isComposing) {
            event.preventDefault();
            save();
        }
    };

    return (
        <li
            id={messageId === undefined ? undefined : `message-${messageId}`}
            className="group relative grid scroll-mt-10 grid-cols-[auto_minmax(0,1fr)] gap-x-3 rounded-lg px-2 py-1.5 transition-colors duration-150 ease-ui data-[focused=fading]:duration-500 lg:pointer-fine:not-data-[focused=true]:hover:bg-panel data-[focused=true]:bg-accent/15 data-[focused=true]:ring-2 data-[focused=true]:ring-accent/50 lg:grid-cols-[auto_minmax(0,1fr)_auto]"
        >
            <MemberAvatar memberId={author.member_id} name={author.name} size={36} />
            <div className="min-w-0 flex-1">
                <div className="flex items-center">
                    <p className="text-sm font-semibold">{author.name}</p>
                    {createdAt && (
                        <p className="ml-2 text-xs text-muted">
                            <time dateTime={createdAt}>{date(createdAt, CLOCK)}</time>
                            {editedAt && <span title={date(editedAt, NOTICE_TIME)}> {t('message.edited')}</span>}
                        </p>
                    )}
                    {messageId !== undefined && (
                        <MessageMenu
                            messageId={messageId}
                            onReply={!thread && onOpenThread ? () => onOpenThread(messageId) : undefined}
                            onMarkUnread={onMarkUnread ? () => onMarkUnread(messageId) : undefined}
                            onEdit={onEdit ? startEditing : undefined}
                            onDelete={onDelete ? () => onDelete(messageId) : undefined}
                        />
                    )}
                </div>
                {editing ? (
                    <div className="mt-1 flex flex-col gap-1">
                        <textarea
                            autoFocus
                            aria-label={t('message.edit_label')}
                            value={draft}
                            onChange={(event) => setDraft(event.target.value)}
                            onKeyDown={onKeyDown}
                            rows={Math.min(8, draft.split('\n').length + 1)}
                            className="w-full rounded-lg border border-line bg-panel p-2 text-sm"
                        />
                        {refused && (
                            <p role="alert" className="text-sm text-danger">
                                {t('message.edit_failed')}
                            </p>
                        )}
                        <p className="flex flex-wrap items-center gap-x-3 text-xs text-muted">
                            <span>{t('message.edit_keys')}</span>
                            <button type="button" onClick={save} className="min-h-11 text-accent hover:underline">
                                {t('common.save')}
                            </button>
                            <button
                                type="button"
                                onClick={() => setEditing(false)}
                                className="min-h-11 hover:underline"
                            >
                                {t('common.cancel')}
                            </button>
                        </p>
                    </div>
                ) : (
                    body !== '' && (
                        <div className={clientId && !failed ? 'text-muted' : undefined}>
                            <MessageBody body={body} />
                        </div>
                    )
                )}
                {!editing && <Attachments attachments={attachments} />}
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
                            {t('messages.not_sent')}
                        </button>
                    ) : (
                        <p className="flex items-center gap-1 text-xs text-muted">
                            {pendingFiles > 0 && <PaperclipIcon />}
                            {pendingFiles > 0
                                ? t('messages.sending_files', { count: pendingFiles })
                                : t('messages.sending')}
                        </p>
                    ))}
            </div>
            {/* Below the text on a phone, so a mention keeps the full width. */}
            <div
                className={`col-start-2 -ml-2 flex flex-wrap empty:hidden lg:col-start-3 lg:row-start-1 lg:ml-0 lg:self-start ${hoverBar}`}
            >
                {messageId !== undefined && !thread && onOpenThread && (
                    <ThreadReply messageId={messageId} onOpen={onOpenThread} />
                )}
                {onMarkUnread && messageId !== undefined && (
                    <button type="button" onClick={() => onMarkUnread(messageId)} className={hoverAction}>
                        {t('message.mark_unread')}
                    </button>
                )}
                {onEdit && messageId !== undefined && !editing && (
                    <button type="button" onClick={startEditing} className={hoverAction}>
                        {t('message.edit')}
                    </button>
                )}
                {onDelete && messageId !== undefined && (
                    <button type="button" onClick={() => onDelete(messageId)} className={hoverAction}>
                        {t('message.delete')}
                    </button>
                )}
            </div>
        </li>
    );
});

/** The time of a notice. When the notice says that the `Budget` of an `Agent` kept it from running, the time shares a line of
 * its own with "Ajustar o Budget". */
function BudgetLine({ body, children }: { body: string; children: ReactNode }) {
    const { shell } = usePage<{ shell: Shell }>().props;
    const { t } = useI18n();
    const maestro = isMaestroUnboundNotice(body) ? shell.agents.find((agent) => agent.name === 'maestro') : undefined;
    if (maestro) {
        return (
            <span className="flex flex-wrap items-center justify-center gap-x-1.5">
                <Link
                    href={`/workspaces/${shell.workspace.id}/agents/${maestro.id}`}
                    className="inline-flex min-h-11 items-center font-medium text-accent underline decoration-accent/40 transition-colors duration-200 ease-ui hover:decoration-accent"
                >
                    {t('maestro.open_page')}
                </Link>
                {children}
            </span>
        );
    }
    const name = budgetNoticeAgent(body);
    const agent = name === null ? undefined : shell.agents.find((candidate) => candidate.name === name);
    if (!agent) {
        return children;
    }

    return (
        <span className="flex flex-wrap items-center justify-center gap-x-1.5">
            <BudgetAdvice
                agentHref={`/workspaces/${shell.workspace.id}/agents/${agent.id}`}
                className="inline-flex min-h-11 items-center font-medium text-accent underline decoration-accent/40 transition-colors duration-200 ease-ui hover:decoration-accent"
            />
            {children}
        </span>
    );
}
