import { router, useHttp } from '@inertiajs/react';
import { useRef, useState } from 'react';

import { drawerClass, fieldClass } from '@/components/AgentFormParts';
import MemberAvatar from '@/components/MemberAvatar';

type Choices = { members: { id: number; name: string }[] };

/** The "+" of the `DirectMessage`s section and its drawer: on the right, and a bottom sheet up to 430 px. */
export default function NewDirectMessageDrawer({ workspaceId }: { workspaceId: number }) {
    const dialog = useRef<HTMLDialogElement>(null);
    const [choices, setChoices] = useState<Choices | null>(null);
    const [loadFailed, setLoadFailed] = useState(false);
    const [search, setSearch] = useState('');
    const [error, setError] = useState<string | null>(null);
    const [processing, setProcessing] = useState(false);
    const http = useHttp<object, Choices>();

    const open = () => {
        dialog.current?.showModal();
        setLoadFailed(false);
        setChoices(null);
        setSearch('');
        setError(null);
        void http.get(`/workspaces/${workspaceId}/direct-messages/create`).then(setChoices, () => setLoadFailed(true));
    };

    const choose = (memberId: number) => {
        setProcessing(true);
        router.post(
            `/workspaces/${workspaceId}/direct-messages`,
            { member_id: memberId },
            {
                onSuccess: () => dialog.current?.close(),
                onError: (errors) => setError(errors.target ?? 'Não foi possível abrir a conversa.'),
                onFinish: () => setProcessing(false),
            },
        );
    };

    const query = search.trim().toLowerCase();
    const members = choices?.members.filter((member) => member.name.toLowerCase().includes(query)) ?? [];

    return (
        <>
            <button
                type="button"
                onClick={open}
                aria-label="Nova DirectMessage"
                title="Nova DirectMessage"
                className="ml-auto flex size-11 items-center justify-center rounded-lg text-lg text-muted hover:bg-canvas hover:text-ink"
            >
                +
            </button>
            <dialog ref={dialog} aria-labelledby="new-direct-message-title" className={drawerClass}>
                <div className="flex items-center justify-between gap-2 pb-4">
                    <h2 id="new-direct-message-title" className="font-display text-lg font-semibold">
                        Nova DirectMessage
                    </h2>
                    <button
                        type="button"
                        onClick={() => dialog.current?.close()}
                        className="flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink"
                    >
                        Fechar
                    </button>
                </div>
                {loadFailed && (
                    <p role="alert" className="text-sm text-danger">
                        Não foi possível abrir a lista. Feche e tente de novo.
                    </p>
                )}
                {choices === null && !loadFailed && <p className="text-sm text-muted">Carregando…</p>}
                {choices !== null && (
                    <>
                        <input
                            type="search"
                            value={search}
                            onChange={(event) => setSearch(event.target.value)}
                            aria-label="Buscar"
                            placeholder="Buscar por nome"
                            className={fieldClass}
                        />
                        {error && (
                            <p role="alert" className="mt-2 text-sm text-danger">
                                {error}
                            </p>
                        )}
                        <section aria-labelledby="direct-members-title" className="mt-3 flex flex-col gap-0.5">
                            <h3
                                id="direct-members-title"
                                className="px-2 pb-0.5 text-xs font-medium uppercase tracking-wide text-muted"
                            >
                                Members
                            </h3>
                            {members.length === 0 && (
                                <p className="px-2 py-2 text-sm text-muted">Ninguém encontrado.</p>
                            )}
                            {members.map((member) => (
                                <button
                                    key={member.id}
                                    type="button"
                                    disabled={processing}
                                    onClick={() => choose(member.id)}
                                    className="flex min-h-11 items-center gap-2.5 rounded-lg px-2 text-left text-sm hover:bg-canvas disabled:opacity-50"
                                >
                                    <MemberAvatar memberId={member.id} name={member.name} size={24} />
                                    <span className="truncate">{member.name}</span>
                                </button>
                            ))}
                        </section>
                    </>
                )}
            </dialog>
        </>
    );
}
