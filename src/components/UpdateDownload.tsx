import { RefreshCw } from "lucide-react";
import { useAppStore } from "../store/useAppStore";

function phase(value: number) {
  if (value === 0) return "Подключаемся…";
  if (value < 100) return `Загрузка ${value}%`;
  if (value === 100) return "Проверяем подпись…";
  if (value === 101) return "Останавливаем прокси…";
  if (value === 102) return "Устанавливаем…";
  return "Перезапускаем…";
}

export function UpdateDownload() {
  const info = useAppStore(s => s.updateInfo);
  const percent = useAppStore(s => s.downloadPercent);
  const message = useAppStore(s => s.downloadMessage);
  const install = useAppStore(s => s.installUpdate);
  const busy = useAppStore(s => s.checkingUpdate || s.isTogglingTunnel || !!s.launchingAppId);
  if (!info) return null;
  return (
    <div className="mt-3 p-3 rounded-2xl border border-[#E80F52]/30 bg-[#E80F52]/[0.08] text-xs text-[#F2F1EE]" aria-live="polite">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <strong>IBR Proxy v{info.latest_version}</strong>
        {percent === null ? (
          <button disabled={busy} onClick={install} className="btn-crimson rounded-xl px-3 py-2 inline-flex items-center gap-2 cursor-pointer disabled:opacity-60">
            <RefreshCw size={14} />{message ? "Повторить установку" : "Обновить и перезапустить"}
          </button>
        ) : <span>{phase(percent)}</span>}
      </div>
      {percent !== null && <progress aria-label="Обновление приложения" className="mt-2 w-full accent-[#E80F52]" max={100} value={percent > 0 && percent <= 100 ? percent : undefined} />}
      {message ? <p role="alert" className="mt-2 break-words leading-relaxed">{message}</p> :
        <p className="mt-2 leading-relaxed text-white/75">Перед установкой прокси отключится. Закройте программы, которым важно оставаться за прокси. Система может запросить права администратора.</p>}
    </div>
  );
}
