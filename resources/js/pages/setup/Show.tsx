import { Form, Head, usePage } from '@inertiajs/react';

import AuthLayout from '@/layouts/AuthLayout';

const input =
    'min-h-11 w-full rounded-lg border border-line bg-canvas px-3 text-base text-ink outline-none focus:border-accent focus:ring-2 focus:ring-accent/30';

function Field({
    label,
    error,
    hint,
    ...props
}: React.ComponentProps<'input'> & { label: string; error?: string; hint?: string }) {
    return (
        <label className="flex flex-col gap-1.5 text-sm font-medium">
            {label}
            <input required aria-invalid={error ? true : undefined} className={input} {...props} />
            {error ? (
                <span role="alert" className="font-normal text-danger">
                    {error}
                </span>
            ) : (
                hint && <span className="font-normal text-muted">{hint}</span>
            )}
        </label>
    );
}

export default function Show() {
    const { url } = usePage();

    return (
        <AuthLayout>
            <Head title="Configurar a instância" />
            <h1 className="font-display text-xl font-semibold">Configure esta instância</h1>
            <p className="mt-2 mb-6 text-sm text-muted">
                Este link de uso único cria o primeiro Owner e o primeiro Workspace da instância. Ele vale por 24 h.
            </p>
            <Form action={url} method="post" resetOnError={['password']} className="flex flex-col gap-4">
                {({ errors, processing }) => (
                    <>
                        <Field
                            label="Seu nome"
                            name="name"
                            autoComplete="name"
                            maxLength={80}
                            autoFocus
                            error={errors.name}
                        />
                        <Field
                            label="E-mail (é o seu login)"
                            name="email"
                            type="email"
                            autoComplete="email"
                            error={errors.email}
                        />
                        <Field
                            label="Senha"
                            name="password"
                            type="password"
                            autoComplete="new-password"
                            minLength={8}
                            maxLength={128}
                            hint="Ao menos 8 caracteres."
                            error={errors.password}
                        />
                        <Field
                            label="Nome do Workspace"
                            name="workspace_name"
                            maxLength={80}
                            hint="Você será o Owner dele."
                            error={errors.workspace_name}
                        />
                        <button
                            type="submit"
                            disabled={processing}
                            className="min-h-11 rounded-lg bg-accent px-4 font-medium text-on-accent disabled:opacity-60"
                        >
                            Criar conta e Workspace
                        </button>
                    </>
                )}
            </Form>
        </AuthLayout>
    );
}
