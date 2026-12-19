import { Check, Copy, FileText, Loader2, RefreshCw, ShieldCheck, X } from "lucide-react";
import { useState } from "react";
import { useAppStore } from "../store/useAppStore";

function ToggleRow({
  title,
  description,
  checked,
  onChange,
}: {
  title: string;
  description: string;
  checked: boolean;
  onChange: (next: boolean) => void;
}) {
  return (
    <button
      type="button"
      onClick={() => onChange(!checked)}
      className="w-full flex items-center justify-between gap-3 text-left py-1 cursor-pointer group"
    >
      <div className="min-w-0">
        <div className="text-xs font-semibold text-[#F2F1EE]">{title}</div>
        <div className="text-[11px] text-[var(--mute)] leading-snug mt-0.5">{description}</div>
      </div>
      <span
        className={`relative inline-flex w-10 h-5.5 rounded-full shrink-0 transition-colors border ${
          checked
            ? "bg-[#E80F52] border-[#E80F52]"
            : "bg-white/[0.06] border-white/[0.12] group-hover:border-white/[0.22]"
        }`}
      >
        <span
          className={`inline-block w-4 h-4 rounded-full bg-[#F2F1EE] mt-0.5 transition-transform ${
            checked ? "translate-x-5" : "translate-x-0.5"
          }`}
        />
      </span>
    </button>
  );
}

