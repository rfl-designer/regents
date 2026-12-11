import { renderToStaticMarkup } from 'react-dom/server';
import { expect, test, vi } from 'vite-plus/test';

import AgentInstructions from '@/components/AgentInstructions';

const page = vi.hoisted(() => ({ form: { content: '', base_revision: 0 } }));

vi.mock('@inertiajs/react', () => ({
    usePage: () => ({ props: { locale: 'pt-BR', shell: { member: { id: 1 }, workspace: { id: 1 } } } }),
    useForm: (initial: { content: string; base_revision: number }) => ({
        data: page.form,
        isDirty: page.form.content !== initial.content || page.form.base_revision !== initial.base_revision,
        errors: {},
        processing: false,
    }),
    router: {},
    Link: 'a',
}));

function render(content: string, draft: { content: string; base_revision: number }, canEdit = true) {
    page.form = draft;

    return renderToStaticMarkup(
        <AgentInstructions
            instructions={{ content, revision: 2, limit: 8192 }}
            url="/workspaces/1/agents/1/instructions"
            agentName="nora"
            canEdit={canEdit}
        />,
    );
}

const saveButton = (html: string) => /<button type="submit"[^>]*>/.exec(html)?.[0];

test('the button is free with 8192 bytes of new text and blocked with 8193', () => {
    const whole = 'é'.repeat(4096);

    const fits = render('', { content: `  ${whole}\n`, base_revision: 2 });
    const over = render('', { content: `${whole}a`, base_revision: 2 });

    expect(saveButton(fits)).not.toContain('disabled=""');
    expect(fits).toContain('8.192 de 8.192 bytes');
    expect(saveButton(over)).toContain('disabled=""');
    expect(over).toContain('8.193 de 8.192 bytes. Encurte o texto antes de gravar.');
});

test('the button is blocked without a change', () => {
    expect(saveButton(render('Revise.', { content: 'Revise.', base_revision: 2 }))).toContain('disabled=""');
});

test('a conflict shows the current text and keeps the draft', () => {
    const html = render('O texto de outra pessoa.', { content: 'O meu rascunho.', base_revision: 1 });

    expect(html).toContain('As instruções estão agora na revisão 2. Seu texto continua aqui.');
    expect(html).toMatch(/<pre[^>]*>O texto de outra pessoa\.<\/pre>/);
    expect(html).toMatch(/<textarea[^>]*>O meu rascunho\.<\/textarea>/);
    expect(html).toContain('Usar a revisão 2 como base');
});

test('without the right to edit there is only the formatted text', () => {
    const html = render('Revise **os PRs**.', { content: '', base_revision: 0 }, false);

    expect(html).toContain('<strong>os PRs</strong>');
    expect(html).not.toContain('<textarea');
    expect(html).not.toContain('<button');
    expect(render('', { content: '', base_revision: 0 }, false)).toContain('Este Agent não tem instruções.');
});
