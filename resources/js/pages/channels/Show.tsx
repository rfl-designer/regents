import { Head, Link, router, useForm, useHttp, usePage } from '@inertiajs/react';
import { type ReactNode, useCallback, useEffect, useEffectEvent, useRef, useState } from 'react';

import ChannelRoots, { type ChannelRootRow } from '@/components/ChannelRoots';
import CliChip from '@/components/CliChip';
import AgentAvatar from '@/components/AgentAvatar';
import { BoardLens, BoardStrip } from '@/components/Board';
import TaskDrawer from '@/components/TaskDrawer';
import Composer from '@/components/Composer';
import type { MemberMention } from '@/components/MentionAutocomplete';
import MemberAvatar from '@/components/MemberAvatar';
import NotificationBell from '@/components/NotificationBell';
import MessageList from '@/components/MessageList';
import { PathCard, useFirstMention } from '@/components/Onboarding';
import SessionMenu, { type SessionAgent } from '@/components/SessionMenu';
import ThreadDrawer, { type ThreadData } from '@/components/ThreadDrawer';
import type { ThreadUpdate } from '@/components/ThreadLink';
import { type ReadMarkerState, useReadMarker } from '@/hooks/useReadMarker';
import { closeNotificationsOf } from '@/lib/badges';
import { approvalStore } from '@/hooks/useApprovals';
import { runStore } from '@/hooks/useRunParts';
import { useStreamEvent } from '@/hooks/useWorkspaceStream';
import ShellLayout, { BackToList, LockIcon, ringOf } from '@/layouts/ShellLayout';
import { closeOnBackdrop } from '@/lib/dialogs';
import { type Translate, useI18n } from '@/lib/i18n';
import type { AddableAgent, AgentUpdate, ChannelAgent } from '@/types/agents';
import type { ApprovalPayload } from '@/types/approvals';
import type { Board, OpenTask } from '@/types/board';
import type { MessagePayload, OutgoingMessage, PendingMessage, ThreadSummary } from '@/types/messages';
import type { RunPayload } from '@/types/runs';
import type { ChannelVisibility, ConversationKind, DirectInfo, EffectiveLevel, Shell } from '@/types/shell';
import { queryParam } from '@/lib/query';

type SessionReset = { agent_id: number; conversation_id: number; member_name: string; at: string };

type Conversation = {
    channel: {
        id: number;
        name: string;
        visibility: ChannelVisibility;
        kind: ConversationKind;
        direct: DirectInfo | null;
        is_participant: boolean;
    };
    messages: MessagePayload[];
    has_older: boolean;
    read_marker: { sequence: number | null; message_id: number | null } | null;
    /** The level that counts for the `Member` here; `null` outside the conversation. */
    notification_level: EffectiveLevel | null;
    /** The other `Member`s of the conversation, for the `@` autocomplete. */
    members: MemberMention[];
    /** The open `Thread`, from `?thread=<id of the parent Message>`. */
    thread: ThreadData | null;
    addable_members: { id: number; name: string }[];
    agents: ChannelAgent[];
    addable_agents: AddableAgent[];
    /** The `Agent`s with a `Session` in this conversation. */
    session_agent_ids: number[];
};

type ShowProps = {
    conversation: Conversation;
    board?: Board | null;
    task?: OpenTask | null;
    can_create_board?: boolean;
    channel_roots?: ChannelRootRow[] | null;
};

