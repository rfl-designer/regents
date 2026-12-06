export default function PairingNotice() {
    return (
        <p className="rounded-lg border border-line bg-canvas p-3 text-sm text-muted">
            Parear dá ao Regents a execução de comandos como você nesta máquina. O DeviceRoot limita a pasta inicial,
            mas não é sandbox: a CLI pode rodar comandos fora dela.
        </p>
    );
}
