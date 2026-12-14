import CliChip from '@/components/CliChip';
import { closeOnBackdrop } from '@/lib/dialogs';
import { TASK_STATES } from '@/types/board';
import { Form, Link, router, usePage } from '@inertiajs/react';
import { createContext, type ReactNode, useContext, useEffect, useRef, useState } from 'react';

import AgentAvatar, { type AvatarRing } from '@/components/AgentAvatar';
import {
    AgentIcon,
    AttentionIcon,
    BellIcon,
    BookIcon,
    ChannelsIcon,
    InboxIcon,
    MoonIcon,
    RoutineIcon,
    SearchIcon,
    SidebarIcon,
} from '@/components/Icons';
import { FlyoutItem, FlyoutProvider, useFlyouts } from '@/components/SectionFlyout';
import { URGENT_MINUTES, expiresIn, shortRoot } from '@/lib/approvals';
import { flashApproval, summary, title, useSecondsLeft } from '@/components/ApprovalCard';
import ApprovalDrawer from '@/components/ApprovalDrawer';
import DndSummaryNotice from '@/components/DndSummaryNotice';
import MemberAvatar from '@/components/MemberAvatar';
import MuteMenu from '@/components/MuteMenu';
import NewAgentDrawer from '@/components/NewAgentDrawer';
import { Checklist, GuideProvider, opensOnGuide, useGuide } from '@/components/Onboarding';
import Notice from '@/components/Notice';
import NewDirectMessageDrawer from '@/components/NewDirectMessageDrawer';
import SearchField from '@/components/SearchField';
import { advancesNow, type ReadMarkerState } from '@/hooks/useReadMarker';
import { useAttentionBadge } from '@/hooks/useAttentionBadge';
import { forgetDrafts } from '@/hooks/useUnsavedGuard';
import { useStreamEvent, WorkspaceStreamGate, WorkspaceStreamProvider } from '@/hooks/useWorkspaceStream';
import { LOGIN_HASH } from '@/pages/auth/Login';
import { type Key, useI18n } from '@/lib/i18n';
import { isDone } from '@/lib/onboarding';
import { getTheme, setTheme, type Theme } from '@/theme';
import type { AgentItem, AgentUpdate } from '@/types/agents';
import type { ApprovalPayload } from '@/types/approvals';
import type { DeviceState } from '@/types/devices';
import type { MessagePayload } from '@/types/messages';
import { mentionsHandle } from '@/lib/mentions';
import { dotCount, sumBadges, sumMentions, type UnreadBadge, unreadBadge } from '@/lib/badges';
import { logoutHere, registerWorker, syncSubscription } from '@/lib/push';
import type { AttentionItem as Item, DirectItem, NotificationLevel, Shell } from '@/types/shell';
import { AttentionEntry, EnableNotifications } from '@/components/AttentionEntries';
import type { RunPayload } from '@/types/runs';

const ShowChannelList = createContext<() => void>(() => {});

/** Pages that fill the mobile screen; on the others, mobile shows the channel list. */
const MAIN_PAGES = [
    'channels/Show',
    'channels/Files',
    'channels/Index',
    'members/Index',
    'notifications/Show',
    'devices/Index',
    'devices/Show',
    'audit/Index',
    'agents/Show',
    'mcp/Index',
    'search/Index',
    'wiki/Index',
    'wiki/Show',
    'wiki/Edit',
    'routines/Index',
    'routines/Show',
];

/** On mobile, the "Voltar" button of a page in `MAIN_PAGES` shows the channel list without changing the URL. */
export function useShowChannelList(): () => void {
    return useContext(ShowChannelList);
}

/** "← Voltar" of a page in `MAIN_PAGES`. On a phone the list is hidden, so the button carries its count and moon. */
export function BackToList({ className }: { className: string }) {
    const showChannelList = useShowChannelList();
    const { shell } = usePage<{ shell: Shell }>().props;
    const { total } = useLiveAttention();
    const { t } = useI18n();

    return (
        <button type="button" onClick={showChannelList} className={`${className} shrink-0 gap-1.5 whitespace-nowrap`}>
            {t('shell.back')}
            {total > 0 && (
                <span className="flex h-5 min-w-5 items-center justify-center rounded-full bg-(--warn-fg) px-1 text-xs font-semibold text-canvas">
                    {dotCount(total)}
                    <span className="sr-only">{t('shell.in_attention')}</span>
                </span>
            )}
            {shell.do_not_disturb && (
                <span className="text-(--warn-fg)">
                    <MoonIcon />
                    <span className="sr-only">{t('shell.dnd_on')}</span>
                </span>
            )}
        </button>
    );
}

export default function ShellLayout({ children }: { children: ReactNode }) {
    const page = usePage<{ shell: Shell }>();
    const { shell } = page.props;
    const { locale } = useI18n();
    useEffect(() => {
        document.documentElement.lang = locale;
    }, [locale]);
    const [listOpenAt, setListOpenAt] = useState(() => (opensOnGuide(shell, page.url) ? page.url : null));
    const listVisible = !MAIN_PAGES.includes(page.component) || listOpenAt === page.url;
    const mobile = (visible: boolean) => (visible ? 'flex' : 'compact:hidden flex');
    const [collapsed, toggleSidebar] = useCollapsedSidebar();
    useEffect(() => {
        let kept: string | null = null;
        try {
            kept = sessionStorage.getItem(LOGIN_HASH);
            sessionStorage.removeItem(LOGIN_HASH);
        } catch {
            return;
        }
        if (kept && !window.location.hash) {
            window.history.replaceState(window.history.state, '', kept);
            window.dispatchEvent(new HashChangeEvent('hashchange'));
        }
    }, []);
    useEffect(() => {
        registerWorker()
            .then(syncSubscription)
            .catch(() => undefined);
    }, []);
    useEffect(() => {
        // Another Workspace may have called for attention while the tab was hidden.
        const refresh = () => {
            if (document.visibilityState === 'visible') {
                router.reload({ only: ['shell'] });
            }
        };
        document.addEventListener('visibilitychange', refresh);

        return () => document.removeEventListener('visibilitychange', refresh);
    }, []);

    return (
        <WorkspaceStreamProvider workspaceId={shell.workspace.id}>
            <AttentionProvider shell={shell}>
                <ShowChannelList.Provider value={() => setListOpenAt(page.url)}>
                    <GuideProvider showMain={() => setListOpenAt(null)}>
                        <div className="flex h-dvh overflow-hidden pt-[env(safe-area-inset-top)] pr-[env(safe-area-inset-right)] pb-[env(safe-area-inset-bottom)] pl-[env(safe-area-inset-left)]">
                            <Rail
                                shell={shell}
                                className={mobile(listVisible)}
                                onOpen={() => setListOpenAt(null)}
                                tools={!collapsed}
                            />
                            <Sidebar
                                shell={shell}
                                url={page.url}
                                className={mobile(listVisible)}
                                onOpen={() => setListOpenAt(null)}
                                collapsed={collapsed}
                                onToggle={toggleSidebar}
                            />
                            <main
                                className={`${mobile(!listVisible)} min-w-0 flex-1 flex-col overflow-hidden bg-canvas`}
                            >
                                <WorkspaceStreamGate>{children}</WorkspaceStreamGate>
                            </main>
                        </div>
                    </GuideProvider>
                    <Notice />
                </ShowChannelList.Provider>
            </AttentionProvider>
        </WorkspaceStreamProvider>
    );
}

const SIDEBAR_KEY = 'regents:sidebar';
const COMPACT = '(width < 821px)';

