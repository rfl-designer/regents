import { Head, Link, usePage } from '@inertiajs/react';

interface Props {
    error: {
        status: number;
        message: string;
    };
}

const MESSAGES: Record<number, string> = {
    403: 'Você não tem acesso a esta página.',
    404: 'Esta página não existe mais, ou você não tem acesso a ela.',
    419: 'A sessão expirou. Recarregue a página e tente de novo.',
    429: 'Muitas tentativas. Espere um minuto e tente de novo.',
    500: 'Algo deu errado do nosso lado. Tente de novo em instantes.',
    503: 'O Regents está em manutenção. Tente de novo em instantes.',
};

export default function Error({ error }: Props) {
    const { url } = usePage();
    const wiki = /^\/workspaces\/\d+\/wiki/.exec(url)?.[0];

    return (
        <>
            <Head title={MESSAGES[error.status] ? `Erro ${error.status}` : error.message} />
            <div className="flex min-h-dvh items-center justify-center bg-canvas px-6 text-ink">
                <main className="flex max-w-md flex-col items-start gap-3">
                    <p className="font-mono text-sm text-muted">{error.status}</p>
                    <h1 className="font-display text-xl font-semibold">{MESSAGES[error.status] ?? error.message}</h1>
                    <Link
                        href={wiki ?? '/'}
                        className="flex min-h-11 items-center rounded-lg border border-line px-4 text-sm font-medium hover:bg-panel"
                    >
                        {wiki ? 'Voltar à Wiki' : 'Voltar ao início'}
                    </Link>
                </main>
            </div>
        </>
    );
}
