import { HelpCircle, Settings } from "lucide-react";
import { useAppStore } from "../store/useAppStore";
import { TunnelState } from "../types/ipc";

function statusMeta(
  state: TunnelState,
  gatewayActive: boolean,
  count: number
): { label: string; dotClass: string } {
  switch (state) {
    case "active":
      return { label: count ? `Прокси для программ · ${count}` : "Системный активен", dotClass: "bg-[#E80F52] shadow-[0_0_10px_rgba(232,15,82,0.85)]" };
    case "connecting":
      return { label: "Подключение...", dotClass: "bg-[#F2F1EE] animate-pulse" };
    case "degraded":
      return { label: "Kill-Switch", dotClass: "bg-[#E80F52] animate-pulse" };
    case "error":
      return { label: "Ошибка", dotClass: "bg-[#E80F52]" };
    case "stopping":
      return { label: "Остановка...", dotClass: "bg-white/40" };
    default:
      if (gatewayActive) {
        return { label: "Локальный шлюз", dotClass: "bg-[#22C55E]" };
      }
      return { label: "Готов", dotClass: "bg-white/25" };
  }
}

export function Header() {
  const tunnelState = useAppStore((s) => s.tunnelStatus.state);
  const gatewayActive = useAppStore((s) => s.gatewayStatus.active);
  const setGuideOpen = useAppStore((s) => s.setGuideOpen);
  const setSettingsOpen = useAppStore((s) => s.setSettingsOpen);

  const count = useAppStore(s => s.tunnelStatus.active_apps_count);
  const meta = statusMeta(tunnelState, gatewayActive, count);

  return (
    <header className="sticky top-0 z-20 flex items-center justify-between px-4 py-3 bg-[#0A0B0F]/75 backdrop-blur-xl border-b border-white/[0.08]">
      <div className="flex flex-col">
        <div className="font-tektur font-semibold text-[18px] tracking-[0.6px] leading-none text-[#F2F1EE]">
          IBR<span className="text-[#E80F52]">-</span>PROXY
        </div>
        <div className="mt-1.5 flex items-center gap-1.5 text-[10px] tracking-[1.4px] uppercase text-[var(--faint)] font-semibold">
          <span className={`inline-block w-1.5 h-1.5 rounded-full ${meta.dotClass}`} />
          <span>{meta.label}</span>
        </div>
      </div>

      <div className="flex items-center gap-1.5">
        <button
          type="button"
          onClick={() => setGuideOpen(true)}
          title="Где взять рабочий прокси"
          className="btn-glass inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-xl text-[11px] font-semibold text-[var(--mute)] hover:text-[#F2F1EE] cursor-pointer"
        >
          <HelpCircle className="w-3.5 h-3.5" />
          <span>Гайд</span>
        </button>
        <button
          type="button"
          onClick={() => setSettingsOpen(true)}
          title="Настройки"
          className="btn-glass p-2 rounded-xl text-[var(--mute)] hover:text-[#F2F1EE] cursor-pointer"
        >
          <Settings className="w-3.5 h-3.5" />
        </button>
      </div>
    </header>
  );
}