/**
 * The sidebar collapsed next to the Rail, kept per browser. On a phone the sidebar is the whole screen, so it never
 * collapses there. After a toggle, the focus goes to the button that replaces the one the user pressed.
 */
function useCollapsedSidebar(): [boolean, () => void] {
    const [chosen, setChosen] = useState(() => {
        try {
            return localStorage.getItem(SIDEBAR_KEY) === 'collapsed';
        } catch {
            return false;
        }
    });
    const [compact, setCompact] = useState(() => window.matchMedia(COMPACT).matches);
    const toggled = useRef(false);

    useEffect(() => {
        const query = window.matchMedia(COMPACT);
        const change = () => setCompact(query.matches);
        query.addEventListener('change', change);

        return () => query.removeEventListener('change', change);
    }, []);
    useEffect(() => {
        if (toggled.current) {
            toggled.current = false;
            document.querySelector<HTMLElement>('[data-sidebar-toggle]')?.focus();
        }
    }, [chosen]);

    const toggle = () => {
        const next = !chosen;
        try {
            if (next) {
                localStorage.setItem(SIDEBAR_KEY, 'collapsed');
            } else {
                localStorage.removeItem(SIDEBAR_KEY);
            }
        } catch {
            // Private mode: the choice lasts until the reload.
        }
        toggled.current = true;
        setChosen(next);
    };

    return [chosen && !compact, toggle];
}

function Rail({
    shell,
    className,
    onOpen,
    tools,
}: {
    shell: Shell;
    className: string;
    onOpen: () => void;
    /** `false` while the collapsed sidebar shows Wiki, Routines and "Explorar canais". */
    tools: boolean;
}) {
    const live = useLiveAttention();
    const { t } = useI18n();

    return (
        <nav
            aria-label="Workspaces"
            className={`${className} w-14 shrink-0 flex-col items-center gap-1.5 border-r border-line bg-panel pt-1.5 pb-2.5`}
        >
            {/* With many Workspaces only this list scrolls; the tools and the User menu stay on screen. pt-1 keeps the badge inside the scroll box. */}
            <div className="flex min-h-0 w-full flex-1 flex-col items-center gap-1.5 overflow-y-auto overscroll-contain pt-1">
                {shell.workspaces.map((workspace) => (
                    <Link
                        key={workspace.id}
                        href={`/workspaces/${workspace.id}`}
                        aria-label={workspace.name}
                        aria-current={workspace.id === shell.workspace.id ? 'page' : undefined}
                        className="relative flex size-11 shrink-0 items-center justify-center rounded-xl border border-line font-display text-lg font-semibold aria-[current=page]:border-accent aria-[current=page]:text-accent"
                    >
                        {workspace.name.trim().charAt(0).toUpperCase()}
                        {live.countOf(workspace.id) > 0 && (
                            <span className="absolute -top-1 -right-1 flex h-5 min-w-5 items-center justify-center rounded-full bg-(--warn-fg) px-1 font-sans text-xs font-semibold text-canvas">
                                {dotCount(live.countOf(workspace.id))}
                                <span className="sr-only">{t('shell.in_attention')}</span>
                            </span>
                        )}
                    </Link>
                ))}
                <Link
                    href="/workspaces/create"
                    aria-label={t('shell.create_workspace')}
                    title={t('shell.create_workspace')}
                    className="flex size-11 shrink-0 items-center justify-center rounded-xl border border-dashed border-line text-xl text-muted hover:text-ink"
                >
                    +
                </Link>
            </div>
            <div className="flex flex-col items-center gap-1.5">
                {tools && <WorkspaceTools shell={shell} onOpen={onOpen} />}
                {shell.do_not_disturb && (
                    <Link
                        href={`/workspaces/${shell.workspace.id}/notifications`}
                        aria-label={t('shell.dnd_on')}
                        title={t('shell.dnd_on')}
                        className="flex size-11 items-center justify-center rounded-full text-(--warn-fg) transition-colors duration-200 ease-ui hover:bg-(--warn-bg) aria-[current=page]:bg-(--warn-badge-bg)"
                    >
                        <MoonIcon />
                    </Link>
                )}
                <UserMenu shell={shell} />
            </div>
        </nav>
    );
}

/** Places of the Workspace that are not a conversation. They sit in the Rail so the Sidebar keeps only the conversations. */
function WorkspaceTools({ shell, onOpen }: { shell: Shell; onOpen: () => void }) {
    const { t } = useI18n();
    const url = usePage().url.split('?')[0];
    const root = `/workspaces/${shell.workspace.id}`;
    const routines = shell.routine_count > 0 ? `Routines (${shell.routine_count})` : 'Routines';
    const tools = [
        { href: `${root}/wiki`, label: 'Wiki', icon: <BookIcon />, current: url.startsWith(`${root}/wiki`) },
        {
            href: `${root}/routines`,
            label: routines,
            icon: <RoutineIcon />,
            current: url.startsWith(`${root}/routines`),
        },
        {
            href: `${root}/channels`,
            label: t('shell.browse_channels'),
            icon: <ChannelsIcon />,
            current: url === `${root}/channels`,
        },
    ];

    return (
        <div className="flex flex-col items-center gap-1.5 border-b border-line pb-1.5">
            {tools.map((tool) => (
                <Link
                    key={tool.href}
                    href={tool.href}
                    onClick={onOpen}
                    aria-label={tool.label}
                    title={tool.label}
                    aria-current={tool.current ? 'page' : undefined}
                    className="flex size-11 items-center justify-center rounded-xl text-muted transition-colors duration-200 ease-ui hover:bg-canvas hover:text-ink aria-[current=page]:bg-canvas aria-[current=page]:text-accent"
                >
                    {tool.icon}
                </Link>
            ))}
        </div>
    );
}

function UserMenu({ shell }: { shell: Shell }) {
    const { t } = useI18n();
    const [theme, setCurrent] = useState<Theme>('system');

    useEffect(() => setCurrent(getTheme()), []);

    const choose = (next: Theme) => {
        setTheme(next);
        setCurrent(next);
    };

    return (
        <>
            <button
                type="button"
                popoverTarget="user-menu"
                aria-label={t('shell.user_menu', { name: shell.member.name })}
                className="flex size-11 items-center justify-center rounded-full"
            >
                <MemberAvatar memberId={shell.member.id} name={shell.member.name} size={36} />
            </button>
            <div
                id="user-menu"
                popover="auto"
                className="inset-auto bottom-3 left-16 m-0 w-64 rounded-xl border border-line bg-panel p-2 text-ink shadow-lg"
            >
                <p className="truncate px-2 py-1.5 text-sm font-medium">{shell.member.name}</p>
                <fieldset className="flex flex-col">
                    <legend className="px-2 pt-2 pb-1 text-xs text-muted">{t('shell.theme')}</legend>
                    {(
                        [
                            ['system', 'shell.theme_system'],
                            ['dark', 'shell.theme_dark'],
                            ['light', 'shell.theme_light'],
                        ] as const
                    ).map(([value, label]) => (
                        <label
                            key={value}
                            className="flex min-h-11 items-center gap-3 rounded-lg px-2 text-sm hover:bg-canvas"
                        >
                            <input
                                type="radio"
                                name="theme"
                                checked={theme === value}
                                onChange={() => choose(value)}
                                className="size-4 accent-accent"
                            />
                            {t(label)}
                        </label>
                    ))}
                </fieldset>
                <div className="mt-1 flex flex-col border-t border-line pt-1">
                    {shell.do_not_disturb && !shell.do_not_disturb_manual ? (
                        <p className="flex min-h-11 items-center px-2 text-sm text-muted">
                            {t('shell.dnd_on_schedule')}
                        </p>
                    ) : shell.do_not_disturb_manual ? (
                        <button
                            type="button"
                            onClick={() => router.delete('/do-not-disturb', { preserveScroll: true })}
                            className="flex min-h-11 w-full items-center rounded-lg px-2 text-left text-sm hover:bg-canvas"
                        >
                            {t('shell.dnd_turn_off')}
                        </button>
                    ) : (
                        <button
                            type="button"
                            onClick={() =>
                                router.put('/do-not-disturb', { until: 'tomorrow' }, { preserveScroll: true })
                            }
                            className="flex min-h-11 w-full items-center rounded-lg px-2 text-left text-sm hover:bg-canvas"
                        >
                            {t('shell.dnd_until_tomorrow')}
                        </button>
                    )}
                    <Link
                        href={`/workspaces/${shell.workspace.id}/notifications`}
                        className="flex min-h-11 w-full items-center rounded-lg px-2 text-left text-sm hover:bg-canvas"
                    >
                        {t('shell.notifications')}
                    </Link>
                </div>
                <div className="mt-1 border-t border-line pt-1">
                    <button
                        type="button"
                        onClick={() => {
                            forgetDrafts();
                            void logoutHere((url, done) => router.delete(url, { onFinish: done }));
                        }}
                        className="flex min-h-11 w-full items-center rounded-lg px-2 text-left text-sm hover:bg-canvas"
                    >
                        {t('common.sign_out')}
                    </button>
                </div>
            </div>
        </>
    );
}

