import { Head, usePage } from '@inertiajs/react';
import { type ReactNode, useState } from 'react';

import AuditTab from '@/components/AuditTab';
import RunsTab from '@/components/RunsTab';
import TabBar from '@/components/TabBar';
import ShellLayout, { BackToList } from '@/layouts/ShellLayout';
import { type Key, useI18n } from '@/lib/i18n';
import type { DeviceState } from '@/types/devices';
import type { Shell } from '@/types/shell';

type Props = { device: { id: number; name: string; state: DeviceState } };

const STATES: Record<DeviceState, Key> = {
    online: 'agent.device_online',
    offline: 'agent.device_offline',
    revoked: 'agent.device_revoked',
};

/** The page of a `Device` of its owner: its `Run`s and its `AuditEvent`s, in tabs. */
export default function Show({ device }: Props) {
    const { t } = useI18n();
    const { shell } = usePage<{ shell: Shell }>().props;
    const [tab, setTab] = useState<'runs' | 'audit'>('runs');

    return (
        <>
            <Head title={device.name} />
            <header className="flex min-h-14 items-center gap-2 border-b border-line px-2 min-[821px]:px-4">
                <BackToList className="flex min-h-11 items-center rounded-lg px-3 text-sm text-muted hover:text-ink min-[821px]:hidden" />
                <h1 className="truncate font-display text-lg font-semibold">{device.name}</h1>
            </header>
            <div className="flex flex-col gap-6 overflow-y-auto p-4">
                <p className="text-sm text-muted">
                    <span className="font-medium text-ink">{t(STATES[device.state])}</span>
                </p>
                <TabBar
                    label={t('device.tabs_label')}
                    value={tab}
                    onChange={setTab}
                    tabs={[
                        { id: 'runs', label: t('device.tab_runs') },
                        { id: 'audit', label: t('device.tab_audit') },
                    ]}
                />
                {tab === 'runs' && (
                    <RunsTab
                        url={`/workspaces/${shell.workspace.id}/devices/${device.id}/runs`}
                        timeZone={shell.workspace.timezone}
                        showAgent
                    />
                )}
                {tab === 'audit' && (
                    <AuditTab
                        url={`/workspaces/${shell.workspace.id}/devices/${device.id}/audit-events`}
                        timeZone={shell.workspace.timezone}
                    />
                )}
            </div>
        </>
    );
}

Show.layout = (page: ReactNode) => <ShellLayout>{page}</ShellLayout>;