export default function Show({
    conversation,
    board = null,
    task = null,
    can_create_board = false,
    channel_roots = null,
}: ShowProps) {
    const { t } = useI18n();
    const { shell } = usePage<{ shell: Shell }>().props;
    const page = usePage();
    const { channel } = conversation;
    const url = `/workspaces/${shell.workspace.id}/channels/${channel.id}`;
    const agents = useChannelAgents(conversation);
    const openThreadId = conversation.thread?.id ?? null;
    useEffect(() => {
        void closeNotificationsOf(channel.id);
        if (openThreadId !== null) {
            void closeNotificationsOf(openThreadId);
        }
    }, [channel.id, openThreadId]);
    useStreamEvent<ApprovalPayload>('approval.updated', (approval) => approvalStore.apply(approval));
    const sessionAgents = useSessionAgents(conversation);
    const [addAgent, setAddAgent] = useState(0);
    const wide = 'flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink cramped:hidden';
    const entry =
        'flex min-h-11 w-full items-center rounded-lg px-2 text-left text-sm transition-colors duration-200 ease-ui hover:bg-canvas';
    useEffect(() => {
        if (task) {
            runStore.rebase(task.messages);
            approvalStore.rebase(task.messages);
        }
    }, [task]);
    const other = otherMember(conversation, shell);
    const directAgent = channel.direct?.agent ?? null;
    const focus = useFocus();
    const lens = board !== null && queryParam(page.url, 'view') === 'board';
    const threadPage = useThreadPage(conversation);
    const openedTask = task && board?.tasks.find((item) => item.id === task.id);
    const visit = (query: string, only: string[]) =>
        router.visit(`${url}${query}`, { only, preserveState: true, preserveScroll: true });
    const openTask = (id: number) => visit(`?${lens ? 'view=board&' : ''}task=${id}`, ['task']);

    return (
        <>
            <Head title={directAgent ? `@${directAgent.name}` : (other?.name ?? channel.name)} />
            {/* The `Thread` page has its own header: one title on the page. */}
            <header
                hidden={threadPage}
                className="flex min-h-14 flex-wrap items-center gap-2 border-b max-sm:flex-nowrap border-line px-2 min-[821px]:px-4 [@media(min-width:821px)_and_(max-height:500px)]:flex-nowrap"
            >
                <BackToList className="flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink min-[821px]:hidden" />
                {directAgent ? (
                    <DirectAgentHeader agent={directAgent} />
                ) : other ? (
                    <h1 className="flex min-w-0 items-center gap-2 font-display text-lg font-semibold">
                        <MemberAvatar memberId={other.id} name={other.name} size={28} />
                        <span className="truncate">{other.name}</span>
                    </h1>
                ) : (
                    <h1 className="min-w-0 truncate font-display text-lg font-semibold max-[299px]:wrap-anywhere max-[299px]:whitespace-normal [@media(min-width:821px)_and_(max-height:500px)]:max-w-[50%] [@media(min-width:821px)_and_(max-height:500px)]:shrink-0">
                        <span aria-hidden="true" className="mr-1 font-mono text-muted">
                            {channel.visibility === 'private' ? <LockIcon /> : '#'}
                        </span>
                        {channel.name}
                    </h1>
                )}
                {channel.is_participant && channel.kind === 'direct' && directAgent && (
                    <div className="ml-auto flex items-center">
                        {conversation.notification_level && (
                            <NotificationBell url={url} initial={conversation.notification_level} />
                        )}
                        <Link
                            href={`/workspaces/${shell.workspace.id}/routines?channel=${channel.id}`}
                            className="flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink"
                        >
                            Routines
                        </Link>
                        {shell.channel_files && (
                            <Link
                                href={`${url}/attachments`}
                                className="flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink"
                            >
                                {t('files.title')}
                            </Link>
                        )}
                        {sessionAgents.length > 0 && (
                            <SessionMenu url={`${url}/agents`} agents={sessionAgents} onMissing={reloadConversation} />
                        )}
                    </div>
                )}
                {channel.is_participant &&
                    channel.kind === 'direct' &&
                    !directAgent &&
                    conversation.notification_level && (
                        <div className="ml-auto flex items-center">
                            {shell.channel_files && (
                                <Link
                                    href={`${url}/attachments`}
                                    className="flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink"
                                >
                                    {t('files.title')}
                                </Link>
                            )}
                            <NotificationBell url={url} initial={conversation.notification_level} />
                        </div>
                    )}
                {board && (
                    <div
                        role="group"
                        aria-label={t('channel.view')}
                        className="flex rounded-lg border border-line max-sm:hidden"
                    >
                        {[
                            { id: 'conversation', label: t('channel.conversation'), query: '', on: !lens },
                            { id: 'board', label: 'Board', query: '?view=board', on: lens },
                        ].map((view) => (
                            <button
                                key={view.id}
                                type="button"
                                aria-pressed={view.on}
                                onClick={() => visit(view.query, ['conversation', 'board', 'task'])}
                                className={`min-h-11 rounded-md px-3 text-sm ${view.on ? 'bg-canvas font-semibold' : 'text-muted hover:text-ink'}`}
                            >
                                {view.label}
                            </button>
                        ))}
                    </div>
                )}
                {channel.is_participant && channel.kind === 'channel' && (
                    <div className="ml-auto flex flex-wrap items-center justify-end gap-1 [@media(min-width:821px)_and_(max-height:500px)]:min-w-0 [@media(min-width:821px)_and_(max-height:500px)]:flex-nowrap [@media(min-width:821px)_and_(max-height:500px)]:overflow-x-auto [@media(min-width:821px)_and_(max-height:500px)]:[&>*]:shrink-0">
                        {conversation.notification_level && (
                            <NotificationBell url={url} initial={conversation.notification_level} />
                        )}
                        <Link href={`/workspaces/${shell.workspace.id}/wiki?channel=${channel.id}`} className={wide}>
                            Wiki
                        </Link>
                        <Link
                            href={`/workspaces/${shell.workspace.id}/routines?channel=${channel.id}`}
                            className={wide}
                        >
                            Routines
                        </Link>
                        {shell.channel_files && (
                            <Link
                                href={`${url}/attachments`}
                                className={wide.replace('cramped:hidden', 'max-lg:hidden')}
                            >
                                {t('files.title')}
                            </Link>
                        )}
                        {!board && can_create_board && (
                            <Link href={`${url}/board`} method="post" as="button" className={wide}>
                                {t('channel.create_board')}
                            </Link>
                        )}
                        {channel.visibility === 'private' && (
                            <AddPeople url={`${url}/participants`} members={conversation.addable_members} />
                        )}
                        <ChannelAgents url={`${url}/agents`} agents={agents} />
                        {channel_roots && (
                            <>
                                <button type="button" popoverTarget="channel-roots" className={wide}>
                                    {t('channel.roots')}
                                </button>
                                <ChannelRoots
                                    url={url}
                                    devicesUrl={`/workspaces/${shell.workspace.id}/devices`}
                                    rows={channel_roots}
                                />
                            </>
                        )}
                        <AddAgent url={`${url}/agents`} agents={conversation.addable_agents} openSignal={addAgent} />
                        <Link href={`${url}/participation`} method="delete" as="button" className={wide}>
                            {t('channel.leave')}
                        </Link>
                        <SessionMenu
                            url={`${url}/agents`}
                            agents={sessionAgents}
                            onMissing={reloadConversation}
                            leave={
                                <Link
                                    href={`${url}/participation`}
                                    method="delete"
                                    as="button"
                                    className={`${entry} text-danger`}
                                >
                                    {t('channel.leave')}
                                </Link>
                            }
                        >
                            <Link
                                href={`/workspaces/${shell.workspace.id}/wiki?channel=${channel.id}`}
                                className={entry}
                            >
                                Wiki
                            </Link>
                            <Link
                                href={`/workspaces/${shell.workspace.id}/routines?channel=${channel.id}`}
                                className={entry}
                            >
                                Routines
                            </Link>
                            {shell.channel_files && (
                                <Link href={`${url}/attachments`} className={`${entry} lg:hidden`}>
                                    {t('files.title')}
                                </Link>
                            )}
                            {!board && can_create_board && (
                                <Link href={`${url}/board`} method="post" as="button" className={entry}>
                                    {t('channel.create_board')}
                                </Link>
                            )}
                            {channel.visibility === 'private' && (
                                <button type="button" onClick={() => openFromMenu('add-people')} className={entry}>
                                    {t('channel.add_people')}
                                </button>
                            )}
                            {agents.length > 0 && (
                                <button type="button" onClick={() => openFromMenu('channel-agents')} className={entry}>
                                    {t('channel.agents_count', { count: agents.length })}
                                </button>
                            )}
                            {channel_roots && (
                                <button type="button" onClick={() => openFromMenu('channel-roots')} className={entry}>
                                    {t('channel.roots')}
                                </button>
                            )}
                            <button
                                type="button"
                                onClick={() => {
                                    document.getElementById('session-menu')?.hidePopover();
                                    setAddAgent((n) => n + 1);
                                }}
                                className={entry}
                            >
                                {t('channel.add_agent')}
                            </button>
                        </SessionMenu>
                    </div>
                )}
            </header>
            {board && !lens && !threadPage && (
                <BoardStrip
                    board={board}
                    agents={agents}
                    onOpenTask={openTask}
                    onOpenBoard={() => visit('?view=board', ['conversation', 'board', 'task'])}
                />
            )}
            {lens ? (
                <BoardLens
                    key={channel.id}
                    board={board}
                    url={url}
                    agents={agents}
                    onOpenTask={openTask}
                    onClose={() => visit('', ['conversation', 'board', 'task'])}
                />
            ) : (
                <Messages key={`${channel.id}:${focus}`} conversation={conversation} agents={agents} />
            )}
            {board && task && openedTask && (
                <TaskDrawer
                    // Not the bare id: the `BoardLens` beside it has the id of the `Channel` as its key.
                    key={`task:${task.id}`}
                    task={openedTask}
                    open={task}
                    board={board}
                    url={url}
                    agents={agents}
                    members={conversation.members}
                    onClose={() => visit(lens ? '?view=board' : '', ['task'])}
                />
            )}
            {!channel.is_participant && (
                <div className="flex flex-col items-center gap-2 border-t border-line p-4 text-center">
                    <p className="text-sm text-muted">{t('channel.not_in')}</p>
                    <Link
                        href={`${url}/participation`}
                        method="post"
                        as="button"
                        className="flex min-h-11 items-center rounded-lg bg-accent px-6 font-medium text-on-accent press"
                    >
                        {t('channel.join')}
                    </Link>
                </div>
            )}
        </>
    );
}

