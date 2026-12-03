import { Head } from '@inertiajs/react';

import AuthLayout from '@/layouts/AuthLayout';

export default function Unavailable({ message }: { message: string }) {
    return (
        <AuthLayout>
            <Head title="Convite indisponível" />
            <h1 className="mb-3 font-display text-xl font-semibold">Convite indisponível</h1>
            <p role="alert" className="text-sm text-muted">
                {message} Peça um novo link a um Owner ou Admin do Workspace.
            </p>
        </AuthLayout>
    );
}
