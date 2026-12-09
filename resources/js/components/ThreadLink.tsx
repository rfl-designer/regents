import AgentAvatar from '@/components/AgentAvatar';
import MemberAvatar from '@/components/MemberAvatar';
import type { MessagePayload, ThreadSummary } from '@/types/messages';

/** What the stream changed in a `Thread` since the props: its newer summary, and the unread count that moved with it. */
export type ThreadUpdate = {
    summary?: ThreadSummary;
    /** Replies of others that arrived after `unread`, or after the props when `unread` is absent. */
    added: number;
    /** The count that a `read_marker.updated` of the `Thread` brought. */
    unread?: number;
};

/** The `thread` of a `Message` now: the props' one, moved by the updates of the stream. `updates` is by `Thread` id. */
export function currentThread(message: MessagePayload, updates: Record<number, ThreadUpdate>): ThreadSummary | null {
    const base = message.thread;
    const update = base
        ? updates[base.id]
        : Object.values(updates).find((item) => item.summary?.parent_message_id === message.id);
    const summary = update?.summary ?? base;
    if (!update || !summary) {
        return base;
    }
    const known = update.unread ?? base?.unread_count ?? null;

    return {
        ...summary,
        unread_count: known === null ? null : known + update.added,
    };
}

const time = new Intl.DateTimeFormat('pt-BR', {
    hour: '2-digit',
    minute: '2-digit',
});

/** "↳ N respostas · hora" under a root `Message`, with the latest authors and the replies the `Member` hasn't read. */
export function ThreadLink({
    messageId,
    thread,
    onOpen,
}: {
    messageId: number;
    thread: ThreadSummary;
    onOpen: (messageId: number) => void;
}) {
    const news = thread.unread_count ?? 0;

    return (
        <button
            type="button"
            onClick={() => onOpen(messageId)}
            className="-ml-2 flex min-h-11 max-w-full items-center gap-2 rounded-lg px-2 text-sm text-accent hover:bg-canvas"
        >
            <span className="flex shrink-0 -space-x-1.5">
                {thread.authors.map((author) =>
                    author.type === 'member' ? (
                        <MemberAvatar
                            key={`m${author.member_id}`}
                            memberId={author.member_id}
                            name={author.name}
                            size={20}
                        />
                    ) : (
                        <AgentAvatar
                            key={`a${author.agent_id}`}
                            kit={author.kit}
                            size={20}
                            ring="idle"
                            agentId={author.agent_id}
                        />
                    ),
                )}
            </span>
            <span className="truncate">
                ↳ {thread.reply_count} {thread.reply_count === 1 ? 'resposta' : 'respostas'}
                <span className="text-muted"> · {time.format(new Date(thread.last_reply_at))}</span>
                {news > 0 && (
                    <span className="font-semibold text-danger">
                        {' '}
                        · {news} {news === 1 ? 'nova' : 'novas'}
                    </span>
                )}
            </span>
        </button>
    );
}

/** The action that opens the drawer of a `Message` without a `Thread`. */
export function ThreadReply({ messageId, onOpen }: { messageId: number; onOpen: (messageId: number) => void }) {
    return (
        <button
            type="button"
            onClick={() => onOpen(messageId)}
            className="min-h-11 shrink-0 rounded-lg px-2 text-xs text-muted transition-colors duration-200 ease-ui hover:text-ink max-lg:hidden pointer-fine:opacity-0 group-hover:opacity-100 focus-visible:opacity-100"
        >
            Responder em Thread
        </button>
    );
}
