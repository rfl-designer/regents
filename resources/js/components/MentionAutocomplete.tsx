import CliChip from '@/components/CliChip';
import AgentAvatar from '@/components/AgentAvatar';
import MemberAvatar from '@/components/MemberAvatar';
import { ringOf, STATUS } from '@/layouts/ShellLayout';
import { useI18n } from '@/lib/i18n';
import type { ChannelAgent } from '@/types/agents';

export type Mention = { start: number; query: string };

/** The `@token` right before the cursor: it starts the text or follows a character that is not a letter, digit or hyphen. */
export function findMention(text: string, cursor: number): Mention | null {
    const found = /(^|[^A-Za-z0-9-])@([A-Za-z0-9-]*)$/.exec(text.slice(0, cursor));

    return found ? { start: found.index + found[1].length, query: found[2] } : null;
}

/** A `Member` of the conversation, named by `@handle`. */
export type MemberMention = { id: number; name: string; handle: string };

export type MentionOption =
    | { key: string; insert: string; agent: ChannelAgent }
    | { key: string; insert: string; member: MemberMention };

/** The active `Agent`s whose name starts with the token, then the `Member`s whose handle does. */
export function mentionMatches(
    agents: ChannelAgent[],
    members: MemberMention[],
    mention: Mention | null,
): MentionOption[] {
    if (!mention) {
        return [];
    }
    const query = mention.query.toLowerCase();

    return [
        ...agents
            .filter((agent) => !agent.paused && agent.name.startsWith(query))
            .map((agent) => ({ key: `agent-${agent.id}`, insert: agent.name, agent })),
        ...members
            .filter((member) => member.handle.startsWith(query))
            .map((member) => ({ key: `member-${member.id}`, insert: member.handle, member })),
    ];
}

/** Swaps the token for `@name ` and returns the cursor that goes after the space. */
export function applyMention(text: string, cursor: number, mention: Mention, name: string) {
    const inserted = `@${name} `;

    return {
        text: text.slice(0, mention.start) + inserted + text.slice(cursor),
        cursor: mention.start + inserted.length,
    };
}

export const MENTION_LIST_ID = 'mention-list';

export function optionId(option: MentionOption): string {
    return `mention-${option.key}`;
}

type Props = { matches: MentionOption[]; active: number; onPick: (option: MentionOption) => void };

export default function MentionAutocomplete({ matches, active, onPick }: Props) {
    const { t } = useI18n();

    return (
        <ul
            id={MENTION_LIST_ID}
            role="listbox"
            aria-label={t('mention.list')}
            className="absolute inset-x-2 bottom-full mb-1 max-h-60 overflow-y-auto rounded-xl border border-line bg-panel p-1 text-ink shadow-lg min-[821px]:inset-x-4"
        >
            {matches.map((option, index) => (
                <li
                    key={option.key}
                    id={optionId(option)}
                    role="option"
                    aria-selected={index === active}
                    // The textarea keeps the focus, so the tap does not close the keyboard.
                    onMouseDown={(event) => event.preventDefault()}
                    onClick={() => onPick(option)}
                    className="flex min-h-11 cursor-pointer items-center gap-2 overflow-hidden rounded-lg px-2 text-sm aria-selected:bg-canvas"
                >
                    {'agent' in option ? (
                        <>
                            <AgentAvatar
                                kit={option.agent.kit}
                                size={24}
                                ring={ringOf(option.agent)}
                                agentId={option.agent.id}
                            />
                            <span className="flex min-w-0 flex-col">
                                <span className="flex min-w-0 items-center gap-2">
                                    <span
                                        className={`truncate font-medium ${option.agent.device === null ? 'text-muted' : ''}`}
                                    >
                                        {option.agent.name}
                                    </span>
                                    <CliChip cli={option.agent.cli} />
                                </span>
                                {option.agent.is_maestro ? (
                                    <span className="truncate text-xs text-muted">{t('maestro.about_short')}</span>
                                ) : (
                                    option.agent.description && (
                                        <span className="truncate text-xs text-muted">{option.agent.description}</span>
                                    )
                                )}
                            </span>
                            <span className="ml-auto shrink-0 text-xs text-muted">
                                {option.agent.device === null ? t('agent.unbound') : t(STATUS[ringOf(option.agent)])}
                            </span>
                        </>
                    ) : (
                        <>
                            <MemberAvatar memberId={option.member.id} name={option.member.name} size={24} />
                            <span className="truncate font-medium">{option.member.name}</span>
                            <span className="truncate text-xs text-muted">@{option.member.handle}</span>
                            <span className="ml-auto shrink-0 text-xs text-muted">{t('mention.member')}</span>
                        </>
                    )}
                </li>
            ))}
        </ul>
    );
}
