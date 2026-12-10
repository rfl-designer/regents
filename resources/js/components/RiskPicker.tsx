import { type Key, useI18n } from '@/lib/i18n';

export type ToolRisk = 'allowed' | 'approval' | 'blocked';

export const RISKS: ToolRisk[] = ['allowed', 'approval', 'blocked'];

export const RISK_LABEL: Record<ToolRisk, Key> = {
    allowed: 'risk.allowed',
    approval: 'risk.approval',
    blocked: 'risk.blocked',
};

const CHOSEN: Record<ToolRisk, string> = {
    allowed: 'has-checked:bg-accent has-checked:text-on-accent',
    approval: 'has-checked:bg-(--warn-badge-bg) has-checked:text-(--warn-fg)',
    blocked: 'has-checked:bg-danger has-checked:text-panel',
};

type Props = {
    /** Unique in the page: it groups the radios. */
    name: string;
    label: string;
    value: ToolRisk;
    /** The loosest option the viewer may pick. */
    min?: ToolRisk;
    disabled?: boolean;
    onChange: (risk: ToolRisk) => void;
};

/** The three risks of a tool as one segmented control. */
export default function RiskPicker({ name, label, value, min = 'allowed', disabled = false, onChange }: Props) {
    const { t } = useI18n();

    return (
        <fieldset
            disabled={disabled}
            className="flex max-w-full shrink-0 flex-wrap overflow-hidden rounded-lg border border-line"
        >
            <legend className="sr-only">{label}</legend>
            {RISKS.slice(RISKS.indexOf(min)).map((risk) => (
                <label
                    key={risk}
                    className={`flex min-h-11 cursor-pointer items-center px-3 text-xs font-medium whitespace-nowrap text-muted not-last:border-r not-last:border-line hover:text-ink has-disabled:cursor-default has-focus-visible:outline-2 has-focus-visible:-outline-offset-2 has-focus-visible:outline-accent ${CHOSEN[risk]}`}
                >
                    <input
                        type="radio"
                        name={name}
                        checked={value === risk}
                        onChange={() => onChange(risk)}
                        className="sr-only"
                    />
                    {t(RISK_LABEL[risk])}
                </label>
            ))}
        </fieldset>
    );
}