type SidebarProps = {
    shell: Shell;
    url: string;
    className: string;
    onOpen: () => void;
    collapsed: boolean;
    onToggle: () => void;
};

/** What the lists of the sidebar read, open or collapsed: the live counts and lists live in `Sidebar` so the stream keeps them current. */
type SidebarData = {
    shell: Shell;
    url: string;
    onOpen: () => void;
    unread: Record<number, number>;
    mentions: Record<number, number>;
    agents: AgentItem[];
    directMessages: DirectItem[];
    setMessagedAgent: (id: number | null) => void;
};

const sectionTitle = 'px-3 pt-1 pb-0.5 text-xs font-medium uppercase tracking-wide text-muted';
const row =
    'group flex items-center rounded-lg hover:bg-canvas has-[[aria-current=page]]:bg-canvas has-[:popover-open]:bg-canvas';
const link =
    'flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:bg-canvas hover:text-ink aria-[current=page]:bg-canvas aria-[current=page]:font-medium aria-[current=page]:text-ink';

function Sidebar({ shell, url, className, onOpen, collapsed, onToggle }: SidebarProps) {
    const { t } = useI18n();
    const { unread, mentions } = useUnreadCounts(shell);
    const agents = useAgents(shell);
    const directMessages = useDirectMessages(shell);
    const [messagedAgent, setMessagedAgent] = useState<number | null>(null);
    const data: SidebarData = { shell, url, onOpen, unread, mentions, agents, directMessages, setMessagedAgent };
    const base = `/workspaces/${shell.workspace.id}/channels`;

    if (collapsed) {
        return <CollapsedSidebar data={data} messagedAgent={messagedAgent} className={className} onToggle={onToggle} />;
    }

    return (
        <aside
            className={`${className} min-w-0 flex-1 flex-col border-r border-line bg-panel compact:px-[max(0px,calc((100vw-3.5rem-30rem)/2))] min-[821px]:w-[284px] min-[821px]:flex-none short:overflow-y-auto short:overscroll-contain`}
        >
            <WorkspaceMenu shell={shell} onOpen={onOpen} onCollapse={onToggle} />
            <SearchField onOpen={onOpen} />
            <div className="relative flex min-h-0 flex-1 flex-col overflow-y-auto overscroll-contain bg-panel short:flex-none short:overflow-visible">
                <AttentionList shell={shell} onOpen={onOpen} />
                <nav aria-label={t('shell.channels')} className="flex flex-col gap-0.5 p-2">
                    <ChannelRows data={data} />
                </nav>
                <section
                    aria-labelledby="direct-messages-title"
                    className="flex flex-col gap-0.5 border-t border-line p-2"
                >
                    <div className="flex items-center">
                        <h2 id="direct-messages-title" className={sectionTitle}>
                            {t('shell.direct_messages')}
                        </h2>
                        <NewDirectMessageDrawer
                            workspaceId={shell.workspace.id}
                            agentId={messagedAgent}
                            onClose={() => setMessagedAgent(null)}
                        />
                    </div>
                    <DirectRows data={data} />
                </section>
                <section aria-labelledby="agents-title" className="flex flex-col gap-0.5 border-t border-line p-2">
                    <h2 id="agents-title" className={sectionTitle}>
                        Agents
                    </h2>
                    <AgentRows data={data} />
                </section>
            </div>
            <div className="flex flex-col gap-0.5 border-t border-line p-2">
                <CreateChannel action={base} />
            </div>
        </aside>
    );
}

/**
 * The sidebar collapsed next to the Rail: one icon per section. The section opens as a panel on hover, on a click or
 * from the keyboard. Wiki, Routines and "Explorar canais" leave the Rail and live here while the sidebar is collapsed.
 */
function CollapsedSidebar({
    data,
    messagedAgent,
    className,
    onToggle,
}: {
    data: SidebarData;
    messagedAgent: number | null;
    className: string;
    onToggle: () => void;
}) {
    return (
        <FlyoutProvider>
            <CollapsedColumn data={data} messagedAgent={messagedAgent} className={className} onToggle={onToggle} />
        </FlyoutProvider>
    );
}