function reloadConversation() {
    router.reload({ only: ['conversation'] });
}

/** The `Agent`s with a `Session` in the open conversation, kept current by the `Run`s of the stream until the next reload. */
function useSessionAgents(conversation: Conversation): SessionAgent[] {
    const { shell } = usePage<{ shell: Shell }>().props;
    const [ids, setIds] = useState(conversation.session_agent_ids);
    const [source, setSource] = useState(conversation.session_agent_ids);
    if (source !== conversation.session_agent_ids) {
        setSource(conversation.session_agent_ids);
        setIds(conversation.session_agent_ids);
    }

    useStreamEvent<RunPayload>('run.updated', (run) => {
        if (run.channel_id === conversation.channel.id) {
            setIds((current) => (current.includes(run.agent_id) ? current : [...current, run.agent_id]));
        }
    });

    return ids.flatMap((id) => {
        const agent = shell.agents.find((item) => item.id === id);

        return agent ? [{ id, name: agent.name }] : [];
    });
}

/** The header of a `DirectMessage` with an `Agent`: who it is and where its `Message`s go. */
function DirectAgentHeader({ agent }: { agent: NonNullable<DirectInfo['agent']> }) {
    const { t } = useI18n();
    const { shell } = usePage<{ shell: Shell }>().props;
    const live = shell.agents.find((item) => item.id === agent.id);

    return (
        <div className="flex min-w-0 items-center gap-2.5 py-1">
            <AgentAvatar kit={agent.kit} size={32} ring={live ? ringOf(live) : 'idle'} agentId={agent.id} />
            <div className="flex min-w-0 flex-col leading-tight">
                <h1 className="truncate font-display text-lg font-semibold">
                    @{agent.name} {live && <CliChip cli={live.cli} />}
                </h1>
                <p className="truncate text-xs text-muted">
                    {agent.device_name === null || agent.owner_name === null
                        ? t('agent.unbound')
                        : t('channel.messages_go', { device: agent.device_name, owner: agent.owner_name })}
                </p>
            </div>
        </div>
    );
}

