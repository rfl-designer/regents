type HastNode = {
    type: string;
    tagName?: string;
    value?: string;
    properties?: Record<string, unknown>;
    children?: HastNode[];
};

const elements = (node: HastNode, tagName: string): HastNode[] =>
    (node.children ?? []).flatMap((child) =>
        child.tagName === tagName ? [child] : child.type === 'element' ? elements(child, tagName) : [],
    );

const textOf = (node: HastNode): string => node.value ?? node.children?.map(textOf).join('') ?? '';

/**
 * A rehype plugin that gives each body cell of a table the text of its column header in `data-label`, and wraps
 * the content of the cell in one `<span>`. In a narrow message, CSS shows each row as a card of label and value.
 */
export function labelTableCells() {
    return (tree: HastNode) => {
        for (const table of elements(tree, 'table')) {
            const labels = elements(table, 'th').map(textOf);
            for (const body of elements(table, 'tbody')) {
                for (const row of elements(body, 'tr')) {
                    elements(row, 'td').forEach((cell, index) => {
                        cell.properties = { ...cell.properties, dataLabel: labels[index] ?? '' };
                        cell.children = [
                            { type: 'element', tagName: 'span', properties: {}, children: cell.children ?? [] },
                        ];
                    });
                }
            }
        }
    };
}

/** The language of a fenced code block, from the `language-*` class that remark gives its `<code>`. */
export function codeLanguage(className: unknown): string | null {
    const classes = Array.isArray(className) ? className : typeof className === 'string' ? className.split(' ') : [];
    const language = classes.find((name) => typeof name === 'string' && name.startsWith('language-'));

    return typeof language === 'string' ? language.slice('language-'.length) : null;
}