export function SettingsDrawer() {
  const isOpen = useAppStore((s) => s.isSettingsOpen);
  const appVersion = useAppStore((s) => s.appVersion);
  const settings = useAppStore((s) => s.config.settings);
  const tunnelStatus = useAppStore((s) => s.tunnelStatus);
  const singboxReady = useAppStore((s) => s.singboxReady);
  const isInstallingService = useAppStore((s) => s.isInstallingService);
  const updateInfo = useAppStore((s) => s.updateInfo);

  const setSettingsOpen = useAppStore((s) => s.setSettingsOpen);
  const updateSettings = useAppStore((s) => s.updateSettings);
  const installBackgroundService = useAppStore((s) => s.installBackgroundService);
  const fetchDiagnosticLogs = useAppStore((s) => s.fetchDiagnosticLogs);
  const checkUpdates = useAppStore((s) => s.checkUpdates);

  const [logs, setLogs] = useState<string[] | null>(null);
  const [loadingLogs, setLoadingLogs] = useState(false);
  const [copied, setCopied] = useState(false);
  const checkingUpdate = useAppStore((s) => s.checkingUpdate);
  const updateResult = useAppStore((s) => s.updateResult);

  if (!isOpen) return null;

  const serviceActive = tunnelStatus.state !== "service_missing";

  const handleLoadLogs = async () => {
    setLoadingLogs(true);
    try {
      const lines = await fetchDiagnosticLogs();
      setLogs(lines);
    } finally {
      setLoadingLogs(false);
    }
  };

  const handleCopyLogs = async () => {
    setLoadingLogs(true);
    try {
      const lines = logs ?? (await fetchDiagnosticLogs());
      setLogs(lines);
      await navigator.clipboard.writeText(lines.join("\n"));
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
    } finally {
      setLoadingLogs(false);
    }
  };

  return (
    <div className="fixed inset-0 z-30 bg-black/70 backdrop-blur-md flex items-end sm:items-center justify-center p-3">
      <div className="w-full max-w-md max-h-[90vh] flex flex-col rounded-[22px] bg-[#0E1016]/95 border border-white/[0.11] shadow-[0_28px_64px_rgba(0,0,0,0.65),inset_0_1px_0_rgba(255,255,255,0.08)] overflow-hidden text-xs text-[#F2F1EE]">
        <div className="flex items-center justify-between px-4 py-3.5 border-b border-white/[0.08] shrink-0">
          <div>
            <div className="text-[10px] font-bold tracking-[2.4px] uppercase text-[#E80F52]">
              Параметры
            </div>
            <h2 className="text-[16px] font-light tracking-[-0.3px] mt-0.5">
              Настройки и <strong className="font-bold">диагностика</strong>
            </h2>
          </div>
          <button
            type="button"
            onClick={() => setSettingsOpen(false)}
            className="btn-glass p-1.5 rounded-xl text-[var(--mute)] hover:text-[#F2F1EE] cursor-pointer"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="overflow-y-auto p-4 space-y-4">
          {/* Behavior toggles */}
          <div className="space-y-3">
            <ToggleRow
              title="Запускать вместе с ОС"
              description="Тихий старт IBR Proxy при входе в систему"
              checked={settings.autostart}
              onChange={(v) => updateSettings({ autostart: v })}
            />
            <ToggleRow
              title="Сворачивать в трей при запуске"
              description="Не открывать главное окно сразу при старте"
              checked={settings.start_minimized}
              onChange={(v) => updateSettings({ start_minimized: v })}
            />
            <ToggleRow
              title="Автовключение системного прокси"
              description="Поднимать системный прокси сразу после запуска"
              checked={settings.auto_connect}
              onChange={(v) => updateSettings({ auto_connect: v })}
            />
            <ToggleRow
              title="Строгий Kill-Switch"
              description="При обрыве прокси блокировать утечку реального IP"
              checked={settings.kill_switch}
              onChange={(v) => updateSettings({ kill_switch: v })}
            />
            <ToggleRow
              title="Проверять обновления при запуске"
              description="Показывать уведомление о новой версии IBR Proxy"
              checked={settings.check_updates}
              onChange={(v) => updateSettings({ check_updates: v })}
            />
          </div>

          {/* Service & Diagnostics */}
          <div className="pt-3.5 border-t border-white/[0.08] space-y-2.5">
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-1.5 font-semibold text-[#F2F1EE]">
                <ShieldCheck className="w-4 h-4 text-[#E80F52]" />
                <span>Фоновая служба (Системный прокси)</span>
              </div>
              <span
                className={`text-[11px] font-semibold ${
                  serviceActive ? "text-[#22C55E]" : "text-[var(--faint)]"
                }`}
              >
                {serviceActive ? "Активна" : "Не настроена"}
              </span>
            </div>

            <div className="flex items-center justify-between text-[11px] text-[var(--mute)]">
              <span>Ядро sing-box</span>
              <span className={singboxReady ? "text-[#22C55E] font-semibold" : "text-[#E80F52]"}>
                {singboxReady ? "Готово" : "Не найдено"}
              </span>
            </div>

            <div className="flex flex-wrap gap-2 pt-1">
              <button
                type="button"
                disabled={isInstallingService}
                onClick={installBackgroundService}
                className="btn-glass inline-flex items-center gap-1.5 px-3 py-1.5 rounded-xl text-[11px] font-semibold cursor-pointer disabled:opacity-50"
              >
                {isInstallingService && <Loader2 className="w-3 h-3 animate-spin" />}
                <span>{serviceActive ? "Переустановить службу" : "Установить службу"}</span>
              </button>

              <button
                type="button"
                disabled={loadingLogs}
                onClick={handleCopyLogs}
                className="btn-glass inline-flex items-center gap-1.5 px-3 py-1.5 rounded-xl text-[11px] font-semibold cursor-pointer disabled:opacity-50"
              >
                {copied ? (
                  <Check className="w-3.5 h-3.5 text-[#22C55E]" />
                ) : (
                  <Copy className="w-3.5 h-3.5 text-[#E80F52]" />
                )}
                <span>{copied ? "Лог скопирован" : "Скопировать лог"}</span>
              </button>

              <button
                type="button"
                disabled={loadingLogs}
                onClick={handleLoadLogs}
                className="btn-glass inline-flex items-center gap-1 px-2.5 py-1.5 rounded-xl text-[11px] text-[var(--mute)] hover:text-[#F2F1EE] cursor-pointer"
              >
                <FileText className="w-3.5 h-3.5" />
                <span>{logs ? "Обновить" : "Показать"}</span>
              </button>
            </div>

            {logs && (
              <pre className="mt-2 max-h-36 overflow-auto rounded-xl bg-black/55 border border-white/[0.08] text-[#F2F1EE]/85 p-2.5 text-[10px] font-mono-ibr leading-relaxed whitespace-pre-wrap break-all">
                {logs.join("\n")}
              </pre>
            )}
          </div>

          {/* Version & Updates */}
          <div className="pt-3 border-t border-white/[0.08] flex items-center justify-between text-[11px] text-[var(--faint)]">
            <div className="flex items-center gap-2">
              <span className="font-tektur text-[#F2F1EE]/80">IBR-PROXY v{appVersion}</span>
              {updateInfo && (
                <a
                  href={updateInfo.release_url}
                  target="_blank"
                  rel="noreferrer"
                  className="text-[#E80F52] font-semibold hover:underline"
                >
                  v{updateInfo.latest_version} →
                </a>
              )}
            </div>
            <button
              type="button"
              onClick={checkUpdates}
              disabled={checkingUpdate}
              className="inline-flex items-center gap-1 hover:text-[#F2F1EE] transition-colors cursor-pointer"
            >
              <RefreshCw className={`w-3 h-3 ${checkingUpdate ? "animate-spin" : ""}`} />
              <span>{checkingUpdate ? "Проверяем…" : "Проверить"}</span>
            </button>
          </div>
          <p className="text-[11px] leading-relaxed text-[#F2F1EE]/75" aria-live="polite">
            {checkingUpdate ? "Получаем данные GitHub…" : updateResult ?? "Проверок обновлений ещё не было"}
          </p>
        </div>
      </div>
    </div>
  );
}
