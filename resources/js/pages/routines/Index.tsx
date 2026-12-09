import { Link, usePage } from '@inertiajs/react';
import type { ReactNode } from 'react';

import ShellLayout from '@/layouts/ShellLayout';
import type { RoutineAgentOption, RoutineDestinationOption, RoutineItem } from '@/types/routines';
import type { Shell } from '@/types/shell';

type Props = {
    timezone: string;
    routines: RoutineItem[];
    agents: RoutineAgentOption[];
    destinations: RoutineDestinationOption[];
};

export default function Index({ routines }: Props) {
    const { shell } = usePage<{ shell: Shell }>().props;

    return (
        <ul>
            {routines.map((routine) => (
                <li key={routine.id}>
                    <Link href={`/workspaces/${shell.workspace.id}/routines/${routine.id}`}>{routine.name}</Link>
                </li>
            ))}
        </ul>
    );
}

Index.layout = (page: ReactNode) => <ShellLayout>{page}</ShellLayout>;
