import { Activity, Edit3, Loader2, Plus, Power, Trash2 } from "lucide-react";
import { useAppStore } from "../store/useAppStore";
import { countryFlag, protocolBadge } from "../utils/country";
import { ProxyCheckPanel } from "./ProxyCheckPanel";

export function SystemProxyHero() {
  const config = useAppStore((s) => s.config);
  const tunnelStatus = useAppStore((s) => s.tunnelStatus);
  const isCheckingProxy = useAppStore((s) => s.isCheckingProxy);
  const isInstallingService = useAppStore((s) => s.isInstallingService);
  const isTogglingTunnel = useAppStore((s) => s.isTogglingTunnel);

  const openAddDrawer = useAppStore((s) => s.openAddDrawer);
  const selectActiveProfile = useAppStore((s) => s.selectActiveProfile);
  const deleteProfile = useAppStore((s) => s.deleteProfile);
  const checkActiveProxy = useAppStore((s) => s.checkActiveProxy);
  const toggleTunnel = useAppStore((s) => s.toggleTunnel);
  const setGuideOpen = useAppStore((s) => s.setGuideOpen);

  const activeProfile = config.profiles.find((p) => p.id === config.active_profile_id) ?? null;
  const isActive = !tunnelStatus.active_apps_count && tunnelStatus.state === "active";
  const isDegraded = !tunnelStatus.active_apps_count && tunnelStatus.state === "degraded";
  const launching = useAppStore(s => s.launchingAppId);
  const isBusy =
    isTogglingTunnel ||
    isInstallingService ||
    tunnelStatus.state === "connecting" ||
    tunnelStatus.state === "stopping";

  return (
    <section className="mt-4 space-y-4">
      {/* Compact Proxy Profile Strip */}
      {config.profiles.length === 0 ? (
        <div className="glass-card p-4 space-y-3">
          <div className="flex items-center justify-between">
            <span className="text-[11px] font-bold tracking-[2.4px] uppercase text-[#E80F52]">
              Профиль прокси
            </span>
            <button
              type="button"
              onClick={() => setGuideOpen(true)}
              className="text-[11px] text-[var(--mute)] hover:text-[#F2F1EE] transition-colors cursor-pointer"
            >
              Где взять прокси?
            </button>
          </div>
          <p className="text-xs text-[var(--mute)] leading-relaxed">
            Вставьте купленный прокси одной строкой - поддерживаются SOCKS5, HTTP, VLESS, Shadowsocks и Trojan.
          </p>
          <button
            type="button"
            onClick={() => openAddDrawer(null)}
            className="btn-crimson w-full py-2.5 px-4 rounded-xl text-xs font-bold inline-flex items-center justify-center gap-1.5 cursor-pointer"
          >
            <Plus className="w-4 h-4" />
            <span>Добавить прокси</span>
          </button>
        </div>
      ) : (
        <div className="glass-bar p-3">
          <div className="flex items-center gap-1.5">
            <select
              value={activeProfile?.id ?? ""}
              onChange={(e) => selectActiveProfile(e.target.value)}
              className="glass-input flex-1 min-w-0 rounded-xl px-3 py-2 text-xs font-semibold cursor-pointer"
            >
              {config.profiles.map((p) => {
                const flag = countryFlag(p.last_check?.exit_country_code);
                const ping = p.last_check?.latency_ms ? ` · ${p.last_check.latency_ms} мс` : "";
                return (
                  <option key={p.id} value={p.id}>
                    {flag} {p.name} [{protocolBadge(p.protocol)}]{ping}
                  </option>
                );
              })}
            </select>

            <button
              type="button"
              onClick={() => checkActiveProxy()}
              disabled={isCheckingProxy}
              title="Проверить прокси (пинг и ИИ)"
              className="btn-glass px-2.5 py-2 rounded-xl text-[11px] font-semibold inline-flex items-center gap-1 text-[var(--mute)] hover:text-[#F2F1EE] cursor-pointer disabled:opacity-50"
            >
              <Activity className={`w-3.5 h-3.5 ${isCheckingProxy ? "animate-spin text-[#E80F52]" : ""}`} />
              <span>Тест</span>
            </button>

            <button
              type="button"
              onClick={() => openAddDrawer(null)}
              title="Добавить новый прокси"
              className="btn-glass p-2 rounded-xl text-[var(--mute)] hover:text-[#F2F1EE] cursor-pointer"
            >
              <Plus className="w-3.5 h-3.5" />
            </button>

            {activeProfile && (
              <>
                <button
                  type="button"
                  onClick={() => openAddDrawer(activeProfile.id)}
                  title="Изменить профиль"
                  className="btn-glass p-2 rounded-xl text-[var(--mute)] hover:text-[#F2F1EE] cursor-pointer"
                >
                  <Edit3 className="w-3.5 h-3.5" />
                </button>
                <button
                  type="button"
                  onClick={() => deleteProfile(activeProfile.id)}
                  title="Удалить профиль"
                  className="btn-glass p-2 rounded-xl text-[var(--faint)] hover:text-[#E80F52] hover:border-[#E80F52]/35 cursor-pointer"
                >
                  <Trash2 className="w-3.5 h-3.5" />
                </button>
              </>
            )}
          </div>

          {activeProfile && (
            <div className="mt-2 px-0.5 flex items-center justify-between text-[11px] text-[var(--faint)]">
              <span className="font-mono-ibr truncate">
                {activeProfile.host}:{activeProfile.port}
              </span>
              <span className="font-tektur text-[10px] tracking-[1.5px] uppercase shrink-0 ml-2">
                {protocolBadge(activeProfile.protocol)}
              </span>
            </div>
          )}

          <ProxyCheckPanel />
        </div>
      )}

      {/* Block 01: One Big System Proxy Hero Button */}
      <div className="space-y-2">
        <div className="flex items-center justify-between px-0.5">
          <div className="flex items-center gap-2">
            <span className="font-tektur text-xs font-semibold tracking-[2px] text-[#E80F52]">
              01
            </span>
            <h2 className="text-[11px] font-bold tracking-[2.8px] uppercase text-[var(--mute)]">
              Системный прокси
            </h2>
          </div>
          <span className="font-tektur text-[10px] tracking-[2px] uppercase text-[var(--faint)]">
            {isActive ? "ВКЛ" : isDegraded ? "WAIT" : "ВЫКЛ"}
          </span>
        </div>

        <button
          type="button"
          onClick={toggleTunnel}
          disabled={isBusy || Boolean(launching)}
          className={`hero-card w-full p-5 text-left flex items-center gap-4 cursor-pointer disabled:opacity-60 disabled:cursor-wait ${
            isActive || isDegraded ? "hero-card--active" : ""
          }`}
        >
          {/* Power Orb */}
          <div
            className={`w-14 h-14 rounded-2xl shrink-0 flex items-center justify-center transition-all duration-200 ${
              isActive
                ? "bg-[#E80F52] text-white shadow-[0_0_28px_rgba(232,15,82,0.65)]"
                : isDegraded
                  ? "bg-[#E80F52]/25 border border-[#E80F52]/60 text-[#E80F52]"
                  : "bg-white/[0.05] border border-white/[0.12] text-[#F2F1EE]/85"
            }`}
          >
            {isBusy ? (
              <Loader2 className="w-6 h-6 animate-spin" />
            ) : (
              <Power className="w-6 h-6" strokeWidth={2.2} />
            )}
          </div>

          {/* Copy */}
          <div className="flex-1 min-w-0">
            <div className="text-[19px] leading-tight tracking-[-0.35px] text-[#F2F1EE]">
              {tunnelStatus.state === "connecting" ? (
                <strong>Подключаем TUN…</strong>
              ) : isBusy ? (
                <>
                  <span className="font-light">Переключаем </span>
                  <strong className="font-extrabold">прокси...</strong>
                </>
              ) : isActive ? (
                <>
                  <span className="font-light">Прокси </span>
                  <strong className="font-extrabold">включён</strong>
                </>
              ) : isDegraded ? (
                <>
                  <span className="font-light">Kill-Switch: </span>
                  <strong className="font-extrabold text-[#E80F52]">ожидание</strong>
                </>
              ) : (
                <>
                  <span className="font-light">Системный </span>
                  <strong className="font-extrabold">прокси</strong>
                </>
              )}
            </div>
            <p role="status" className="mt-1.5 text-[12px] leading-snug text-[var(--mute)]">
              {tunnelStatus.state === "connecting"
                ? tunnelStatus.message ?? "Запускаем сетевую службу…"
                : isInstallingService ? "Устанавливаем фоновую службу…"
                : isTogglingTunnel ? (isActive || isDegraded ? "Останавливаем туннель…" : "Проверяем фоновую службу…")
                : isActive
                ? "Весь интернет компьютера работает через прокси · нажмите, чтобы выключить"
                : isDegraded
                  ? tunnelStatus.message ?? "Связь с прокси пропала - трафик защищён от утечки IP"
                  : activeProfile
                    ? "Включить прокси сразу на всю систему и все программы"
                    : "Нажмите, чтобы добавить профиль и включить системный прокси"}
            </p>
          </div>
        </button>
      </div>
    </section>
  );
}