function CollapsedColumn({
    data,
    messagedAgent,
    className,
    onToggle,
}: {
    data: SidebarData;
    messagedAgent: number | null;
    className: string;
    onToggle: () => void;
}) {
    const { t } = useI18n();
    const { shell, url, onOpen, unread, mentions, directMessages, setMessagedAgent } = data;
    const { count } = useLiveAttention();
    const flyouts = useFlyouts();
    const root = `/workspaces/${shell.workspace.id}`;
    const base = `${root}/channels`;
    const path = url.split('?')[0];
    const channelBadge = sumMentions(
        shell.channels.map((channel) =>
            unreadBadge(channel.notification_level, unread[channel.id] ?? 0, mentions[channel.id] ?? 0),
        ),
    );
    const directBadge = sumBadges(
        directMessages.map((item) => unreadBadge(item.notification_level, unread[item.id] ?? 0, 0, true)),
    );
    const inChannel = shell.channels.some((channel) => path === `${base}/${channel.id}`) || path === base;
    const inDirect = directMessages.some((item) => path === `${base}/${item.id}`);
    const inAgents = path.startsWith(`${root}/agents/`) || path === `${root}/devices` || path === `${root}/mcp-servers`;
    const routines = shell.routine_count > 0 ? `Routines (${shell.routine_count})` : 'Routines';

    // "/" and ⌘K open the search panel: the field is not on screen while the sidebar is collapsed.
    useEffect(() => {
        const listen = (event: KeyboardEvent) => {
            const target = event.target as HTMLElement | null;
            const typing = target?.matches('input, textarea, select, [contenteditable=""], [contenteditable="true"]');
            const shortcut = event.key === '/' ? !typing : event.key === 'k' && (event.metaKey || event.ctrlKey);
            if (shortcut && !event.altKey && flyouts.open !== 'search') {
                event.preventDefault();
                flyouts.show('search', { focus: true });
            }
        };
        document.addEventListener('keydown', listen);

        return () => document.removeEventListener('keydown', listen);
    }, [flyouts]);

    return (
        <aside
            className={`${className} compact:hidden w-14 shrink-0 flex-col items-center border-r border-line bg-panel`}
        >
            <div className="flex min-h-14 w-full items-center justify-center border-b border-line">
                <SidebarToggle label={t('shell.expand_sidebar')} onClick={onToggle} />
            </div>
            <nav
                aria-label={t('shell.sections')}
                className="flex min-h-0 w-full flex-1 flex-col items-center gap-1.5 overflow-y-auto pt-2 pb-2"
            >
                <FlyoutItem id="search" label={t('search.label')} icon={<SearchIcon />} scroll={false} width={320}>
                    <div className="pb-2">
                        <SearchField onOpen={onOpen} />
                    </div>
                </FlyoutItem>
                <FlyoutItem
                    id="attention"
                    label={t('shell.attention')}
                    icon={<AttentionIcon />}
                    badge={count > 0 && <IconBadge count={count} tone="warn" label={t('shell.in_attention')} />}
                    width={320}
                >
                    <AttentionList shell={shell} onOpen={onOpen} />
                </FlyoutItem>
                <FlyoutItem
                    id="channels"
                    label={t('shell.channels')}
                    icon={<ChannelsIcon />}
                    current={inChannel}
                    badge={
                        channelBadge && (
                            <IconBadge
                                count={channelBadge.count}
                                tone={channelBadge.tone}
                                label={unreadLabel(t, channelBadge)}
                            />
                        )
                    }
                >
                    <div className="flex flex-col gap-0.5 p-2">
                        <h2 className={sectionTitle}>{t('shell.channels')}</h2>
                        <Link href={base} aria-current={path === base ? 'page' : undefined} className={`${link} gap-2`}>
                            <ChannelsIcon />
                            {t('shell.browse_channels')}
                        </Link>
                        <CreateChannel action={base} icon />
                    </div>
                    <nav aria-label={t('shell.channels')} className="flex flex-col gap-0.5 border-t border-line p-2">
                        <ChannelRows data={data} />
                    </nav>
                </FlyoutItem>
                <FlyoutItem
                    id="inbox"
                    label={t('shell.direct_messages')}
                    icon={<InboxIcon />}
                    current={inDirect}
                    badge={
                        directBadge && (
                            <IconBadge
                                count={directBadge.count}
                                tone={directBadge.tone}
                                label={unreadLabel(t, directBadge)}
                            />
                        )
                    }
                >
                    <div className="flex flex-col gap-0.5 p-2">
                        <div className="flex items-center">
                            <h2 className={sectionTitle}>{t('shell.direct_messages')}</h2>
                            <NewDirectMessageDrawer
                                workspaceId={shell.workspace.id}
                                agentId={messagedAgent}
                                onClose={() => setMessagedAgent(null)}
                            />
                        </div>
                        <DirectRows data={data} />
                    </div>
                </FlyoutItem>
                <FlyoutItem id="agents" label="Agents" icon={<AgentIcon />} current={inAgents}>
                    <div className="flex flex-col gap-0.5 p-2">
                        <h2 className={sectionTitle}>Agents</h2>
                        <AgentRows data={data} />
                        <NewDirectMessageDrawer
                            trigger={false}
                            workspaceId={shell.workspace.id}
                            agentId={messagedAgent}
                            onClose={() => setMessagedAgent(null)}
                        />
                    </div>
                </FlyoutItem>
            </nav>
            <div className="flex w-full flex-col items-center gap-1.5 border-t border-line pt-1.5 pb-2.5">
                <FlyoutItem
                    id="wiki"
                    label="Wiki"
                    icon={<BookIcon />}
                    href={`${root}/wiki`}
                    current={path.startsWith(`${root}/wiki`)}
                    onNavigate={onOpen}
                    align="end"
                />
                <FlyoutItem
                    id="routines"
                    label={routines}
                    icon={<RoutineIcon />}
                    href={`${root}/routines`}
                    current={path.startsWith(`${root}/routines`)}
                    onNavigate={onOpen}
                    align="end"
                />
            </div>
        </aside>
    );
}

/** The count over an icon of the collapsed sidebar, in the place of the counts over the Workspaces of the Rail. */
function IconBadge({ count, tone, label }: { count: number; tone: 'warn' | UnreadBadge['tone']; label: string }) {
    return (
        <span
            className={`absolute -top-1 -right-1 flex h-5 min-w-5 items-center justify-center rounded-full px-1 font-sans text-xs font-semibold tabular-nums ${badgeTone[tone]}`}
        >
            <span aria-hidden="true">{dotCount(count)}</span>
            <span className="sr-only">{label}</span>
        </span>
    );
}

const badgeTone = {
    warn: 'bg-(--warn-fg) text-canvas',
    accent: 'bg-accent text-on-accent',
    quiet: 'bg-line text-ink',
};

/** The unread count at the end of the row of a conversation in the sidebar. */
function UnreadPill({ badge }: { badge: UnreadBadge | null }) {
    const { t } = useI18n();
    if (!badge) {
        return null;
    }

    return (
        <span
            className={`ml-auto flex h-5 min-w-5 shrink-0 items-center justify-center rounded-full px-1.5 text-xs font-semibold tabular-nums ${badgeTone[badge.tone]}`}
        >
            <span aria-hidden="true">{dotCount(badge.count)}</span>
            <span className="sr-only">{unreadLabel(t, badge)}</span>
        </span>
    );
}

function unreadLabel(t: ReturnType<typeof useI18n>['t'], badge: UnreadBadge): string {
    const mentions = t('shell.mention_count', { count: badge.mentions });
    if (badge.count === badge.mentions) {
        return mentions;
    }
    const unread = t('shell.unread_count', { count: badge.count });

    return badge.mentions > 0 ? `${unread}, ${mentions}` : unread;
}

function SidebarToggle({ label, onClick }: { label: string; onClick: () => void }) {
    return (
        <button
            type="button"
            data-sidebar-toggle=""
            onClick={onClick}
            aria-label={label}
            title={label}
            className="compact:hidden flex size-11 shrink-0 items-center justify-center rounded-xl text-muted transition-colors duration-200 ease-ui hover:bg-canvas hover:text-ink"
        >
            <SidebarIcon />
        </button>
    );
}

function ChannelRows({ data }: { data: SidebarData }) {
    const { t } = useI18n();
    const { shell, url, onOpen, unread, mentions } = data;
    const base = `/workspaces/${shell.workspace.id}/channels`;

    return (
        <>
            {shell.channels.map((channel) => {
                const href = `${base}/${channel.id}`;

                return (
                    <div key={channel.id} className={row}>
                        <Link
                            href={href}
                            onClick={onOpen}
                            aria-current={url === href ? 'page' : undefined}
                            className="flex min-h-11 min-w-0 flex-1 items-center gap-2 rounded-lg px-3 text-muted hover:text-ink aria-[current=page]:font-medium aria-[current=page]:text-ink"
                        >
                            <span aria-hidden="true" className="w-4 shrink-0 text-center font-mono">
                                {channel.visibility === 'private' ? <LockIcon /> : '#'}
                            </span>
                            <span
                                className={`truncate ${alerts(channel.notification_level) && unread[channel.id] > 0 ? 'font-semibold text-ink' : ''}`}
                            >
                                {channel.name}
                            </span>
                            {channel.visibility === 'private' && <span className="sr-only">{t('shell.private')}</span>}
                            {channel.notification_level === 'nothing' && (
                                <>
                                    <span className="sr-only">{t('shell.muted')}</span>
                                    {shell.channel_mute && <MutedMark />}
                                </>
                            )}
                            <UnreadPill
                                badge={unreadBadge(
                                    channel.notification_level,
                                    unread[channel.id] ?? 0,
                                    mentions[channel.id] ?? 0,
                                )}
                            />
                        </Link>
                        {shell.channel_mute && (
                            <MuteMenu
                                url={href}
                                name={`#${channel.name}`}
                                muted={channel.notification_level === 'nothing'}
                                current={url === href}
                            />
                        )}
                    </div>
                );
            })}
        </>
    );
}

