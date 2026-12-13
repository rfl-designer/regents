import { renderToStaticMarkup } from 'react-dom/server';
import { expect, test } from 'vite-plus/test';

import AgentAvatar from '@/components/AgentAvatar';

const MARK = 'M19.0 6.8C23.2';

test('the maestro shape draws the mark of Regents in place of the visor and eyes', () => {
    const html = renderToStaticMarkup(
        <AgentAvatar kit={{ shape: 'maestro', color: 'pink', eyes: 'grain' }} size={32} ring="idle" agentId={1} />,
    );

    expect(html).toContain(MARK);
    expect(html).not.toContain('avatar-blink');
});

test('another shape draws the kit, without the mark', () => {
    const html = renderToStaticMarkup(
        <AgentAvatar kit={{ shape: 'square', color: 'pink', eyes: 'grain' }} size={32} ring="idle" agentId={1} />,
    );

    expect(html).not.toContain(MARK);
    expect(html).toContain('avatar-blink');
});

test('the maestro keeps the ring of its state', () => {
    const html = renderToStaticMarkup(
        <AgentAvatar kit={{ shape: 'maestro', color: 'pink', eyes: 'grain' }} size={32} ring="approval" agentId={1} />,
    );

    expect(html).toContain('var(--warn-fg)');
});
