import { Head, useHttp, usePage } from '@inertiajs/react';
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
};

export default function Show({ conversation }: { conversation: Conversation }) {
    const showChannelList = useShowChannelList();
    const { channel } = conversation;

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
            </header>
            <Messages key={channel.id} conversation={conversation} />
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
