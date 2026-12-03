import { Head, Link, useHttp, usePage } from '@inertiajs/react';
import { type ReactNode, useCallback, useRef, useState } from 'react';

import Composer from '@/components/Composer';
import MessageList from '@/components/MessageList';
import { useReadMarker } from '@/hooks/useReadMarker';
import { useStreamEvent } from '@/hooks/useWorkspaceStream';
import ShellLayout, { LockIcon, useShowChannelList } from '@/layouts/ShellLayout';
import type { MessagePayload, PendingMessage } from '@/types/messages';
import type { ChannelVisibility, Shell } from '@/types/shell';

type Conversation = {
    channel: { id: number; name: string; visibility: ChannelVisibility; is_participant: boolean };
    messages: MessagePayload[];
    has_older: boolean;
    read_marker: { sequence: number | null; message_id: number | null } | null;
    addable_members: { id: number; name: string }[];
};

export default function Show({ conversation }: { conversation: Conversation }) {
    const { shell } = usePage<{ shell: Shell }>().props;
    const showChannelList = useShowChannelList();
    const { channel } = conversation;
    const url = `/workspaces/${shell.workspace.id}/channels/${channel.id}`;

    return (
        <>
            <Head title={channel.name} />
            <header className="flex min-h-14 items-center gap-2 border-b border-line px-2 min-[821px]:px-4">
                <button
                    type="button"
                    onClick={showChannelList}
                    className="flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink min-[821px]:hidden"
                >
                    ← Voltar
                </button>
                <h1 className="truncate font-display text-lg font-semibold">
                    <span aria-hidden="true" className="mr-1 font-mono text-muted">
                        {channel.visibility === 'private' ? <LockIcon /> : '#'}
                    </span>
                    {channel.name}
                </h1>
                {channel.is_participant && (
                    <div className="ml-auto flex shrink-0 items-center gap-1">
                        {channel.visibility === 'private' && (
                            <AddPeople url={`${url}/participants`} members={conversation.addable_members} />
                        )}
                        <Link
                            href={`${url}/participation`}
                            method="delete"
                            as="button"
                            className="flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink"
                        >
                            Sair do canal
                        </Link>
                    </div>
                )}
            </header>
            <Messages key={channel.id} conversation={conversation} />
            {!channel.is_participant && (
                <div className="flex flex-col items-center gap-2 border-t border-line p-4 text-center">
                    <p className="text-sm text-muted">Você não participa deste canal.</p>
                    <Link
                        href={`${url}/participation`}
                        method="post"
                        as="button"
                        className="flex min-h-11 items-center rounded-lg bg-accent px-6 font-medium text-on-accent"
                    >
                        Entrar
                    </Link>
                </div>
            )}
        </>
    );
}

function AddPeople({ url, members }: { url: string; members: Conversation['addable_members'] }) {
    return (
        <>
            <button
                type="button"
                popoverTarget="add-people"
                className="flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink"
            >
                Adicionar pessoas
            </button>
            <div
                id="add-people"
                popover="auto"
                aria-label="Adicionar pessoas"
                className="inset-auto top-14 right-2 m-0 max-h-[60dvh] w-64 overflow-y-auto rounded-xl border border-line bg-panel p-2 text-ink shadow-lg"
            >
                {members.length === 0 ? (
                    <p className="p-2 text-sm text-muted">Todos os membros já participam.</p>
                ) : (
                    members.map((member) => (
                        <Link
                            key={member.id}
                            href={url}
                            method="post"
                            data={{ member_id: member.id }}
                            as="button"
                            className="flex min-h-11 w-full items-center rounded-lg px-2 text-left text-sm hover:bg-canvas"
                        >
                            {member.name}
                        </Link>
                    ))
                )}
            </div>
        </>
    );
}

/** Keyed by `Channel`, so the pending and loaded `Message`s never leak into another one. */
function Messages({ conversation }: { conversation: Conversation }) {
    const { shell } = usePage<{ shell: Shell }>().props;
    const { channel } = conversation;
    const channelUrl = `/workspaces/${shell.workspace.id}/channels/${channel.id}`;
    const url = `${channelUrl}/messages`;
    const [sent, setSent] = useState<MessagePayload[]>([]);
    const [pending, setPending] = useState<PendingMessage[]>([]);
    const http = useHttp<object, { message: MessagePayload }>();

    const confirm = useCallback((message: MessagePayload) => {
        setPending((current) => current.filter((pending) => pending.client_id !== message.client_id));
        setSent((current) =>
            current.some((sent) => sent.id === message.id)
                ? current
                : [...current, message].sort((a, b) => a.sequence - b.sequence),
        );
    }, []);

    useStreamEvent<MessagePayload>('message.created', (message) => {
        if (message.channel_id === channel.id) {
            confirm(message);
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
            http.post(url).then(
                (response) => {
                    if (!response) {
                        return mark(true);
                    }
                    confirm(response.message);
                },
                () => mark(true),
            );
        },
        [http, url, confirm],
    );

    // The divider and the "Mais de 50 novas" bar stay where the conversation opened until it closes.
    const [marker] = useState(() =>
        (shell.channels.find((item) => item.id === channel.id)?.unread_count ?? 0) > 0
            ? (conversation.read_marker?.sequence ?? 0)
            : null,
    );
    const positioned = useRef(false);

    const send = (message: { client_id: string; body: string }) => {
        readMarker.resume();
        setPending((current) => [...current, { ...message, failed: false }]);
        publish(message);
    };

    const retry = useCallback(
        (clientId: string) => {
            const message = pending.find((message) => message.client_id === clientId);
            if (message) {
                publish(message);
            }
        },
        [pending, publish],
    );

    // The loaded window is the newest 50 when it loads, so an older `sent` one is in it or before it.
    const lastLoaded = conversation.messages.at(-1)?.sequence ?? 0;
    const messages = [...conversation.messages, ...sent.filter((message) => message.sequence > lastLoaded)];
    const shown = new Set(messages.map((message) => message.client_id));
    const readMarker = useReadMarker(channelUrl, channel.id, messages.at(-1)?.id, conversation.read_marker);

    return (
        <>
            <MessageList
                // A reload with newer `Message`s replaces the window and drops the older pages loaded before.
                key={conversation.messages.at(-1)?.id ?? 0}
                url={url}
                messages={messages}
                hasOlder={conversation.has_older}
                pending={pending.filter((message) => !shown.has(message.client_id))}
                author={{ member_id: shell.member.id, name: shell.member.name }}
                onRetry={retry}
                marker={marker}
                positioned={positioned}
                listRef={readMarker.track}
                onMarkUnread={readMarker.markUnread}
            />
            {channel.is_participant && <Composer channelId={channel.id} channelName={channel.name} onSend={send} />}
        </>
    );
}

Show.layout = (page: ReactNode) => <ShellLayout>{page}</ShellLayout>;