function composerPlaceholder(t: Translate, channelName: string, otherName?: string, agentName?: string): string {
    if (agentName) {
        return t('channel.message_to_agent', { name: agentName });
    }

    return otherName
        ? t('channel.message_to', { name: otherName })
        : t('channel.message_to_channel', { name: channelName });
}

/** The name of the conversation that holds a `Thread`. */
function rootLabel(t: Translate, channel: Conversation['channel'], other: { name: string } | null): string {
    if (channel.direct?.agent) {
        return t('channel.dm_agent', { name: channel.direct.agent.name });
    }

    return other ? t('channel.dm_member', { name: other.name }) : `#${channel.name}`;
}

/** What the composer of a `Thread` offers, by its root: no `@` in a `DirectMessage`, a hint of who answers in a `Channel`. */
function threadComposer(
    t: Translate,
    channel: Conversation['channel'],
    agents: ChannelAgent[],
    agentIds: number[],
    paused: boolean,
): { mentions: boolean; hint: string | null } {
    const directAgent = channel.direct?.agent;
    if (channel.kind === 'direct') {
        return {
            mentions: false,
            hint: directAgent && !paused ? t('channel.every_message', { name: directAgent.name }) : null,
        };
    }
    const only = agentIds.length === 1 ? agents.find((agent) => agent.id === agentIds[0]) : undefined;

    return {
        mentions: true,
        hint: only ? t('task.hint_agent', { name: only.name }) : t('task.hint_mention'),
    };
}

/** The other `Member` of a `DirectMessage` with a `Member`; `null` in any other conversation. */
function otherMember(conversation: Conversation, shell: Shell) {
    const { direct } = conversation.channel;

    return direct?.members.find((member) => member.id !== shell.member.id) ?? null;
}

