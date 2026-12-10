import { useI18n } from '@/lib/i18n';

export default function PairingNotice() {
    const { t } = useI18n();

    return <p className="rounded-lg border border-line bg-canvas p-3 text-sm text-muted">{t('pairing.notice')}</p>;
}
