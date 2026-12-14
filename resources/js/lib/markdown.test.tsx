import { renderToStaticMarkup } from 'react-dom/server';
import Markdown from 'react-markdown';
import remarkGfm from 'remark-gfm';
import { describe, expect, it } from 'vite-plus/test';

import { codeLanguage, labelTableCells } from '@/lib/markdown';

const render = (body: string) =>
    renderToStaticMarkup(
        <Markdown remarkPlugins={[remarkGfm]} rehypePlugins={[labelTableCells]}>
            {body}
        </Markdown>,
    );

describe('labelTableCells', () => {
    it('gives each body cell the header of its column and wraps its content', () => {
        const html = render('| Opção | Custo |\n|---|---:|\n| Redis `gerenciado` | R$ 420 |');

        expect(html).toContain('<td data-label="Opção"><span>Redis <code>gerenciado</code></span></td>');
        expect(html).toContain('data-label="Custo"');
        expect(html).toContain('<th>Opção</th>');
    });

    it('gives an empty label to a cell without a header', () => {
        const html = render('| A |\n|---|\n| 1 | 2 |');

        expect(html).toContain('data-label="A"');
    });
});

describe('codeLanguage', () => {
    it('reads the language of a fenced block', () => {
        expect(codeLanguage(['language-typescript'])).toBe('typescript');
        expect(codeLanguage('language-bash')).toBe('bash');
        expect(codeLanguage(undefined)).toBeNull();
    });
});
