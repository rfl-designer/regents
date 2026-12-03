import { useHttp } from '@inertiajs/react';
import { memo, useState } from 'react';

import MemberAvatar from '@/components/MemberAvatar';
import MessageBody from '@/components/MessageBody';
import type { MessagePayload, PendingMessage } from '@/types/messages';

type Props = {
    url: string;
    messages: MessagePayload[];
    hasOlder: boolean;
    pending: PendingMessage[];
    author: { member_id: number; name: string };
    onRetry: (clientId: string) => void;
};

type Page = { messages: MessagePayload[]; has_older: boolean };

export default function MessageList({ url, messages, hasOlder: initialHasOlder, pending, author, onRetry }: Props) {
    const [older, setOlder] = useState<MessagePayload[]>([]);
    const [hasOlder, setHasOlder] = useState(initialHasOlder);
    const http = useHttp<object, Page>();
    const loaded = [...older, ...messages];

    const loadOlder = () => {
        http.transform(() => ({ before: loaded[0].sequence }));
        void http.get(url).then((page) => {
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
        <section aria-label="Mensagens" className="flex flex-1 flex-col-reverse overflow-y-auto">
            <ol className="flex flex-col gap-1 p-2 min-[821px]:p-4">
                {hasOlder && (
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
                )}
                {loaded.map((message) => (
                    <MessageItem key={message.id} author={message.author} body={message.body} />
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
};

const MessageItem = memo(function MessageItem({ author, body, clientId, failed, onRetry }: ItemProps) {
    return (
        <li className="flex gap-3 rounded-lg px-2 py-1.5">
            <MemberAvatar memberId={author.member_id} name={author.name} size={36} />
            <div className="min-w-0 flex-1">
                <p className="text-sm font-semibold">{author.name}</p>
                <div className={clientId && !failed ? 'text-muted' : undefined}>
                    <MessageBody body={body} />
                </div>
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
        </li>
    );
});
