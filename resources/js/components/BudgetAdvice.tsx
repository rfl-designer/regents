import { Link, usePage } from '@inertiajs/react';

import { useI18n } from '@/lib/i18n';
import type { Shell } from '@/types/shell';

/** "Ajustar o Budget" for who may change it; the others read whom to ask. */
export default function BudgetAdvice({ agentHref, className }: { agentHref: string; className: string }) {
    const { t } = useI18n();
    const { shell } = usePage<{ shell: Shell }>().props;

    return shell.member.role === 'member' ? (
        <span className="text-sm text-muted">{t('run.budget_ask_admin')}</span>
    ) : (
        <Link href={`${agentHref}#budget`} className={className}>
            {t('run.adjust_budget')}
        </Link>
    );
}