function DirectRows({ data }: { data: SidebarData }) {
    const { t } = useI18n();
    const { shell, url, onOpen, unread, agents, directMessages } = data;
    const base = `/workspaces/${shell.workspace.id}/channels`;

    return (
        <>
            {directMessages.map((item) => {
                const href = `${base}/${item.id}`;
                const other = item.direct.members.find((member) => member.id !== shell.member.id);
                const directAgent = item.direct.agent && agents.find((agent) => agent.id === item.direct.agent?.id);
                if (!other && !directAgent) {
                    return null;
                }
                const name = directAgent ? `@${directAgent.name}` : (other?.name ?? '');

                return (
                    <div key={item.id} className={row}>
                        <Link
                            href={href}
                            onClick={onOpen}
                            aria-current={url === href ? 'page' : undefined}
                            className="flex min-h-11 min-w-0 flex-1 items-center gap-2.5 rounded-lg px-3 text-muted hover:text-ink aria-[current=page]:font-medium aria-[current=page]:text-ink"
                        >
                            {directAgent ? (
                                <AgentAvatar
                                    kit={directAgent.kit}
                                    size={20}
                                    ring={ringOf(directAgent)}
                                    agentId={directAgent.id}
                                />
                            ) : (
                                other && <MemberAvatar memberId={other.id} name={other.name} size={24} />
                            )}
                            <span
                                className={`truncate ${alerts(item.notification_level) && unread[item.id] > 0 ? 'font-semibold text-ink' : ''}`}
                            >
                                {name}
                            </span>
                            {item.notification_level === 'nothing' && (
                                <>
                                    <span className="sr-only">{t('shell.muted')}</span>
                                    {shell.channel_mute && <MutedMark />}
                                </>
                            )}
                            <UnreadPill badge={unreadBadge(item.notification_level, unread[item.id] ?? 0, 0, true)} />
                        </Link>
                        {shell.channel_mute && (
                            <MuteMenu
                                url={href}
                                name={name}
                                muted={item.notification_level === 'nothing'}
                                current={url === href}
                            />
                        )}
                    </div>
                );
            })}
        </>
    );
}

function AgentRows({ data }: { data: SidebarData }) {
    const { t } = useI18n();
    const { shell, url, onOpen, agents, setMessagedAgent } = data;
    const { onboarding, open: openGuide } = useGuide();
    const base = `/workspaces/${shell.workspace.id}/channels`;
    const devices = `/workspaces/${shell.workspace.id}/devices`;
    const catalog = `/workspaces/${shell.workspace.id}/mcp-servers`;

    return (
        <>
            {agents.length === 0 && <p className="px-3 py-2 text-sm text-muted">{t('shell.no_agents')}</p>}
            {agents.map((agent) => {
                const href = `/workspaces/${shell.workspace.id}/agents/${agent.id}`;

                return (
                    <div key={agent.id} className="flex items-center">
                        <Link
                            href={href}
                            onClick={onOpen}
                            aria-current={url === href ? 'page' : undefined}
                            className="flex min-h-11 min-w-0 flex-1 items-center gap-2.5 rounded-lg px-3 py-1 text-muted hover:bg-canvas hover:text-ink aria-[current=page]:bg-canvas aria-[current=page]:text-ink"
                        >
                            <AgentAvatar kit={agent.kit} size={24} ring={ringOf(agent)} agentId={agent.id} />
                            <span className="flex min-w-0 flex-col leading-tight">
                                <span className="flex min-w-0 items-center gap-1.5 text-ink">
                                    <span className="truncate">{agent.name}</span>
                                    <CliChip cli={agent.cli} />
                                    {agent.paused && <span className="text-xs text-muted">{t('shell.paused')}</span>}
                                </span>
                                <span className="truncate text-xs">
                                    {agent.device === null ? (
                                        t('agent.unbound')
                                    ) : (
                                        <>
                                            <DeviceDot state={agent.device.state} />{' '}
                                            {agent.device.name.replace(/\.local$/, '')} · {agent.root_name}
                                        </>
                                    )}
                                    <span className="sr-only"> {t(STATUS[ringOf(agent)])}</span>
                                </span>
                            </span>
                        </Link>
                        <button
                            type="button"
                            aria-label={t('shell.direct_message_to', { name: agent.name })}
                            title={t('shell.direct_message')}
                            onClick={() => {
                                if (agent.direct_message_id === null) {
                                    setMessagedAgent(agent.id);
                                } else {
                                    onOpen();
                                    router.visit(`${base}/${agent.direct_message_id}`);
                                }
                            }}
                            className="flex size-11 shrink-0 items-center justify-center rounded-lg text-sm text-muted hover:bg-canvas hover:text-ink"
                        >
                            <span aria-hidden="true">✉</span>
                        </button>
                    </div>
                );
            })}
            {onboarding && !isDone(onboarding.steps, 'agent') ? (
                <button type="button" onClick={() => openGuide('agent')} className={`${link} text-left`}>
                    {t('guide.agent')}
                </button>
            ) : (
                shell.member.role !== 'member' && (
                    <NewAgentDrawer workspaceId={shell.workspace.id} className={`${link} text-left`} />
                )
            )}
            <Link href={devices} onClick={onOpen} aria-current={url === devices ? 'page' : undefined} className={link}>
                {t('shell.my_devices')}
            </Link>
            {shell.member.role !== 'member' && (
                <Link
                    href={catalog}
                    onClick={onOpen}
                    aria-current={url === catalog ? 'page' : undefined}
                    className={link}
                >
                    {t('shell.mcp_tools')}
                </Link>
            )}
        </>
    );
}

