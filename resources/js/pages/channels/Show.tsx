import { Head, useHttp, usePage } from '@inertiajs/react';
import { type ReactNode, useCallback, useState } from 'react';

import Composer from '@/components/Composer';
import MessageList from '@/components/MessageList';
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
    const url = `/workspaces/${shell.workspace.id}/channels/${channel.id}/messages`;
    const [sent, setSent] = useState<MessagePayload[]>([]);
    const [pending, setPending] = useState<PendingMessage[]>([]);
    const http = useHttp<object, { message: MessagePayload }>();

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
                    setPending((current) => current.filter((message) => message.client_id !== client_id));
                    setSent((current) =>
                        current.some((message) => message.id === response.message.id)
                            ? current
                            : [...current, response.message],
                    );
                },
                () => mark(true),
            );
        },
        [http, url],
    );

    const send = (message: { client_id: string; body: string }) => {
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

    const loaded = new Set(conversation.messages.map((message) => message.id));

    return (
        <>
            <MessageList
                url={url}
                messages={[...conversation.messages, ...sent.filter((message) => !loaded.has(message.id))]}
                hasOlder={conversation.has_older}
                pending={pending}
                author={{ member_id: shell.member.id, name: shell.member.name }}
                onRetry={retry}
            />
            {channel.is_participant && <Composer channelId={channel.id} channelName={channel.name} onSend={send} />}
        </>
    );
}

Show.layout = (page: ReactNode) => <ShellLayout>{page}</ShellLayout>;
