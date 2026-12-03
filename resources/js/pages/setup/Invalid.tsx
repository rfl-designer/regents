import { Head } from '@inertiajs/react';

import AuthLayout from '@/layouts/AuthLayout';

export default function Invalid() {
    return (
        <AuthLayout>
            <Head title="Link de setup inválido" />
            <h1 className="mb-3 font-display text-xl font-semibold">Link de setup inválido</h1>
            <p role="alert" className="text-sm text-muted">
                Link de setup inválido ou já usado. Gere outro link no host.
            </p>
        </AuthLayout>
    );
}