function WorkspaceMenu({ shell, onOpen, onCollapse }: { shell: Shell; onOpen: () => void; onCollapse: () => void }) {
    const { t } = useI18n();
    const dialog = useRef<HTMLDialogElement>(null);
    const menu = useRef<HTMLDivElement>(null);
    const base = `/workspaces/${shell.workspace.id}/members`;
    const item = 'flex min-h-11 w-full items-center rounded-lg px-2 text-left text-sm hover:bg-canvas';

    return (
        <>
            <div className="flex min-h-14 items-center gap-1 border-b border-line pr-1.5">
                <button
                    type="button"
                    popoverTarget="workspace-menu"
                    aria-label={t('shell.workspace_menu', { name: shell.workspace.name })}
                    className="flex min-h-14 min-w-0 flex-1 items-center gap-2 px-4 text-left font-display text-lg font-semibold"
                >
                    <span className="truncate">{shell.workspace.name}</span>
                    <span aria-hidden="true" className="text-sm text-muted">
                        ▾
                    </span>
                </button>
                <SidebarToggle label={t('shell.collapse_sidebar')} onClick={onCollapse} />
            </div>
            <div
                id="workspace-menu"
                ref={menu}
                popover="auto"
                className="inset-auto top-14 left-16 m-0 w-56 rounded-xl border border-line bg-panel p-2 text-ink shadow-lg"
            >
                <Link
                    href={base}
                    onClick={() => {
                        menu.current?.hidePopover();
                        onOpen();
                    }}
                    className={item}
                >
                    {t('common.members')}
                </Link>
                {shell.member.role !== 'member' && (
                    <Link
                        href={`/workspaces/${shell.workspace.id}/audit-events`}
                        onClick={() => {
                            menu.current?.hidePopover();
                            onOpen();
                        }}
                        className={item}
                    >
                        {t('audit.title')}
                    </Link>
                )}
                <button
                    type="button"
                    onClick={() => {
                        menu.current?.hidePopover();
                        dialog.current?.showModal();
                    }}
                    className={`${item} text-danger`}
                >
                    {t('shell.leave_workspace')}
                </button>
            </div>
            <dialog
                ref={dialog}
                aria-labelledby="leave-workspace-title"
                {...closeOnBackdrop}
                className="m-auto w-[min(26rem,calc(100vw-2rem))] rounded-xl border border-line bg-panel p-5 text-ink shadow-lg backdrop:bg-black/40"
            >
                <Form
                    action={`${base}/${shell.member.id}`}
                    method="delete"
                    onSuccess={() => dialog.current?.close()}
                    className="flex flex-col gap-4"
                >
                    {({ errors, processing }) => (
                        <>
                            <h2 id="leave-workspace-title" className="font-display text-lg font-semibold">
                                {t('shell.leave_workspace')}
                            </h2>
                            <p className="text-sm text-muted">
                                {t('shell.leave_workspace_body', { name: shell.workspace.name })}
                            </p>
                            {errors.form && (
                                <p role="alert" className="text-sm text-danger">
                                    {errors.form}
                                </p>
                            )}
                            <div className="flex justify-end gap-2">
                                <button
                                    type="button"
                                    onClick={() => dialog.current?.close()}
                                    className="min-h-11 rounded-lg px-4 text-sm text-muted hover:text-ink"
                                >
                                    {t('common.cancel')}
                                </button>
                                <button
                                    type="submit"
                                    disabled={processing}
                                    className="min-h-11 rounded-lg border border-danger px-4 font-medium text-danger disabled:opacity-60"
                                >
                                    {t('common.sign_out')}
                                </button>
                            </div>
                        </>
                    )}
                </Form>
            </dialog>
        </>
    );
}

/** The key of the words that say what an `Agent` is doing, for `t`. */
export const STATUS: Record<AvatarRing, Key> = {
    idle: 'shell.status_idle',
    running: 'shell.status_running',
    queued: 'shell.status_queued',
    approval: 'shell.status_approval',
    off: 'shell.status_off',
};

/** `off` when the `Agent` has no `Device`, the `Device` isn't online or the `Agent` is paused; otherwise the activity. */
export function ringOf(agent: {
    paused: boolean;
    activity: AgentItem['activity'];
    device: { state: DeviceState } | null;
}): AvatarRing {
    if (agent.paused || agent.device?.state !== 'online') {
        return 'off';
    }

    return agent.activity === 'awaiting_approval' ? 'approval' : agent.activity;
}

function DeviceDot({ state }: { state: DeviceState }) {
    return (
        <span
            aria-hidden="true"
            className={`inline-block size-1.5 rounded-full align-middle ${state === 'online' ? 'bg-accent' : 'bg-muted'}`}
        />
    );
}

function sortAgents(agents: AgentItem[]): AgentItem[] {
    return [...agents].sort((a, b) => Number(a.paused) - Number(b.paused) || a.name.localeCompare(b.name));
}

/** The props' agents, kept current by `agent.updated` and `device.updated` until the next page or reload. */
function useAgents(shell: Shell): AgentItem[] {
    const [agents, setAgents] = useState(shell.agents);
    const [source, setSource] = useState(shell.agents);
    if (source !== shell.agents) {
        setSource(shell.agents);
        setAgents(shell.agents);
    }

    // A View Transition swallows every click while it runs, and another Agent starts it, not the user.
    const lastPointer = useRef(-Infinity);
    useEffect(() => {
        const note = () => {
            lastPointer.current = performance.now();
        };
        window.addEventListener('pointerdown', note, { capture: true, passive: true });
        return () => window.removeEventListener('pointerdown', note, { capture: true });
    }, []);

    // The cards glide to their new `Column`; "Atenção imediata" follows the same event.
    // Not under an open modal: the snapshots of a View Transition paint above the top layer, so a card would glide over it.
    useStreamEvent('board.updated', () =>
        router.reload({
            only: ['shell', 'board'],
            viewTransition:
                !document.querySelector('dialog[open]') &&
                document.querySelector('[style*="view-transition-name"]') !== null &&
                performance.now() - lastPointer.current > 1000,
        }),
    );
    useStreamEvent<AgentUpdate>('agent.updated', (update) =>
        setAgents((current) =>
            sortAgents(current.map((agent) => (agent.id === update.id ? { ...agent, ...update } : agent))),
        ),
    );
    useStreamEvent<{ id: number; state: DeviceState }>('device.updated', (update) =>
        setAgents((current) =>
            current.map((agent) =>
                agent.device?.id === update.id ? { ...agent, device: { ...agent.device, state: update.state } } : agent,
            ),
        ),
    );

    return agents;
}

/** The crossed bell of a silenced conversation in the sidebar. */
function MutedMark() {
    return (
        <span aria-hidden="true" className="ml-auto text-muted opacity-70">
            <BellIcon off />
        </span>
    );
}

/** A conversation at `Nothing` neither bolds nor counts. */
function alerts(level: NotificationLevel): boolean {
    return level !== 'nothing';
}

/**
 * The props' unread counts and the part of them that mentions the `Member`, kept current by the stream until the
 * next page or reload brings new ones.
 */
function useUnreadCounts(shell: Shell): { unread: Record<number, number>; mentions: Record<number, number> } {
    const items = () => [...shell.channels, ...shell.direct_messages];
    const fromProps = () => ({
        unread: Object.fromEntries(items().map((item) => [item.id, item.unread_count])),
        mentions: Object.fromEntries(items().map((item) => [item.id, item.mention_count])),
    });
    const [counts, setCounts] = useState(fromProps);
    const [source, setSource] = useState(shell);
    if (source.channels !== shell.channels || source.direct_messages !== shell.direct_messages) {
        setSource(shell);
        setCounts(fromProps());
    }

    useStreamEvent<ReadMarkerState>('read_marker.updated', (marker) => {
        if (marker.kind !== 'thread') {
            // The mentions are among the unread: with none unread there is none to count.
            setCounts((current) => ({
                unread: { ...current.unread, [marker.channel_id]: marker.unread_count },
                mentions:
                    marker.unread_count === 0
                        ? { ...current.mentions, [marker.channel_id]: 0 }
                        : {
                              ...current.mentions,
                              [marker.channel_id]: Math.min(
                                  current.mentions[marker.channel_id] ?? 0,
                                  marker.unread_count,
                              ),
                          },
            }));
        }
    });
    useStreamEvent<MessagePayload>('message.created', (message) => {
        // A reply in a `Thread` never counts as unread in its root.
        if (
            message.conversation.kind !== 'thread' &&
            (message.author.type !== 'member' || message.author.member_id !== shell.member.id) &&
            !advancesNow(message.channel_id)
        ) {
            const mentioned = mentionsHandle(message.body, shell.member.handle);
            setCounts((current) => ({
                unread: { ...current.unread, [message.channel_id]: (current.unread[message.channel_id] ?? 0) + 1 },
                mentions: {
                    ...current.mentions,
                    [message.channel_id]: (current.mentions[message.channel_id] ?? 0) + (mentioned ? 1 : 0),
                },
            }));
        }
    });

    return counts;
}

