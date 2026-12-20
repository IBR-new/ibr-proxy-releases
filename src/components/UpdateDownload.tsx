import { ArrowDownToLine } from "lucide-react";
import { useAppStore } from "../store/useAppStore";

export function UpdateDownload() {
  const info = useAppStore(s => s.updateInfo);
  const percent = useAppStore(s => s.downloadPercent);
  const message = useAppStore(s => s.downloadMessage);
  const download = useAppStore(s => s.downloadUpdate);
  const checking = useAppStore(s => s.checkingUpdate);
  if (!info) return null;
  return (
    <div className="mt-3 p-3 rounded-2xl border border-[#E80F52]/30 bg-[#E80F52]/[0.08] text-xs text-[#F2F1EE]" aria-live="polite">
      <div className="flex items-center justify-between gap-2">
        <strong>IBR Proxy v{info.latest_version}</strong>
        {percent === null ? (
          <button disabled={checking} onClick={download} className="btn-crimson rounded-xl px-3 py-2 inline-flex items-center gap-2 cursor-pointer">
            <ArrowDownToLine size={14} />{message ? "Скачать ещё раз" : "Скачать"}
          </button>
        ) : <span>{percent === 0 ? "Подключаемся…" : percent === 100 ? "Проверяем файл…" : `Скачано ${percent}%`}</span>}
      </div>
      {percent !== null && <progress aria-label="Загрузка обновления" className="mt-2 w-full accent-[#E80F52]" max={100} value={percent || undefined} />}
      {message && <p className="mt-2 break-all leading-relaxed">{message}</p>}
    </div>
  );
}
