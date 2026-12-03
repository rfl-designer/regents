import { Head } from '@inertiajs/react';
import type { ReactNode } from 'react';

import ShellLayout, { LockIcon, useShowChannelList } from '@/layouts/ShellLayout';
import type { ChannelVisibility } from '@/types/shell';

type Conversation = {
    channel: { id: number; name: string; visibility: ChannelVisibility; is_participant: boolean };
    messages: unknown[];
    has_older: boolean;
    read_marker: { sequence: number; message_id: number } | null;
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
            <section aria-label="Mensagens" className="flex flex-1 items-center justify-center overflow-y-auto p-6">
                <p className="text-sm text-muted">Nenhuma mensagem ainda.</p>
            </section>
        </>
    );
}

Show.layout = (page: ReactNode) => <ShellLayout>{page}</ShellLayout>;