/** The `DirectMessage`s from the props, with the one of a new root `Message` moved to the top until the next reload. */
function useDirectMessages(shell: Shell): DirectItem[] {
    const [items, setItems] = useState(shell.direct_messages);
    const [source, setSource] = useState(shell.direct_messages);
    if (source !== shell.direct_messages) {
        setSource(shell.direct_messages);
        setItems(shell.direct_messages);
    }

    useStreamEvent<MessagePayload>('message.created', ({ conversation }) => {
        if (conversation.kind !== 'direct' || conversation.direct === null) {
            return;
        }
        const { id, direct } = conversation;
        setItems((current) => [
            current.find((item) => item.id === id) ?? {
                id,
                direct,
                unread_count: 0,
                mention_count: 0,
                notification_level: 'all',
                muted_until: null,
            },
            ...current.filter((item) => item.id !== id),
        ]);
    });

    return items;
}

const input =
    'min-h-11 w-full rounded-lg border border-line bg-canvas px-3 text-base text-ink outline-none focus:border-accent focus:ring-2 focus:ring-accent/30';

function CreateChannel({ action, icon = false }: { action: string; icon?: boolean }) {
    const { t } = useI18n();
    const dialog = useRef<HTMLDialogElement>(null);

    return (
        <>
            <button
                type="button"
                onClick={() => dialog.current?.showModal()}
                className="flex min-h-11 items-center gap-2 rounded-lg px-3 text-left text-sm text-muted hover:bg-canvas hover:text-ink"
            >
                {icon && (
                    <span aria-hidden="true" className="w-4 text-center text-base leading-none">
                        +
                    </span>
                )}
                {t('shell.create_channel')}
            </button>
            <dialog
                ref={dialog}
                aria-labelledby="create-channel-title"
                {...closeOnBackdrop}
                className="m-auto w-[min(26rem,calc(100vw-2rem))] rounded-xl border border-line bg-panel p-5 text-ink shadow-lg backdrop:bg-black/40"
            >
                <Form
                    action={action}
                    method="post"
                    resetOnSuccess
                    onSuccess={() => dialog.current?.close()}
                    className="flex flex-col gap-4"
                >
                    {({ errors, processing }) => (
                        <>
                            <h2 id="create-channel-title" className="font-display text-lg font-semibold">
                                {t('shell.create_channel')}
                            </h2>
                            <label className="flex flex-col gap-1.5 text-sm font-medium">
                                {t('common.name')}
                                <input name="name" required maxLength={80} autoFocus className={input} />
                            </label>
                            {errors.name && (
                                <p role="alert" className="text-sm text-danger">
                                    {errors.name}
                                </p>
                            )}
                            <fieldset className="flex flex-col">
                                <legend className="pb-1 text-sm font-medium">{t('shell.visibility')}</legend>
                                {(
                                    [
                                        ['public', 'shell.public_channel'],
                                        ['private', 'shell.private_channel'],
                                    ] as const
                                ).map(([value, label]) => (
                                    <label key={value} className="flex min-h-11 items-center gap-3 text-sm">
                                        <input
                                            type="radio"
                                            name="visibility"
                                            value={value}
                                            defaultChecked={value === 'public'}
                                            className="size-4 accent-accent"
                                        />
                                        {t(label)}
                                    </label>
                                ))}
                            </fieldset>
                            <div className="flex justify-end gap-2">
                                <button
                                    type="button"
                                    onClick={() => dialog.current?.close()}
                                    className="min-h-11 rounded-lg px-4 text-sm text-muted hover:text-ink"
                                >
                                    {t('common.cancel')}
                                </button>
                                <button
                                    type="submit"
                                    disabled={processing}
                                    className="min-h-11 rounded-lg bg-accent px-4 font-medium text-on-accent press disabled:opacity-60"
                                >
                                    {t('common.create')}
                                </button>
                            </div>
                        </>
                    )}
                </Form>
            </dialog>
        </>
    );
}

export function LockIcon() {
    return (
        <svg width="14" height="14" viewBox="0 0 16 16" fill="none" className="inline stroke-current" strokeWidth="1.6">
            <rect x="3" y="7" width="10" height="7" rx="1.5" />
            <path d="M5.5 7V5a2.5 2.5 0 0 1 5 0v2" />
        </svg>
    );
}

/** The props' requests, kept current by `approval.updated` and drawer decisions: only `Pending` ones the `Member` may decide (and the opened one) stay. */
function useAttention(shell: Shell, opened: number | null) {
    const index = (list: ApprovalPayload[]) => Object.fromEntries(list.map((approval) => [approval.id, approval]));
    const [known, setKnown] = useState(() => index(shell.attention));
    const [source, setSource] = useState(shell.attention);
    const closed = useRef(new Set<number>());
    if (source !== shell.attention) {
        setSource(shell.attention);
        setKnown(index(shell.attention));
        closed.current.clear();
    }

    const apply = (approval: ApprovalPayload) => {
        if (approval.state !== 'pending') {
            closed.current.add(approval.id);
        } else if (closed.current.has(approval.id)) {
            return;
        }
        setKnown((current) => {
            if ((approval.state === 'pending' && approval.can_decide) || approval.id === opened) {
                return { ...current, [approval.id]: approval };
            }
            if (!(approval.id in current)) {
                return current;
            }
            const { [approval.id]: _, ...rest } = current;

            return rest;
        });
    };

    useStreamEvent<ApprovalPayload>('approval.updated', apply);

    const drop = (id: number) =>
        setKnown((current) => {
            const item = current[id];
            if (!item || (item.state === 'pending' && item.can_decide)) {
                return current;
            }
            const { [id]: _, ...rest } = current;

            return rest;
        });

    return { known, apply, drop };
}

type LiveAttention = {
    known: Record<number, ApprovalPayload>;
    apply: (approval: ApprovalPayload) => void;
    drop: (id: number) => void;
    opened: number | null;
    setOpened: (id: number | null) => void;
    approvals: ApprovalPayload[];
    items: Item[];
    /** How many entries the list shows now. */
    count: number;
    /** The same count over every `Workspace`: the title, the badge and the dots add up to it. */
    total: number;
    countOf: (workspaceId: number) => number;
};

const LiveAttentionContext = createContext<LiveAttention | null>(null);

function useLiveAttention(): LiveAttention {
    const live = useContext(LiveAttentionContext);
    if (live === null) {
        throw new Error('The attention lives inside the shell.');
    }

    return live;
}

const RELOAD_AFTER = 400;
const ENDED = ['failed', 'interrupted', 'stopped', 'completed'];

/**
 * The one count of "Atenção imediata". The approvals stay current by the stream; the other entries come with the
 * props, leave when their conversation is read, and the shell reloads when a mention, a `DirectMessage` or the end of
 * a `Run` arrives.
 */
