/** One word for the same kind of tool in the 3 CLIs: claude, codex and agy name them differently. */
const KINDS: Record<string, string> = {
    Bash: 'Comando',
    run_command: 'Comando',
    Edit: 'Edição',
    MultiEdit: 'Edição',
    Write: 'Edição',
    NotebookEdit: 'Edição',
    write_file: 'Edição',
    write_to_file: 'Edição',
    edit_file: 'Edição',
    replace: 'Edição',
    replace_file_content: 'Edição',
    Read: 'Leitura',
    read_file: 'Leitura',
    view_file: 'Leitura',
    Glob: 'Busca',
    Grep: 'Busca',
    glob: 'Busca',
    grep_search: 'Busca',
    list_dir: 'Busca',
    list_directory: 'Busca',
    mcp__regents__wiki_search: 'Busca na Wiki',
    mcp__regents__wiki_read: 'Leitura da página',
    mcp__regents__wiki_write: 'Gravação da página',
    mcp__regents__memory_read: 'Leitura da memória',
    mcp__regents__memory_write: 'Gravação da memória',
};

/** The one word of a tool every CLI has (Comando, Edição, Leitura, Busca), `undefined` for the others. */
export function toolKind(raw: string): string | undefined {
    return KINDS[raw];
}

/** `Bash` and `run_command` read as "Comando"; `mcp__regents__github__create_issue`, or the `github__create_issue` of an approval, reads as "github · create_issue". */
export function toolName(raw: string): string {
    return (
        KINDS[raw] ??
        raw
            .replace(/^mcp__regents__/, '')
            .replace(/^mcp__/, '')
            .replace('__', ' · ')
    );
}
