import {
  Globe,
  Loader2,
  Play,
  RefreshCw,
  RotateCcw,
  Square,
  Terminal,
  X,
} from "lucide-react";
import { useAppStore } from "../store/useAppStore";
import { VibeAppItem } from "../types/ipc";

function AppGlyph({ item }: { item: VibeAppItem }) {
  if (item.icon_data_url) {
    return (
      <img
        src={item.icon_data_url}
        alt=""
        className={`w-9 h-9 rounded-xl shrink-0 object-contain bg-white/[0.04] p-1 border border-white/[0.08] ${
          item.installed ? "" : "grayscale opacity-50"
        }`}
      />
    );
  }

  const monoText =
    item.id === "cursor"
      ? "CR"
      : item.id === "antigravity"
        ? "AG"
        : item.id === "windsurf"
          ? "WS"
          : item.id === "vscode"
            ? "VS"
            : item.id === "trae"
              ? "TR"
              : item.id === "zed"
                ? "ZD"
                : item.id === "claude_desktop"
                  ? "CL"
                  : item.id === "chatgpt_desktop"
                    ? "GP"
                    : null;

  return (
    <div
      className={`w-9 h-9 rounded-xl shrink-0 flex items-center justify-center border ${
        item.installed
          ? "bg-white/[0.045] border-white/[0.11] text-[#F2F1EE]/85"
          : "bg-white/[0.02] border-white/[0.06] text-[var(--faint)]"
      }`}
    >
      {item.launch_kind === "isolated_browser" ? (
        <Globe className="w-4 h-4" />
      ) : item.category === "cli" ? (
        <Terminal className="w-4 h-4" />
      ) : (
        <span className="font-tektur text-[11px] font-semibold tracking-[0.5px]">
          {monoText ?? item.badge}
        </span>
      )}
    </div>
  );
}

