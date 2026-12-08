import CliChip from '@/components/CliChip';
import AgentAvatar from '@/components/AgentAvatar';
import { ringOf, STATUS } from '@/layouts/ShellLayout';
import type { ChannelAgent } from '@/types/agents';

export type Mention = { start: number; query: string };

/** The `@token` right before the cursor: it starts the text or follows a character that is not a letter, digit or hyphen. */
export function findMention(text: string, cursor: number): Mention | null {
    const found = /(^|[^A-Za-z0-9-])@([A-Za-z0-9-]*)$/.exec(text.slice(0, cursor));

    return found ? { start: found.index + found[1].length, query: found[2] } : null;
}

/** The active `Agent`s whose name starts with the token. */
export function mentionMatches(agents: ChannelAgent[], mention: Mention | null): ChannelAgent[] {
    if (!mention) {
        return [];
    }
    const query = mention.query.toLowerCase();

    return agents.filter((agent) => !agent.paused && agent.name.startsWith(query));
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

export function optionId(agent: ChannelAgent): string {
    return `mention-${agent.id}`;
}

type Props = { matches: ChannelAgent[]; active: number; onPick: (agent: ChannelAgent) => void };

export default function MentionAutocomplete({ matches, active, onPick }: Props) {
    return (
        <ul
            id={MENTION_LIST_ID}
            role="listbox"
            aria-label="Agents do canal"
            className="absolute inset-x-2 bottom-full mb-1 max-h-60 overflow-y-auto rounded-xl border border-line bg-panel p-1 text-ink shadow-lg min-[821px]:inset-x-4"
        >
            {matches.map((agent, index) => (
                <li
                    key={agent.id}
                    id={optionId(agent)}
                    role="option"
                    aria-selected={index === active}
                    // The textarea keeps the focus, so the tap does not close the keyboard.
                    onMouseDown={(event) => event.preventDefault()}
                    onClick={() => onPick(agent)}
                    className="flex min-h-11 cursor-pointer items-center gap-2 rounded-lg px-2 text-sm aria-selected:bg-canvas"
                >
                    <AgentAvatar kit={agent.kit} size={24} ring={ringOf(agent)} agentId={agent.id} />
                    <span className="truncate font-medium">{agent.name}</span>
                    <CliChip cli={agent.cli} />
                    <span className="ml-auto shrink-0 text-xs text-muted">{STATUS[ringOf(agent)]}</span>
                </li>
            ))}
        </ul>
    );
}
