import { expect, test } from 'vite-plus/test';

import { resetsWhen } from '@/lib/budgets';

test('a daily window says only the hour it turns, a longer one also says the day', () => {
    const iso = '2026-12-14T03:00:00Z';

    expect(resetsWhen('daily', iso, 'America/Sao_Paulo', 'pt-BR')).toBe('às 00:00');
    expect(resetsWhen('daily', iso, 'America/Sao_Paulo', 'en')).toBe('at 00:00');
    expect(resetsWhen('weekly', iso, 'America/Sao_Paulo', 'pt-BR')).toBe('em 14/12 às 00:00');
    expect(resetsWhen('monthly', iso, 'America/Sao_Paulo', 'en')).toBe('on Dec 14 at 00:00');
});
