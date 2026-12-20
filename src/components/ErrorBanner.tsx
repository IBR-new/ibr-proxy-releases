import { AlertCircle, Check, X } from "lucide-react";
import { useAppStore } from "../store/useAppStore";

export function ErrorBanner() {
  const errorBanner = useAppStore((s) => s.errorBanner);
  const infoBanner = useAppStore((s) => s.infoBanner);
  const clearBanners = useAppStore((s) => s.clearBanners);

  if (!errorBanner && !infoBanner) return null;

  if (errorBanner) {
    const [summary, ...details] = errorBanner.split("\n");
    return (
      <div className="mt-3 p-3 rounded-2xl bg-[#E80F52]/[0.09] border border-[#E80F52]/35 flex items-start gap-2.5 text-xs text-[#F2F1EE]">
        <AlertCircle className="w-4 h-4 shrink-0 mt-0.5 text-[#E80F52]" />
        <div className="flex-1 min-w-0 leading-relaxed break-words">
          <p role="alert">{summary}</p>
          {details.length > 0 && (
            <details className="mt-2">
              <summary className="cursor-pointer">Подробности ошибки</summary>
              <pre className="mt-2 max-h-44 overflow-auto whitespace-pre-wrap break-all text-[11px] select-text">{details.join("\n")}</pre>
            </details>
          )}
        </div>
        <button
          type="button"
          onClick={clearBanners}
          className="p-0.5 rounded-lg text-[var(--mute)] hover:text-[#F2F1EE] hover:bg-white/[0.06] cursor-pointer"
        >
          <X className="w-3.5 h-3.5" />
        </button>
      </div>
    );
  }

  return (
    <div className="mt-3 p-3 rounded-2xl bg-white/[0.04] border border-white/[0.11] flex items-start gap-2.5 text-xs text-[#F2F1EE]">
      <Check className="w-4 h-4 shrink-0 mt-0.5 text-[#22C55E]" />
      <p className="flex-1 leading-relaxed text-[#F2F1EE]/90">{infoBanner}</p>
      <button
        type="button"
        onClick={clearBanners}
        className="p-0.5 rounded-lg text-[var(--mute)] hover:text-[#F2F1EE] hover:bg-white/[0.06] cursor-pointer"
      >
        <X className="w-3.5 h-3.5" />
      </button>
    </div>
  );
}
