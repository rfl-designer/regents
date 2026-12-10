import type { AttachmentPayload, MessagePayload } from '@/types/messages';

/** A piece of text; a `hit` is a word of the search, and the page shows it in `<mark>`. The text is never read as HTML. */
export type Part = { text: string; hit: boolean };

export type Snippet = { parts: Part[]; before: boolean; after: boolean };

export type SearchResult = {
    id: number;
    /** The `Message` in its context. */
    href: string;
    author: MessagePayload['author'];
    conversation: string;
    in_thread: boolean;
    created_at: string;
    snippet: Snippet;
    files: (AttachmentPayload & { marked: Part[] })[];
};

export const WHEN = new Intl.DateTimeFormat('pt-BR', { dateStyle: 'short', timeStyle: 'short' });

export function authorName(author: SearchResult['author']): string {
    switch (author.type) {
        case 'member':
            return author.name;
        case 'agent':
            return `@${author.name}`;
        case 'routine':
            return `Routine · ${author.name}`;
        default:
            return 'Regents';
    }
}
