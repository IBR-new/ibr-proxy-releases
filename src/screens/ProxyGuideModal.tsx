import { X } from "lucide-react";
import { PROXY_GUIDE_CONTENT } from "../content/proxy-guide";
import { useAppStore } from "../store/useAppStore";

export function ProxyGuideModal() {
  const isOpen = useAppStore((s) => s.isGuideOpen);
  const setGuideOpen = useAppStore((s) => s.setGuideOpen);
  const openAddDrawer = useAppStore((s) => s.openAddDrawer);

  if (!isOpen) return null;

  return (
    <div className="fixed inset-0 z-30 bg-black/70 backdrop-blur-md flex items-end sm:items-center justify-center p-3">
      <div className="w-full max-w-md max-h-[90vh] flex flex-col rounded-[22px] bg-[#0E1016]/95 border border-white/[0.11] shadow-[0_28px_64px_rgba(0,0,0,0.65),inset_0_1px_0_rgba(255,255,255,0.08)] overflow-hidden text-xs text-[#F2F1EE]">
        <div className="flex items-center justify-between px-4 py-3.5 border-b border-white/[0.08] shrink-0">
          <div>
            <div className="text-[10px] font-bold tracking-[2.4px] uppercase text-[#E80F52]">
              Справочник
            </div>
            <h2 className="text-[16px] font-light tracking-[-0.3px] mt-0.5">
              Где взять <strong className="font-bold">рабочий прокси</strong>
            </h2>
          </div>
          <button
            type="button"
            onClick={() => setGuideOpen(false)}
            className="btn-glass p-1.5 rounded-xl text-[var(--mute)] hover:text-[#F2F1EE] cursor-pointer"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="overflow-y-auto p-4 space-y-5 leading-relaxed">
          {/* Mandatory Non-Affiliation Callout (.box from Dark Glass theme.py) */}
          <div className="p-3.5 rounded-2xl border border-[#E80F52]/30 bg-[#E80F52]/[0.06] space-y-1">
            <div className="text-[10.5px] font-extrabold tracking-[2px] uppercase text-[#E80F52]">
              {PROXY_GUIDE_CONTENT.disclaimerTitle}
            </div>
            <p className="text-[11.5px] text-[#F2F1EE]/80">{PROXY_GUIDE_CONTENT.disclaimerBody}</p>
          </div>

          {/* 01 Checklist */}
          <div className="space-y-2">
            <div className="flex items-center gap-2">
              <span className="font-tektur text-xs font-semibold tracking-[2px] text-[#E80F52]">
                01
              </span>
              <h3 className="text-[11px] font-bold tracking-[2.2px] uppercase text-[var(--mute)]">
                Какой прокси подойдёт
              </h3>
            </div>
            <div className="space-y-2">
              {PROXY_GUIDE_CONTENT.checklist.map((item, idx) => (
                <div
                  key={idx}
                  className="p-3 rounded-2xl bg-white/[0.03] border border-white/[0.08] space-y-0.5"
                >
                  <div className="font-semibold text-[#F2F1EE]">{item.title}</div>
                  <p className="text-[11px] text-[var(--mute)]">{item.body}</p>
                </div>
              ))}
            </div>
          </div>

          {/* 02 Markets */}
          <div className="space-y-2">
            <div className="flex items-center gap-2">
              <span className="font-tektur text-xs font-semibold tracking-[2px] text-[#E80F52]">
                02
              </span>
              <h3 className="text-[11px] font-bold tracking-[2.2px] uppercase text-[var(--mute)]">
                Как найти магазин
              </h3>
            </div>
            <ul className="space-y-1.5 text-[11.5px] text-[var(--mute)]">
              {PROXY_GUIDE_CONTENT.searchTips.map((tip, idx) => (
                <li key={idx} className="flex items-start gap-2">
                  <span className="w-1.5 h-1.5 rounded-full bg-[#E80F52] mt-1.5 shrink-0 shadow-[0_0_8px_rgba(232,15,82,0.7)]" />
                  <span>{tip}</span>
                </li>
              ))}
            </ul>

            <div className="mt-2.5 rounded-2xl border border-white/[0.08] bg-white/[0.03] p-3 space-y-2">
              <div className="flex items-center justify-between gap-2">
                <span className="font-semibold text-[11px] text-[#F2F1EE]">
                  Примеры площадок на рынке
                </span>
                <span className="font-tektur text-[9px] tracking-[1px] uppercase px-1.5 py-0.5 rounded border border-white/[0.1] text-[var(--faint)]">
                  справочно
                </span>
              </div>
              <div className="space-y-1.5">
                {PROXY_GUIDE_CONTENT.referenceMarkets.map((m) => (
                  <div key={m.name} className="text-[11px]">
                    <span className="font-semibold text-[#F2F1EE]">{m.name}</span>
                    <span className="text-[var(--mute)]"> - {m.note}</span>
                  </div>
                ))}
              </div>
            </div>
          </div>

          {/* 03 Formats */}
          <div className="space-y-2">
            <div className="flex items-center gap-2">
              <span className="font-tektur text-xs font-semibold tracking-[2px] text-[#E80F52]">
                03
              </span>
              <h3 className="text-[11px] font-bold tracking-[2.2px] uppercase text-[var(--mute)]">
                Форматы строки
              </h3>
            </div>
            <div className="space-y-2">
              {PROXY_GUIDE_CONTENT.examples.map((ex, idx) => (
                <div
                  key={idx}
                  className="p-3 rounded-2xl bg-black/35 border border-white/[0.08] space-y-1"
                >
                  <div className="text-[11px] font-semibold text-[#F2F1EE]/85">{ex.label}</div>
                  <div className="font-mono-ibr text-[11px] text-[#E80F52] break-all">
                    {ex.sample}
                  </div>
                  <div className="text-[10.5px] text-[var(--faint)]">{ex.note}</div>
                </div>
              ))}
            </div>
          </div>
        </div>

        <div className="px-4 py-3 border-t border-white/[0.08] flex items-center justify-end gap-2 shrink-0 bg-[#0A0B0F]/80">
          <button
            type="button"
            onClick={() => setGuideOpen(false)}
            className="btn-glass px-3.5 py-2 rounded-xl text-xs font-semibold text-[var(--mute)] hover:text-[#F2F1EE] cursor-pointer"
          >
            Закрыть
          </button>
          <button
            type="button"
            onClick={() => {
              setGuideOpen(false);
              openAddDrawer(null);
            }}
            className="btn-crimson px-4 py-2 rounded-xl text-xs font-bold cursor-pointer"
          >
            Вставить мой прокси
          </button>
        </div>
      </div>
    </div>
  );
}