/** The `Agent`s of the `Channel` from the props, kept current by `agent.updated` and `run.updated` until the next reload. */
function useChannelAgents(conversation: Conversation): ChannelAgent[] {
    const [agents, setAgents] = useState(conversation.agents);
    const [source, setSource] = useState(conversation.agents);
    if (source !== conversation.agents) {
        setSource(conversation.agents);
        setAgents(conversation.agents);
    }

    useStreamEvent<AgentUpdate>('agent.updated', (update) =>
        setAgents((current) => current.map((agent) => (agent.id === update.id ? { ...agent, ...update } : agent))),
    );
    useStreamEvent<RunPayload>('run.updated', (run) => {
        if (run.channel_id === conversation.channel.id) {
            const active = run.status === 'queued' || run.status === 'running';
            setAgents((current) =>
                current.map((agent) => (agent.id === run.agent_id ? { ...agent, has_active_run: active } : agent)),
            );
        }
    });

    return agents;
}

function AddPeople({ url, members }: { url: string; members: Conversation['addable_members'] }) {
    const { t } = useI18n();

    return (
        <>
            <button
                type="button"
                popoverTarget="add-people"
                className="flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink cramped:hidden"
            >
                {t('channel.add_people')}
            </button>
            <div
                id="add-people"
                popover="auto"
                aria-label={t('channel.add_people')}
                className="inset-auto top-14 right-2 m-0 max-h-[60dvh] w-64 overflow-y-auto rounded-xl border border-line bg-panel p-2 text-ink shadow-lg"
            >
                {members.length === 0 ? (
                    <p className="p-2 text-sm text-muted">{t('channel.all_members_in')}</p>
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

/** The `Agent`s of the `Channel`, each with the action to remove it, but the `Maestro`, which stays in every `Channel`. */
function ChannelAgents({ url, agents }: { url: string; agents: ChannelAgent[] }) {
    const { t } = useI18n();
    if (agents.length === 0) {
        return null;
    }

    return (
        <>
            <button
                type="button"
                popoverTarget="channel-agents"
                className="flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink cramped:hidden"
            >
                {t('channel.agents_count', { count: agents.length })}
            </button>
            <div
                id="channel-agents"
                popover="auto"
                aria-label={t('channel.agents_of')}
                className="inset-auto top-14 right-2 m-0 max-h-[60dvh] w-[min(22rem,calc(100vw-1rem))] overflow-y-auto rounded-xl border border-line bg-panel p-2 text-ink shadow-lg"
            >
                {agents.map((agent) => (
                    <div key={agent.id} className="flex min-h-11 items-center gap-2 rounded-lg px-2">
                        <AgentAvatar kit={agent.kit} size={24} ring={ringOf(agent)} agentId={agent.id} />
                        <span className="min-w-0 flex-1 truncate text-sm">
                            {agent.name} <CliChip cli={agent.cli} />
                            {agent.paused && <span className="ml-1.5 text-xs text-muted">{t('shell.paused')}</span>}
                        </span>
                        {!agent.is_maestro && <RemoveAgent url={`${url}/${agent.id}`} agent={agent} />}
                    </div>
                ))}
            </div>
        </>
    );
}

/** Removes the `Agent` from the `Channel`. With a `Run` in progress it asks first, because removing stops the `Run`. */
function RemoveAgent({ url, agent }: { url: string; agent: ChannelAgent }) {
    const { t } = useI18n();
    const dialog = useRef<HTMLDialogElement>(null);
    const style = 'flex min-h-11 shrink-0 items-center rounded-lg px-2 text-sm text-muted hover:text-ink';
    const label = t('channel.remove_named', { name: agent.name });

    if (!agent.has_active_run) {
        return (
            <Link href={url} method="delete" as="button" aria-label={label} className={style}>
                {t('channel.remove')}
            </Link>
        );
    }

    return (
        <>
            <button type="button" aria-label={label} onClick={() => dialog.current?.showModal()} className={style}>
                {t('channel.remove')}
            </button>
            <dialog
                ref={dialog}
                aria-labelledby={`remove-agent-${agent.id}`}
                {...closeOnBackdrop}
                className="m-auto w-[min(26rem,calc(100vw-2rem))] max-w-full rounded-xl border border-line bg-panel p-5 text-ink shadow-lg backdrop:bg-black/40"
            >
                <h2 id={`remove-agent-${agent.id}`} className="font-display text-lg font-semibold">
                    {label}
                </h2>
                <p className="mt-2 text-sm text-muted">{t('channel.remove_busy', { name: agent.name })}</p>
                <div className="mt-4 flex justify-end gap-2">
                    <button
                        type="button"
                        onClick={() => dialog.current?.close()}
                        className="min-h-11 rounded-lg px-4 text-sm text-muted hover:text-ink"
                    >
                        {t('common.cancel')}
                    </button>
                    <Link
                        href={url}
                        method="delete"
                        as="button"
                        onSuccess={() => dialog.current?.close()}
                        className="min-h-11 rounded-lg border border-danger px-4 text-sm font-medium text-danger"
                    >
                        {t('channel.remove_stop')}
                    </Link>
                </div>
            </dialog>
        </>
    );
}

/** The dialog that lists the active `Agent`s outside the `Channel` and warns where the `Message`s go before it adds one. */
function AddAgent({ url, agents, openSignal }: { url: string; agents: AddableAgent[]; openSignal: number }) {
    const { t } = useI18n();
    const dialog = useRef<HTMLDialogElement>(null);
    const form = useForm<{ agent_id: number | null }>({ agent_id: null });
    const chosen = agents.find((agent) => agent.id === form.data.agent_id);

    const open = () => {
        form.reset();
        form.clearErrors();
        dialog.current?.showModal();
    };
    const openFromMenu = useEffectEvent(open);
    useEffect(() => {
        if (openSignal > 0) {
            openFromMenu();
        }
    }, [openSignal]);

    return (
        <>
            <button
                type="button"
                onClick={open}
                className="flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink cramped:hidden"
            >
                {t('channel.add_agent')}
            </button>
            <dialog
                ref={dialog}
                aria-labelledby="add-agent-title"
                {...closeOnBackdrop}
                className="m-0 mt-auto max-h-[92dvh] w-full max-w-full overflow-y-auto rounded-t-2xl border border-line bg-panel p-5 text-ink shadow-lg backdrop:bg-black/40 min-[431px]:m-auto min-[431px]:w-[min(28rem,calc(100vw-2rem))] min-[431px]:rounded-2xl"
            >
                <div className="flex items-center justify-between gap-2 pb-3">
                    <h2 id="add-agent-title" className="font-display text-lg font-semibold">
                        {t('channel.add_agent')}
                    </h2>
                    <button
                        type="button"
                        onClick={() => dialog.current?.close()}
                        className="flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink"
                    >
                        {t('common.close')}
                    </button>
                </div>
                {agents.length === 0 ? (
                    <p className="text-sm text-muted">{t('channel.none_to_add')}</p>
                ) : (
                    <fieldset className="flex flex-col gap-1">
                        <legend className="sr-only">{t('channel.active_agents')}</legend>
                        {agents.map((agent) => (
                            <label
                                key={agent.id}
                                className="flex min-h-11 cursor-pointer items-center gap-2 rounded-lg px-2 text-sm hover:bg-canvas has-checked:bg-canvas"
                            >
                                <input
                                    type="radio"
                                    name="agent_id"
                                    value={agent.id}
                                    checked={form.data.agent_id === agent.id}
                                    onChange={() => form.setData('agent_id', agent.id)}
                                    className="accent-accent"
                                />
                                <AgentAvatar kit={agent.kit} size={24} ring="idle" agentId={agent.id} />
                                <span className="truncate font-medium">{agent.name}</span>
                                <CliChip cli={agent.cli} />
                                <span className="ml-auto truncate text-xs text-muted">
                                    {agent.device_name ?? t('agent.unbound')}
                                </span>
                            </label>
                        ))}
                    </fieldset>
                )}
                {chosen && (
                    <p className="mt-3 rounded-lg border border-line p-3 text-sm">
                        {chosen.device_name === null || chosen.owner_name === null
                            ? t('agent.unbound')
                            : t('channel.add_warning', { device: chosen.device_name, owner: chosen.owner_name })}
                    </p>
                )}
                {form.errors.agent_id && (
                    <p role="alert" className="mt-2 text-sm text-danger">
                        {form.errors.agent_id}
                    </p>
                )}
                <button
                    type="button"
                    disabled={!chosen || form.processing}
                    onClick={() => form.post(url, { onSuccess: () => dialog.current?.close() })}
                    className="mt-4 min-h-11 w-full rounded-lg bg-accent px-4 text-sm font-semibold text-on-accent press disabled:opacity-50"
                >
                    {t('channel.add')}
                </button>
            </dialog>
        </>
    );
}

/** Keyed by `Channel`, so the pending and loaded `Message`s never leak into another one. */
/** The `Message` a search result opens, from the URL. */
function useFocus(): string {
    return queryParam(usePage().url, 'message') ?? '';
}

/** Whether the open `Thread` fills the page (`?thread=<id>&view=thread`) in place of the drawer. */
function useThreadPage(conversation: Conversation): boolean {
    return conversation.thread !== null && queryParam(usePage().url, 'view') === 'thread';
}

function Messages({ conversation, agents }: { conversation: Conversation; agents: ChannelAgent[] }) {
    const { t } = useI18n();
    const focus = useFocus();
    const { shell } = usePage<{ shell: Shell }>().props;
    const { channel } = conversation;
    const other = otherMember(conversation, shell);
    const directAgent = channel.direct?.agent ?? null;
    const [pausedNow, setPausedNow] = useState<boolean | null>(null);
    useStreamEvent<AgentUpdate>('agent.updated', (update) => {
        if (update.id === directAgent?.id) {
            setPausedNow(update.paused);
        }
    });
    const paused = pausedNow ?? directAgent?.paused ?? false;
    const channelUrl = `/workspaces/${shell.workspace.id}/channels/${channel.id}`;
    const url = `${channelUrl}/messages`;
    const [sent, setSent] = useState<MessagePayload[]>([]);
    const [pending, setPending] = useState<PendingMessage[]>([]);
    const [runs, setRuns] = useState<Record<number, RunPayload>>({});
    const [threads, setThreads] = useState<Record<number, ThreadUpdate>>({});
    const [notices, setNotices] = useState<string[]>([]);
    const [loaded, setLoaded] = useState(conversation.messages);
    // A reload brings the `Run`s and the `Thread`s as they are now, newer than any event the page held.
    if (loaded !== conversation.messages) {
        setLoaded(conversation.messages);
        setRuns({});
        setThreads({});
    }
    const suggestion = useFirstMention(channel.id);
    const openParentId = conversation.thread?.parent.id;
    const http = useHttp<object, { message: MessagePayload }>();

    // The saved projection of each `Run` replaces what the tab held, and the events that waited then apply on top of it.
    useEffect(() => {
        runStore.rebase(conversation.messages);
        approvalStore.rebase(conversation.messages);
    }, [conversation.messages]);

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

    const updateRun = useCallback(
        (run: RunPayload) => setRuns((current) => ({ ...current, [run.message_id]: run })),
        [],
    );
    useStreamEvent<RunPayload>('run.updated', (run) => {
        if (run.channel_id === channel.id) {
            updateRun(run);
        }
    });
    // A line of this tab only: it is not a `Message`, so it does not count as unread and a reload drops it.
    useStreamEvent<SessionReset>('session.reset', (reset) => {
        if (reset.conversation_id === channel.id) {
            const name = shell.agents.find((agent) => agent.id === reset.agent_id)?.name ?? 'Agent';
            setNotices((current) => [...current, t('channel.session_reset', { member: reset.member_name, name })]);
        }
    });

    // A reply of someone else counts as new, unless the drawer of that `Thread` is open and reads it.
    useStreamEvent<ThreadSummary>('thread.updated', (summary) => {
        const latest = summary.authors[0];
        const mine = latest?.type === 'member' && latest.member_id === shell.member.id;
        const reading = openParentId === summary.parent_message_id;
        setThreads((current) => ({
            ...current,
            [summary.id]: {
                ...current[summary.id],
                summary,
                added: (current[summary.id]?.added ?? 0) + (mine || reading ? 0 : 1),
            },
        }));
    });
    useStreamEvent<ReadMarkerState>('read_marker.updated', (marker) => {
        if (marker.kind === 'thread') {
            setThreads((current) => ({
                ...current,
                [marker.channel_id]: {
                    ...current[marker.channel_id],
                    added: 0,
                    unread: marker.unread_count,
                },
            }));
        }
    });

    const openThread = useCallback(
        (messageId: number) =>
            router.visit(`${channelUrl}?thread=${messageId}`, {
                only: ['conversation'],
                preserveState: true,
                preserveScroll: true,
            }),
        [channelUrl],
    );
    const threadPage = useThreadPage(conversation);
    const layThread = useCallback(
        (page: boolean) =>
            router.visit(`${channelUrl}?thread=${openParentId}${page ? '&view=thread' : ''}`, {
                only: ['conversation'],
                preserveState: true,
                preserveScroll: true,
            }),
        [channelUrl, openParentId],
    );
    const closeThread = useCallback(
        () =>
            router.visit(channelUrl, {
                only: ['conversation'],
                preserveState: true,
                preserveScroll: true,
            }),
        [channelUrl],
    );

    const publish = useCallback(
        ({ client_id, body, attachment_ids }: OutgoingMessage) => {
            const mark = (failed: boolean) =>
                setPending((current) =>
                    current.map((message) => (message.client_id === client_id ? { ...message, failed } : message)),
                );
            mark(false);
            http.transform(() => ({ ...(body.trim() === '' ? {} : { body }), client_id, attachment_ids }));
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
        ([...shell.channels, ...shell.direct_messages].find((item) => item.id === channel.id)?.unread_count ?? 0) > 0
            ? (conversation.read_marker?.sequence ?? 0)
            : null,
    );
    const positioned = useRef(false);

    const send = (message: OutgoingMessage) => {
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
    // Only the `Message` of an updated `Run` gets a new object, so the others don't render again.
    const withRun = (message: MessagePayload) => (runs[message.id] ? { ...message, run: runs[message.id] } : message);
    const messages = [...conversation.messages, ...sent.filter((message) => message.sequence > lastLoaded)].map(
        withRun,
    );
    const shown = new Set(messages.map((message) => message.client_id));
    const readMarker = useReadMarker(
        channelUrl,
        channel.id,
        channel.is_participant ? messages.at(-1)?.id : undefined,
        conversation.read_marker,
    );

    const thread = conversation.thread && (
        <ThreadDrawer
            // The drawer opens its `<dialog>` on mount: a move from the page must mount it again.
            key={`${conversation.thread.parent.id}:${focus}:${threadPage}`}
            thread={conversation.thread}
            rootUrl={channelUrl}
            rootLabel={rootLabel(t, channel, other)}
            closedNotice={other?.removed ? t('channel.gone', { name: other.name }) : null}
            agents={agents}
            members={conversation.members}
            composer={
                channel.is_participant
                    ? threadComposer(t, channel, agents, conversation.thread.agent_ids, paused)
                    : null
            }
            pausedNotice={directAgent && paused ? t('channel.agent_paused', { name: directAgent.name }) : null}
            page={threadPage}
            onPage={layThread}
            onClose={closeThread}
        />
    );

    if (threadPage) {
        return thread;
    }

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
                runsUrl={`${channelUrl}/runs`}
                onRun={updateRun}
                threads={threads}
                onOpenThread={openThread}
                empty={channel.id === shell.onboarding?.general_channel_id && <PathCard />}
            />
            {notices.length > 0 && (
                <ul aria-label={t('channel.notices')} className="px-4 pb-2 text-center text-xs text-muted">
                    {notices.map((notice, index) => (
                        <li key={index}>{notice}</li>
                    ))}
                </ul>
            )}
            {thread}
            {channel.is_participant &&
                (other?.removed ? (
                    <p className="border-t border-line p-4 text-center text-sm text-muted">
                        {t('channel.gone', { name: other.name })}
                    </p>
                ) : (
                    <>
                        {directAgent && paused && (
                            <p role="status" className="border-t border-line bg-canvas px-4 py-2 text-sm text-muted">
                                {t('channel.agent_paused', { name: directAgent.name })}
                            </p>
                        )}
                        <Composer
                            draftKey={`regents:draft:${channel.id}`}
                            placeholder={composerPlaceholder(t, channel.name, other?.name, directAgent?.name)}
                            agents={agents}
                            members={conversation.members}
                            mentions={channel.kind === 'channel'}
                            hint={
                                directAgent && !paused ? t('channel.every_message', { name: directAgent.name }) : null
                            }
                            uploadUrl={`${channelUrl}/attachments`}
                            onSend={send}
                            suggestion={suggestion}
                        />
                    </>
                ))}
        </>
    );
}

Show.layout = (page: ReactNode) => <ShellLayout>{page}</ShellLayout>;

/** The popovers of the "..." menu open alone: as a child of the menu, the menu would stay open behind them. */
function openFromMenu(id: string) {
    const opener = document.querySelector<HTMLElement>('[popovertarget="session-menu"]');
    document.getElementById('session-menu')?.hidePopover();
    const popover = document.getElementById(id);
    if (!popover) return;
    popover.showPopover();
    // Without an invoker the popover is outside the Tab order: move focus in, and give it back on close.
    // Never onto a button: in the Agents list the first one removes an Agent at one key press.
    const field = popover.querySelector<HTMLElement>('select, input, textarea');
    if (field) {
        field.focus();
        field.scrollIntoView({ block: 'center' });
    } else {
        popover.tabIndex = -1;
        popover.focus();
    }
    const back = (event: Event) => {
        if ((event as ToggleEvent).newState !== 'closed') return;
        popover.removeEventListener('toggle', back);
        // A click outside already put focus where the user wants it.
        const focused = document.activeElement;
        if (focused === null || focused === document.body || popover.contains(focused)) opener?.focus();
    };
    popover.addEventListener('toggle', back);
}
