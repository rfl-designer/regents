import { router, useHttp, usePage } from '@inertiajs/react';
import { useCallback, useEffect, useRef, useState } from 'react';

import Composer from '@/components/Composer';
import { CollapseIcon, ExpandIcon } from '@/components/Icons';
import MessageBody from '@/components/MessageBody';
import MessageList from '@/components/MessageList';
import type { MemberMention } from '@/components/MentionAutocomplete';
import NotificationBell from '@/components/NotificationBell';
import { useReadMarker } from '@/hooks/useReadMarker';
import { useStreamEvent } from '@/hooks/useWorkspaceStream';
import type { ChannelAgent } from '@/types/agents';
import { closeOnBackdrop, ownClose } from '@/lib/dialogs';
import { useI18n } from '@/lib/i18n';
import { applyChange } from '@/lib/messageChanges';
import type { MessageChange, MessagePayload, OutgoingMessage, PendingMessage, ThreadSummary } from '@/types/messages';
import type { RunPayload } from '@/types/runs';
import type { EffectiveLevel, Shell } from '@/types/shell';

export type ThreadData = {
    parent: MessagePayload;
    /** `null` until the first reply creates the `Thread`. */
    id: number | null;
    /** The `Agent`s that answer a reply without a mention, as the server counts them. */
    agent_ids: number[];
    messages: MessagePayload[];
    has_older: boolean;
    read_marker: { sequence: number | null; message_id: number | null } | null;
    /** `null` until the first reply creates the `Thread`. */
    notification_level: EffectiveLevel | null;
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
    /** The `Member`s the `@` autocomplete offers. */
    members: MemberMention[];
    /** `@` autocomplete and the hint under the field, by the kind of the root. `null` for a `Member` who only reads. */
    composer: { mentions: boolean; hint: string | null } | null;
    /** Shown above the field while the `Agent` of a `DirectMessage` is paused. */
    pausedNotice: string | null;
    /** Whether the `Thread` fills the page in place of the root conversation, instead of the drawer. */
    page?: boolean;
    /** Moves the `Thread` between the drawer and the page. */
    onPage: (page: boolean) => void;
    onClose: () => void;
};

type DrawerMessages = {
    data: { messages: MessagePayload[]; read_marker: ThreadData['read_marker'] };
    /** `null` until the first reply creates the `Thread`. */
    threadId: number | null;
    threadUrl: string;
    postUrl: string;
    /** Whether a `Message` of the stream belongs to this drawer. */
    mine: (message: MessagePayload) => boolean;
    onSent?: () => void;
    /** A `Member` who reads without joining has no read marker. */
    reading?: boolean;
};

