import type { ReactNode } from 'react';

import ShellLayout from '@/layouts/ShellLayout';
import type { Paginated, RoutineDetail, RoutineFiring } from '@/types/routines';

type Props = {
    timezone: string;
    routine: RoutineDetail;
    firings: Paginated<RoutineFiring>;
    can_edit: boolean;
    can_run_now: boolean;
    /** Why "Run now" is off, for whoever can edit. */
    run_now_reason: string | null;
};

export default function Show({ routine }: Props) {
    return <h1>{routine.name}</h1>;
}

Show.layout = (page: ReactNode) => <ShellLayout>{page}</ShellLayout>;
