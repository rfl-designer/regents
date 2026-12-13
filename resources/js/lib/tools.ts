import type { Key, Translate } from '@/lib/i18n';

/** One word for the same kind of tool in the 3 CLIs: claude, codex and agy name them differently. */
const KINDS: Record<string, Key> = {
    Bash: 'tool.command',
    run_command: 'tool.command',
    Edit: 'tool.edit',
    MultiEdit: 'tool.edit',
    Write: 'tool.edit',
    NotebookEdit: 'tool.edit',
    write_file: 'tool.edit',
    write_to_file: 'tool.edit',
    edit_file: 'tool.edit',
    replace: 'tool.edit',
    replace_file_content: 'tool.edit',
    Read: 'tool.read',
    read_file: 'tool.read',
    view_file: 'tool.read',
    Glob: 'tool.search',
    Grep: 'tool.search',
    glob: 'tool.search',
    grep_search: 'tool.search',
    list_dir: 'tool.search',
    list_directory: 'tool.search',
    mcp__regents__instructions_read: 'tool.instructions_read',
    mcp__regents__list_agents: 'tool.list_agents',
    mcp__regents__wiki_search: 'tool.wiki_search',
    mcp__regents__wiki_read: 'tool.wiki_read',
    mcp__regents__wiki_write: 'tool.wiki_write',
    mcp__regents__memory_read: 'tool.memory_read',
    mcp__regents__memory_write: 'tool.memory_write',
    mcp__regents__create_channel: 'tool.create_channel',
    mcp__regents__invite_to_channel: 'tool.invite_to_channel',
    mcp__regents__remove_from_channel: 'tool.remove_from_channel',
    mcp__regents__create_board: 'tool.create_board',
    mcp__regents__create_column: 'tool.create_column',
    mcp__regents__move_task: 'tool.move_task',
    mcp__regents__create_routine: 'tool.create_routine',
    mcp__regents__create_agent: 'tool.create_agent',
};

/** The one word of a tool every CLI has (command, edit, read, search), `undefined` for the others. */
export function toolKind(raw: string): Key | undefined {
    return KINDS[raw];
}

/** `Bash` and `run_command` read as "Comando"; `mcp__regents__github__create_issue`, or the `github__create_issue` of an approval, reads as "github · create_issue". */
export function toolName(raw: string, t: Translate): string {
    const kind = KINDS[raw];

    return kind
        ? t(kind)
        : raw
              .replace(/^mcp__regents__/, '')
              .replace(/^mcp__/, '')
              .replace('__', ' · ');
}

/** The keys where the 3 CLIs put what a tool works on: a file, a command, a pattern. */
const TARGETS = [
    'file_path',
    'notebook_path',
    'path',
    'TargetFile',
    'AbsolutePath',
    'DirectoryPath',
    'command',
    'cmd',
    'CommandLine',
    'pattern',
    'Query',
    'query',
];

/** What a tool works on, as one line: `resources/css/app.css`, `npx vp check`, `PartView`; `null` when the input has none. */
export function toolTarget(input: unknown): string | null {
    if (typeof input !== 'object' || input === null) {
        return null;
    }
    const fields = input as Record<string, unknown>;
    for (const key of TARGETS) {
        const value = Array.isArray(fields[key]) ? (fields[key] as unknown[]).join(' ') : fields[key];
        if (typeof value === 'string' && value.trim() !== '') {
            return value.trim().split('\n')[0];
        }
    }

    return null;
}