/** The `Message`s of a conversation open in a drawer: what the page loaded, what the stream brought and what is being sent. */
export function useDrawerMessages({
    data,
    threadId,
    threadUrl,
    postUrl,
    mine,
    onSent,
    reading = false,
}: DrawerMessages) {
    const dialog = useRef<HTMLDialogElement>(null);
    const [sent, setSent] = useState<MessagePayload[]>([]);
    const [pending, setPending] = useState<PendingMessage[]>([]);
    const [runs, setRuns] = useState<Record<number, RunPayload>>({});
    const [loaded, setLoaded] = useState(data.messages);
    // A reload brings the `Run`s as they are now, newer than any event the drawer held.
    if (loaded !== data.messages) {
        setLoaded(data.messages);
        setRuns({});
    }
    const positioned = useRef(false);
    const http = useHttp<object, { message: MessagePayload }>();

    // The drawer itself takes the focus, so a reader hears its title and the first button gets no ring.
    useEffect(() => {
        dialog.current?.showModal();
        dialog.current?.focus();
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
        if (mine(message)) {
            confirm(message);
        }
    });
    const updateRun = useCallback(
        (run: RunPayload) => setRuns((current) => ({ ...current, [run.message_id]: run })),
        [],
    );
    useStreamEvent<RunPayload>('run.updated', (run) => {
        if (threadId !== null && run.channel_id === threadId) {
            updateRun(run);
        }
    });

    const publish = ({ client_id, body, attachment_ids }: OutgoingMessage) => {
        const mark = (failed: boolean) =>
            setPending((current) =>
                current.map((message) => (message.client_id === client_id ? { ...message, failed } : message)),
            );
        mark(false);
        http.transform(() => ({ ...(body.trim() === '' ? {} : { body }), client_id, attachment_ids }));
        http.post(postUrl).then(
            (response) => {
                if (!response) {
                    return mark(true);
                }
                confirm(response.message);
                onSent?.();
            },
            () => mark(true),
        );
    };

    const lastLoaded = data.messages.at(-1)?.sequence ?? 0;
    const withRun = (message: MessagePayload) => (runs[message.id] ? { ...message, run: runs[message.id] } : message);
    const messages = [...data.messages, ...sent.filter((message) => message.sequence > lastLoaded)].map(withRun);
    const shown = new Set(messages.map((message) => message.client_id));
    const readMarker = useReadMarker(
        threadUrl,
        threadId ?? 0,
        threadId === null || reading ? undefined : messages.at(-1)?.id,
        data.read_marker,
    );

    const send = (message: OutgoingMessage) => {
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

    return {
        dialog,
        positioned,
        messages,
        pending: pending.filter((message) => !shown.has(message.client_id)),
        send,
        retry,
        updateRun,
        readMarker,
    };
}

export const drawerDialogClass =
    'drawer m-0 h-dvh max-h-dvh outline-none w-full max-w-full flex-col overflow-hidden border border-line bg-panel p-0 text-ink shadow-lg backdrop:bg-black/40 open:flex min-[431px]:ml-auto min-[431px]:w-[min(32rem,100vw)] min-[431px]:border-y-0 min-[431px]:border-r-0 min-[431px]:[@media(max-height:500px)]:w-full';

// Half of the screen keeps the root conversation in sight; under 26rem the replies would get no room to read.
const threadDialogClass =
    'drawer m-0 h-dvh max-h-dvh outline-none w-full max-w-full flex-col overflow-hidden border border-line bg-panel p-0 text-ink shadow-lg backdrop:bg-black/40 open:flex min-[431px]:mt-auto min-[431px]:ml-auto min-[431px]:h-[max(50dvh,26rem)] min-[431px]:w-[min(32rem,100vw)] min-[431px]:rounded-tl-xl min-[431px]:border-r-0 min-[431px]:border-b-0 min-[431px]:[@media(max-height:500px)]:w-full min-[431px]:[@media(max-height:500px)]:rounded-none';

const headerButton = 'flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink';

/**
 * A `Thread`: a drawer at the bottom right, half of the screen high (full screen up to 430 px), or the whole page.
 * Keyed by the parent `Message`.
 */
export default function ThreadDrawer({
    thread,
    rootUrl,
    rootLabel,
    closedNotice,
    agents,
    members,
    composer,
    pausedNotice,
    page = false,
    onPage,
    onClose,
}: Props) {
    const { t } = useI18n();
    const { shell } = usePage<{ shell: Shell }>().props;
    const Title = page ? 'h1' : 'h2';
    const layoutLabel = t(page ? 'thread.open_drawer' : 'thread.open_page');
    const parentId = thread.parent.id;
    const threadUrl = thread.id === null ? '' : `/workspaces/${shell.workspace.id}/channels/${thread.id}`;
    const { dialog, positioned, messages, pending, send, retry, updateRun, readMarker } = useDrawerMessages({
        reading: composer === null,
        data: thread,
        threadId: thread.id,
        threadUrl,
        postUrl: `${rootUrl}/messages/${parentId}/replies`,
        mine: (message) => message.conversation.thread_parent_message_id === parentId,
        onSent: () => {
            if (thread.id === null) {
                router.reload({ only: ['conversation'] });
            }
        },
    });
    // A reply of someone else created the `Thread` while the drawer was open: the page needs its id.
    useStreamEvent<ThreadSummary>('thread.updated', (summary) => {
        if (summary.parent_message_id === parentId && thread.id === null) {
            router.reload({ only: ['conversation'] });
        }
    });

    const content = (
        <>
            <header className="flex min-h-14 shrink-0 items-center gap-1 border-b border-line px-4">
                <div className="min-w-0 flex-1 leading-tight">
                    <Title id="thread-title" className="font-display text-lg font-semibold">
                        Thread
                    </Title>
                    <p className="truncate text-xs text-muted">{rootLabel}</p>
                </div>
                {thread.id !== null && thread.notification_level && (
                    <NotificationBell
                        url={`/workspaces/${shell.workspace.id}/channels/${thread.id}`}
                        initial={thread.notification_level}
                    />
                )}
                <button
                    type="button"
                    onClick={() => onPage(!page)}
                    aria-label={layoutLabel}
                    title={layoutLabel}
                    className={`${headerButton} min-w-11 justify-center max-[430px]:hidden`}
                >
                    {page ? <CollapseIcon /> : <ExpandIcon />}
                </button>
                <button
                    type="button"
                    onClick={() => (page ? onClose() : dialog.current?.close())}
                    className={headerButton}
                >
                    {t('common.close')}
                </button>
            </header>
            <div
                className={`${page ? 'max-h-[25%]' : 'max-h-[40%] min-[431px]:max-h-[20%]'} shrink-0 overflow-y-auto border-b border-line [@media(max-height:480px)]:max-h-[20%]`}
            >
                <ol className="p-2">
                    <ParentMessage message={thread.parent} />
                </ol>
            </div>
            <MessageList
                key={thread.messages.at(-1)?.id ?? 0}
                url={thread.id === null ? '' : `${threadUrl}/messages`}
                messages={messages}
                hasOlder={thread.has_older}
                pending={pending}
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
                composer && (
                    <>
                        {pausedNotice && (
                            <p role="status" className="border-t border-line bg-canvas px-4 py-2 text-sm text-muted">
                                {pausedNotice}
                            </p>
                        )}
                        <Composer
                            draftKey={`regents:draft:thread:${parentId}`}
                            placeholder={t('thread.reply_placeholder')}
                            agents={agents}
                            members={members}
                            mentions={composer.mentions}
                            hint={composer.hint}
                            uploadUrl={`${rootUrl}/attachments`}
                            onSend={send}
                        />
                    </>
                )
            )}
        </>
    );

    return page ? (
        <section aria-labelledby="thread-title" className="flex min-h-0 flex-1 flex-col">
            {content}
        </section>
    ) : (
        <dialog
            ref={dialog}
            aria-labelledby="thread-title"
            onClose={ownClose(onClose)}
            {...closeOnBackdrop}
            tabIndex={-1}
            className={threadDialogClass}
        >
            {content}
        </dialog>
    );
}

