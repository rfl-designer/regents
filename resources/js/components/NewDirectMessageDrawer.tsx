import { router, useHttp } from '@inertiajs/react';
import { useEffect, useRef, useState } from 'react';

import AgentAvatar from '@/components/AgentAvatar';

import { drawerClass, fieldClass } from '@/components/AgentFormParts';
import MemberAvatar from '@/components/MemberAvatar';
import { closeOnBackdrop } from '@/lib/dialogs';
import { useI18n } from '@/lib/i18n';
import type { Kit } from '@/types/agents';

type AgentChoice = {
    id: number;
    name: string;
    kit: Kit;
    paused: boolean;
    device_name: string | null;
    owner_name: string | null;
    direct_message_id: number | null;
};

type Choices = {
    members: { id: number; name: string }[];
    agents: AgentChoice[];
};

type Props = {
    workspaceId: number;
    /** An `Agent` to open the drawer for, at the step that warns where its `Message`s go. */
    agentId?: number | null;
    onClose?: () => void;
    /** `false` renders only the drawer, for a place that opens it by `agentId` (the collapsed sidebar). */
    trigger?: boolean;
};

/** The "+" of the `DirectMessage`s section and its drawer: on the right, and a bottom sheet up to 430 px. */
export default function NewDirectMessageDrawer({ workspaceId, agentId = null, onClose, trigger = true }: Props) {
    const { t } = useI18n();
    const dialog = useRef<HTMLDialogElement>(null);
    const [choices, setChoices] = useState<Choices | null>(null);
    const [loadFailed, setLoadFailed] = useState(false);
    const [search, setSearch] = useState('');
    const [error, setError] = useState<string | null>(null);
    const [processing, setProcessing] = useState(false);
    const [warned, setWarned] = useState<AgentChoice | null>(null);
    const http = useHttp<object, Choices>();

    const open = (forAgent: number | null = null) => {
        dialog.current?.showModal();
        setLoadFailed(false);
        setChoices(null);
        setSearch('');
        setError(null);
        setWarned(null);
        void http.get(`/workspaces/${workspaceId}/direct-messages/create`).then(
            (loaded) => {
                setChoices(loaded);
                const agent = loaded.agents.find((item) => item.id === forAgent);
                if (agent) {
                    chooseAgent(agent);
                }
            },
            () => setLoadFailed(true),
        );
    };

    useEffect(() => {
        if (agentId !== null) {
            open(agentId);
        }
        // Only a new `agentId` opens the drawer.
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [agentId]);

    const chooseMember = (memberId: number) => post({ member_id: memberId });

    const chooseAgent = (agent: AgentChoice) => {
        if (agent.direct_message_id === null) {
            setWarned(agent);

            return;
        }
        dialog.current?.close();
        router.visit(`/workspaces/${workspaceId}/channels/${agent.direct_message_id}`);
    };

    const post = (target: { member_id: number } | { agent_id: number }) => {
        setProcessing(true);
        router.post(`/workspaces/${workspaceId}/direct-messages`, target, {
            onSuccess: () => dialog.current?.close(),
            onError: (errors) => setError(errors.target ?? t('dm.open_failed')),
            onFinish: () => setProcessing(false),
        });
    };

    const query = search.trim().toLowerCase();
    const members = choices?.members.filter((member) => member.name.toLowerCase().includes(query)) ?? [];
    const agents = choices?.agents.filter((agent) => agent.name.toLowerCase().includes(query)) ?? [];

    return (
        <>
            {trigger && (
                <button
                    type="button"
                    onClick={() => open()}
                    aria-label={t('dm.new')}
                    title={t('dm.new')}
                    className="ml-auto flex size-11 items-center justify-center rounded-lg text-lg text-muted hover:bg-canvas hover:text-ink"
                >
                    +
                </button>
            )}
            <dialog
                ref={dialog}
                aria-labelledby="new-direct-message-title"
                onClose={onClose}
                {...closeOnBackdrop}
                className={drawerClass}
            >
                <div className="flex items-center justify-between gap-2 pb-4">
                    <h2 id="new-direct-message-title" className="font-display text-lg font-semibold">
                        {t('dm.new')}
                    </h2>
                    <button
                        type="button"
                        onClick={() => dialog.current?.close()}
                        className="flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink"
                    >
                        {t('common.close')}
                    </button>
                </div>
                {loadFailed && (
                    <p role="alert" className="text-sm text-danger">
                        {t('dm.list_failed')}
                    </p>
                )}
                {choices === null && !loadFailed && <p className="text-sm text-muted">{t('messages.loading')}</p>}
                {warned !== null && (
                    <div className="flex flex-col gap-3">
                        <p className="flex items-center gap-2 text-sm font-medium">
                            <AgentAvatar kit={warned.kit} size={24} ring="idle" agentId={warned.id} />@{warned.name}
                        </p>
                        <p className="rounded-lg border border-line p-3 text-sm">
                            {warned.device_name === null || warned.owner_name === null
                                ? t('agent.unbound')
                                : t('dm.warning', { device: warned.device_name, owner: warned.owner_name })}
                        </p>
                        {error && (
                            <p role="alert" className="text-sm text-danger">
                                {error}
                            </p>
                        )}
                        <div className="flex justify-end gap-2">
                            <button
                                type="button"
                                onClick={() => setWarned(null)}
                                className="min-h-11 rounded-lg px-4 text-sm text-muted hover:text-ink"
                            >
                                {t('common.back')}
                            </button>
                            <button
                                type="button"
                                disabled={processing}
                                onClick={() => post({ agent_id: warned.id })}
                                className="min-h-11 rounded-lg bg-accent px-4 text-sm font-semibold text-on-accent disabled:opacity-50"
                            >
                                {t('dm.open')}
                            </button>
                        </div>
                    </div>
                )}
                {choices !== null && warned === null && (
                    <>
                        <input
                            type="search"
                            value={search}
                            onChange={(event) => setSearch(event.target.value)}
                            aria-label={t('wiki.search')}
                            placeholder={t('dm.search_placeholder')}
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
                            {members.length === 0 && <p className="px-2 py-2 text-sm text-muted">{t('dm.nobody')}</p>}
                            {members.map((member) => (
                                <button
                                    key={member.id}
                                    type="button"
                                    disabled={processing}
                                    onClick={() => chooseMember(member.id)}
                                    className="flex min-h-11 items-center gap-2.5 rounded-lg px-2 text-left text-sm hover:bg-canvas disabled:opacity-50"
                                >
                                    <MemberAvatar memberId={member.id} name={member.name} size={24} />
                                    <span className="truncate">{member.name}</span>
                                </button>
                            ))}
                        </section>
                        <section aria-labelledby="direct-agents-title" className="mt-3 flex flex-col gap-0.5">
                            <h3
                                id="direct-agents-title"
                                className="px-2 pb-0.5 text-xs font-medium uppercase tracking-wide text-muted"
                            >
                                Agents
                            </h3>
                            {agents.length === 0 && (
                                <p className="px-2 py-2 text-sm text-muted">{t('dm.none_agents')}</p>
                            )}
                            {agents.map((agent) => (
                                <button
                                    key={agent.id}
                                    type="button"
                                    disabled={processing}
                                    onClick={() => chooseAgent(agent)}
                                    className="flex min-h-11 items-center gap-2.5 rounded-lg px-2 text-left text-sm hover:bg-canvas disabled:opacity-50"
                                >
                                    <AgentAvatar kit={agent.kit} size={24} ring="idle" agentId={agent.id} />
                                    <span className="truncate">{agent.name}</span>
                                    {agent.paused && <span className="text-xs text-muted">{t('shell.paused')}</span>}
                                </button>
                            ))}
                        </section>
                    </>
                )}
            </dialog>
        </>
    );
}
