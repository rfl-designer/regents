import { useI18n } from '@/lib/i18n';
import { instructionsBytes } from '@/lib/instructions';

type Props = {
    id: string;
    label: string;
    labelHidden?: boolean;
    value: string;
    limit: number;
    error?: string;
    onChange: (text: string) => void;
};

/** The text of the `AgentInstructions`, with its size against the limit and the warning that every `Member` reads it. */
export default function InstructionsField({ id, label, labelHidden, value, limit, error, onChange }: Props) {
    const { t, number } = useI18n();
    const bytes = instructionsBytes(value);
    const over = bytes > limit;

    return (
        <div className="flex flex-col gap-1">
            <label htmlFor={id} className={labelHidden ? 'sr-only' : 'text-sm font-medium'}>
                {label}
            </label>
            <p id={`${id}-secrets`} className="text-sm text-muted">
                {t('instructions.secrets')}
            </p>
            <textarea
                id={id}
                value={value}
                onChange={(event) => onChange(event.target.value)}
                placeholder={t('instructions.placeholder')}
                aria-invalid={over || error ? true : undefined}
                aria-describedby={`${id}-secrets ${id}-bytes`}
                rows={10}
                // `rows` sizes the browsers without `field-sizing`.
                className="field-sizing-content max-h-[45dvh] min-h-40 w-full min-w-0 rounded-lg border border-line bg-canvas px-3 py-2 font-mono text-sm text-ink outline-none focus:border-accent focus:ring-2 focus:ring-accent/30 aria-invalid:border-danger aria-invalid:focus:border-danger aria-invalid:focus:ring-danger/30"
            />
            <p id={`${id}-bytes`} className={`text-sm ${over ? 'text-danger' : 'text-muted'}`}>
                {t('instructions.bytes', { bytes: number(bytes), limit: number(limit) })}
                {over && `. ${t('instructions.too_long')}`}
            </p>
            {error && <p className="text-sm text-danger">{error}</p>}
        </div>
    );
}