export function VibeAppsLauncher() {
  const vibeApps = useAppStore((s) => s.vibeApps);
  const isLoading = useAppStore((s) => s.isLoadingCatalog);
  const gatewayStatus = useAppStore((s) => s.gatewayStatus);
  const launchingAppId = useAppStore((s) => s.launchingAppId);
  const confirmRestartApp = useAppStore((s) => s.confirmRestartApp);
  const hasProfile = useAppStore((s) => Boolean(s.config.active_profile_id));

  const refreshVibeCatalog = useAppStore((s) => s.refreshVibeCatalog);
  const launchVibeApp = useAppStore((s) => s.launchVibeApp);
  const dismissRestartConfirm = useAppStore((s) => s.dismissRestartConfirm);
  const stopGateway = useAppStore((s) => s.stopGateway);

  const installedCount = vibeApps.filter((a) => a.installed).length;

  return (
    <section className="mt-5 space-y-2.5">
      {/* Block 02 Header */}
      <div className="flex items-center justify-between gap-2 px-0.5">
        <div className="flex items-center gap-2">
          <span className="font-tektur text-xs font-semibold tracking-[2px] text-[#E80F52]">
            02
          </span>
          <h2 className="text-[11px] font-bold tracking-[2.8px] uppercase text-[var(--mute)]">
            Запуск под прокси
          </h2>
        </div>

        <div className="flex items-center gap-1.5">
          {gatewayStatus.active && gatewayStatus.port && (
            <button
              type="button"
              onClick={stopGateway}
              title="Остановить прокси для запущенных программ"
              className="inline-flex items-center gap-1.5 px-2 py-1 rounded-lg bg-[#E80F52]/12 border border-[#E80F52]/35 text-[10px] font-mono-ibr text-[#F2F1EE]/90 hover:bg-[#E80F52]/25 transition-colors cursor-pointer"
            >
              <span className="w-1.5 h-1.5 rounded-full bg-[#22C55E]" />
              <span>:{gatewayStatus.port}</span>
              <Square className="w-2.5 h-2.5 text-[#E80F52] fill-current ml-0.5" />
            </button>
          )}

          <button
            type="button"
            onClick={() => refreshVibeCatalog(true)}
            disabled={isLoading}
            title="Перепроверить установленные программы"
            className="btn-glass p-1.5 rounded-lg text-[var(--faint)] hover:text-[#F2F1EE] cursor-pointer disabled:opacity-40"
          >
            <RefreshCw className={`w-3.5 h-3.5 ${isLoading ? "animate-spin" : ""}`} />
          </button>
        </div>
      </div>

      <p className="px-0.5 text-[11.5px] leading-snug text-[var(--mute)]">
        Нажмите «Запустить», чтобы открыть программу через прокси.
        {vibeApps.length > 0 && (
          <span className="text-[var(--faint)]">
            {" "}
            Найдено: {installedCount} из {vibeApps.length}.
          </span>
        )}
      </p>

      {/* Curated Vibe-Coder Programs Glass Card */}
      <div className="glass-card overflow-hidden divide-y divide-white/[0.06]">
        {isLoading && vibeApps.length === 0 ? (
          <div className="py-10 flex items-center justify-center gap-2 text-xs text-[var(--mute)]">
            <Loader2 className="w-4 h-4 animate-spin text-[#E80F52]" />
            <span>Ищем установленные инструменты...</span>
          </div>
        ) : (
          vibeApps.map((item) => {
            const isLaunching = launchingAppId === item.id;
            const isRunningViaUs =
              gatewayStatus.active && gatewayStatus.launched_apps.includes(item.id);
            const needsRestartConfirm = !isRunningViaUs && confirmRestartApp?.id === item.id;

            if (!item.installed) {
              return (
                <div
                  key={item.id}
                  className="flex items-center justify-between gap-3 px-3.5 py-2.5 opacity-40 select-none"
                >
                  <div className="flex items-center gap-3 min-w-0">
                    <AppGlyph item={item} />
                    <div className="min-w-0">
                      <div className="flex items-center gap-1.5">
                        <span className="text-[13px] font-semibold text-[var(--faint)] truncate">
                          {item.name}
                        </span>
                        <span className="font-tektur text-[9px] tracking-[1.2px] uppercase px-1.5 py-0.5 rounded bg-white/[0.04] text-[var(--faint)]">
                          {item.badge}
                        </span>
                      </div>
                      <div className="text-[11px] text-[var(--faint)] truncate">
                        {item.subtitle}
                      </div>
                    </div>
                  </div>

                  <span className="shrink-0 text-[10.5px] font-semibold tracking-[0.4px] text-[var(--faint)]">
                    Не установлено
                  </span>
                </div>
              );
            }

            return (
              <div
                key={item.id}
                className="px-3.5 py-2.5 hover:bg-white/[0.025] transition-colors"
              >
                <div className="flex items-center justify-between gap-3">
                  <div className="flex items-center gap-3 min-w-0">
                    <AppGlyph item={item} />
                    <div className="min-w-0">
                      <div className="flex items-center gap-1.5">
                        <span className="text-[13px] font-semibold text-[#F2F1EE] truncate">
                          {item.name}
                        </span>
                        <span className="font-tektur text-[9px] tracking-[1.2px] uppercase px-1.5 py-0.5 rounded border border-white/[0.08] text-[var(--faint)]">
                          {item.badge}
                        </span>
                        {isRunningViaUs && (
                          <span
                            className="w-1.5 h-1.5 rounded-full bg-[#22C55E]"
                            title="Запущено через IBR Proxy"
                          />
                        )}
                      </div>
                      <div className="text-[11px] text-[var(--mute)] truncate">
                        {item.subtitle}
                      </div>
                    </div>
                  </div>

                  {isRunningViaUs && (
                    <span
                      role="status"
                      className="shrink-0 px-3 py-1.5 text-[11.5px] font-semibold text-[#4ADE80]"
                    >
                      Запущено
                    </span>
                  )}
                  {!isRunningViaUs && !needsRestartConfirm && (
                    <button
                      type="button"
                      disabled={Boolean(launchingAppId)}
                      onClick={() => launchVibeApp(item.id, false)}
                      title={
                        hasProfile
                          ? `Запустить ${item.name} через прокси`
                          : "Сначала добавьте профиль прокси"
                      }
                      className="shrink-0 inline-flex items-center gap-1.5 px-3 py-1.5 rounded-xl text-[11.5px] font-semibold border border-[#E80F52]/40 bg-[#E80F52]/[0.11] text-[#F2F1EE] hover:bg-[#E80F52] hover:border-[#E80F52] hover:text-white transition-all cursor-pointer disabled:opacity-50"
                    >
                      {isLaunching ? (
                        <Loader2 className="w-3 h-3 animate-spin" />
                      ) : (
                        <Play className="w-3 h-3 fill-current" />
                      )}
                      <span>{isLaunching ? "Запуск..." : "Запустить"}</span>
                    </button>
                  )}
                </div>

                {needsRestartConfirm && (
                  <div className="mt-2.5 pt-2.5 border-t border-white/[0.07] flex items-center justify-between gap-2">
                    <span className="text-[11px] text-[var(--mute)] leading-snug">
                      Уже открыт без прокси. Перезапустить через прокси?
                    </span>
                    <div className="flex items-center gap-1.5 shrink-0">
                      <button
                        type="button"
                        disabled={Boolean(launchingAppId)}
                        onClick={() => launchVibeApp(item.id, true)}
                        className="btn-crimson inline-flex items-center gap-1 px-2.5 py-1 rounded-lg text-[11px] font-semibold cursor-pointer"
                      >
                        <RotateCcw className="w-3 h-3" />
                        <span>Перезапустить</span>
                      </button>
                      <button
                        type="button"
                        onClick={dismissRestartConfirm}
                        className="btn-glass p-1 rounded-lg text-[var(--mute)] hover:text-[#F2F1EE] cursor-pointer"
                        title="Отмена"
                      >
                        <X className="w-3.5 h-3.5" />
                      </button>
                    </div>
                  </div>
                )}
              </div>
            );
          })
        )}
      </div>
    </section>
  );
}