/** The `Message` that the `Thread` answers, read-only: who wrote it and its text. */
function ParentMessage({ message: loaded }: { message: MessagePayload }) {
    const { date, t } = useI18n();
    const [change, setChange] = useState<MessageChange>();
    useStreamEvent<MessageChange>('message.updated', (next) => next.id === loaded.id && setChange(next));
    const message = applyChange(loaded, change);
    if (message.deleted_at) {
        return (
            <li className="px-2 py-1.5 text-sm text-muted">
                <span className="italic">{t('message.deleted')}</span> ·{' '}
                {message.author.type === 'system' ? 'Regents' : message.author.name} ·{' '}
                <time dateTime={message.deleted_at}>
                    {date(message.deleted_at, { day: '2-digit', month: '2-digit', hour: '2-digit', minute: '2-digit' })}
                </time>
            </li>
        );
    }
    const streamed = (message.parts ?? []).flatMap((part) => (part.type === 'text' ? [part.text] : [])).join('\n\n');

    return (
        <li className="rounded-lg px-2 py-1.5">
            <p className="text-sm font-semibold">
                {message.author.type === 'system'
                    ? 'Regents'
                    : message.author.type === 'routine'
                      ? `Routine · ${message.author.name}`
                      : message.author.name}
            </p>
            <MessageBody body={streamed === '' ? message.body : streamed} />
        </li>
    );
}