function AttentionProvider({ shell, children }: { shell: Shell; children: ReactNode }) {
    const [opened, setOpened] = useState<number | null>(null);
    const { known, apply, drop } = useAttention(shell, opened);
    const [read, setRead] = useState<number[]>([]);
    const [source, setSource] = useState(shell.attention_items);
    if (source !== shell.attention_items) {
        setSource(shell.attention_items);
        setRead([]);
    }
    const timer = useRef<number | null>(null);
    const reload = () => {
        if (timer.current === null) {
            timer.current = window.setTimeout(() => {
                timer.current = null;
                router.reload({ only: ['shell'] });
            }, RELOAD_AFTER);
        }
    };
    useEffect(
        () => () => {
            if (timer.current !== null) {
                window.clearTimeout(timer.current);
            }
        },
        [],
    );

    useStreamEvent<ReadMarkerState>('read_marker.updated', (marker) => {
        if (marker.unread_count === 0) {
            setRead((current) => [...current, marker.channel_id]);
        }
    });
    useStreamEvent<MessagePayload>('message.created', (message) => {
        const mine = message.author.type === 'member' && message.author.member_id === shell.member.id;
        if (
            !mine &&
            !advancesNow(message.channel_id) &&
            (message.conversation.kind === 'direct' || mentionsHandle(message.body, shell.member.handle))
        ) {
            reload();
        }
    });
    useStreamEvent<RunPayload>('run.updated', (run) => {
        if (ENDED.includes(run.status)) {
            reload();
        }
    });

    const approvals = Object.values(known)
        .filter((approval) => approval.state === 'pending' && approval.can_decide)
        .sort((a, b) => a.expires_at.localeCompare(b.expires_at) || a.id - b.id);
    const items = shell.attention_items.filter((item) => !('channel_id' in item) || !read.includes(item.channel_id));
    const count = approvals.length + shell.waiting_tasks.length + items.length;
    const served = shell.attention_by_workspace.find((entry) => entry.workspace_id === shell.workspace.id)?.count ?? 0;
    const total = shell.attention_total - served + count;
    const countOf = (workspaceId: number) =>
        workspaceId === shell.workspace.id
            ? count
            : (shell.attention_by_workspace.find((entry) => entry.workspace_id === workspaceId)?.count ?? 0);

    return (
        <LiveAttentionContext.Provider
            value={{ known, apply, drop, opened, setOpened, approvals, items, count, total, countOf }}
        >
            <TabBadge />
            {children}
        </LiveAttentionContext.Provider>
    );
}

function TabBadge() {
    useAttentionBadge(useLiveAttention().total);

    return null;
}

/** The sidebar shows this many pending items; "Ver todos" opens the rest, so the channels stay on screen. */
const ATTENTION_SHOWN = 4;

function AttentionList({ shell, onOpen }: { shell: Shell; onOpen: () => void }) {
    const { t } = useI18n();
    const { known, apply, drop, opened, setOpened, approvals: items, items: entries, count } = useLiveAttention();
    const [showAll, setShowAll] = useState(false);

    const open = (approval: ApprovalPayload) => {
        const participates =
            approval.channel &&
            [...shell.channels, ...shell.direct_messages].some((item) => item.id === approval.channel?.id);
        if (!approval.channel || !participates) {
            setOpened(approval.id);

            return;
        }
        onOpen();
        const url = `/workspaces/${shell.workspace.id}/channels/${approval.channel.id}`;
        const target = approval.task_id
            ? `${url}?task=${approval.task_id}`
            : approval.thread_parent_message_id
              ? `${url}?thread=${approval.thread_parent_message_id}`
              : url;
        if (window.location.pathname + window.location.search === target) {
            window.history.replaceState(window.history.state, '', `#approval-${approval.id}`);
            // On a phone the conversation is hidden until `onOpen` renders.
            setTimeout(() => flashApproval(approval.id), 50);
        } else {
            router.visit(`${target}#approval-${approval.id}`);
        }
    };

    const rows = [
        ...items.map((approval) => (
            <AttentionItem key={approval.id} approval={approval} onClick={() => open(approval)} />
        )),
        ...entries.map((entry, index) => (
            <AttentionEntry key={`${entry.kind}-${index}`} entry={entry} onOpen={onOpen} />
        )),
        ...shell.waiting_tasks.map((task) => (
            <Link
                key={task.id}
                href={`/workspaces/${shell.workspace.id}/channels/${task.channel_id}?task=${task.id}`}
                onClick={onOpen}
                className="flex min-h-11 w-full flex-col justify-center rounded-lg border border-(--warn-border) bg-(--warn-bg) px-3 py-1.5 text-left leading-tight hover:bg-canvas"
            >
                <span className="truncate text-sm text-ink">{task.title}</span>
                <span className="truncate text-xs text-muted">
                    {TASK_STATES[task.state] && t(TASK_STATES[task.state]!)} · #{task.channel_name}
                </span>
            </Link>
        )),
    ];
    const shown = rows.map((row, index) =>
        index < ATTENTION_SHOWN ? (
            row
        ) : showAll ? (
            <div key={row.key} className="reveal flex flex-col gap-0.5">
                {row}
            </div>
        ) : null,
    );

    return (
        <section aria-labelledby="attention-title" className="flex flex-col gap-0.5 border-b border-line p-2">
            <h2
                id="attention-title"
                className="px-3 pt-1 pb-0.5 text-xs font-medium uppercase tracking-wide text-(--warn-fg)"
            >
                {t('shell.attention')}
                {count > 0 && <span className="ml-1.5 tabular-nums">{count}</span>}
            </h2>
            {shell.dnd_summary && <DndSummaryNotice summary={shell.dnd_summary} />}
            {shell.enable_notifications && (
                <EnableNotifications href={`/workspaces/${shell.workspace.id}/notifications`} onOpen={onOpen} />
            )}
            {count === 0 && (
                <p className="px-3 py-2 text-sm text-muted">
                    {t(shell.onboarding ? 'guide.no_approvals' : 'shell.nothing_pending')}
                </p>
            )}
            {shown}
            {rows.length > ATTENTION_SHOWN && (
                <button
                    type="button"
                    aria-expanded={showAll}
                    onClick={() => setShowAll(!showAll)}
                    className="flex min-h-11 items-center rounded-lg px-3 text-left text-sm text-muted transition-colors duration-200 ease-ui hover:bg-canvas hover:text-ink"
                >
                    {showAll ? t('shell.see_less') : t('shell.see_all', { count: rows.length })}
                </button>
            )}
            <Checklist />
            <ApprovalDrawer
                approval={opened === null ? null : (known[opened] ?? null)}
                onDecided={apply}
                onClose={() => {
                    if (opened !== null) {
                        drop(opened);
                    }
                    setOpened(null);
                }}
            />
        </section>
    );
}

function AttentionItem({ approval, onClick }: { approval: ApprovalPayload; onClick: () => void }) {
    const { t } = useI18n();
    const seconds = useSecondsLeft(approval.expires_at, true);
    const urgent = seconds <= URGENT_MINUTES * 60;
    const start = summary(approval.action, approval.root).replace(/\s+/g, ' ').trim();

    return (
        <button
            type="button"
            onClick={onClick}
            className="flex min-h-11 w-full items-center gap-2.5 rounded-lg border border-(--warn-border) bg-(--warn-bg) px-3 py-1.5 text-left hover:bg-canvas"
        >
            <AgentAvatar kit={approval.agent.kit} size={24} ring="approval" agentId={approval.agent.id} />
            <span className="flex min-w-0 flex-1 flex-col leading-tight">
                <span className="truncate text-sm text-ink">
                    {approval.agent.name} · {title(approval.action, t)}
                </span>
                <span className="line-clamp-2 break-words font-mono text-xs text-ink" title={start}>
                    {start}
                </span>
                <span className="truncate text-xs text-muted" title={`${approval.device_name} · ${approval.root}`}>
                    <span className={urgent ? 'font-medium text-(--warn-fg)' : 'text-(--warn-fg)'}>
                        <span className="tabular-nums">{t('approval.expires_in', { time: expiresIn(seconds) })}</span>
                    </span>
                    {` · ${approval.conversation_label} · ${shortRoot(approval.root)}`}
                </span>
            </span>
        </button>
    );
}
