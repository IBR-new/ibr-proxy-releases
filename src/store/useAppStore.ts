import { Channel, invoke } from "@tauri-apps/api/core";
import { create } from "zustand";
import {
  AppConfig,
  AppSettings,
  BootstrapPayload,
  GatewayStatus,
  LaunchAppResponse,
  ParsedProxyPreview,
  ProxyCheckResult,
  SaveProfilePayload,
  SaveProfileResponse,
  TunnelStatusPayload,
  UpdateInfo,
  VibeAppItem,
} from "../types/ipc";

interface AppStore {
  loaded: boolean;
  appVersion: string;
  config: AppConfig;
  tunnelStatus: TunnelStatusPayload;
  gatewayStatus: GatewayStatus;
  singboxReady: boolean;
  downloadPercent: number | null;
  downloadMessage: string;
  downloadUpdate: () => Promise<void>;
  checkingUpdate: boolean;
  updateResult: string | null;
  updateInfo: UpdateInfo | null;

  vibeApps: VibeAppItem[];
  isLoadingCatalog: boolean;
  isInstallingService: boolean;
  isTogglingTunnel: boolean;
  launchingAppId: string | null;
  confirmRestartApp: { id: string; name: string } | null;

  isCheckingProxy: boolean;
  lastCheckResult: ProxyCheckResult | null;
  errorBanner: string | null;
  infoBanner: string | null;

  isAddDrawerOpen: boolean;
  editingProfileId: string | null;
  isGuideOpen: boolean;
  isSettingsOpen: boolean;

  bootstrap: () => Promise<void>;
  refreshVibeCatalog: (forceRefresh?: boolean) => Promise<void>;
  pollTunnelStatus: () => Promise<void>;
  checkUpdates: () => Promise<void>;
  fetchDiagnosticLogs: () => Promise<string[]>;

  openAddDrawer: (editProfileId?: string | null) => void;
  closeAddDrawer: () => void;
  setGuideOpen: (open: boolean) => void;
  setSettingsOpen: (open: boolean) => void;
  clearBanners: () => void;
  dismissRestartConfirm: () => void;

  parsePreview: (raw: string) => Promise<ParsedProxyPreview>;
  saveProfile: (payload: SaveProfilePayload, checkAfter?: boolean) => Promise<void>;
  deleteProfile: (profileId: string) => Promise<void>;
  selectActiveProfile: (profileId: string) => Promise<void>;
  checkActiveProxy: (profileIdOverride?: string) => Promise<void>;
  updateSettings: (partial: Partial<AppSettings>) => Promise<void>;

  installBackgroundService: () => Promise<void>;
  toggleTunnel: () => Promise<void>;
  launchVibeApp: (appId: string, forceRestart?: boolean) => Promise<void>;
  stopGateway: () => Promise<void>;
}

const DEFAULT_CONFIG: AppConfig = {
  version: 1,
  settings: {
    theme: "dark",
    autostart: false,
    start_minimized: false,
    auto_connect: false,
    kill_switch: true,
    check_updates: true,
  },
  active_profile_id: null,
  profiles: [],
  routing: {
    enabled_presets: [],
    selected_apps: [],
  },
};

const DEFAULT_GATEWAY: GatewayStatus = {
  active: false,
  port: null,
  profile_id: null,
  launched_apps: [],
};

export const useAppStore = create<AppStore>((set, get) => ({
  loaded: false,
  appVersion: "0.1.3",
  config: DEFAULT_CONFIG,
  tunnelStatus: {
    state: "service_missing",
    active_apps_count: 0,
    message: null,
    probe_port: null,
  },
  gatewayStatus: DEFAULT_GATEWAY,
  singboxReady: false,
  downloadPercent: null,
  downloadMessage: "",
  downloadUpdate: async () => {
    const { updateInfo, downloadPercent, checkingUpdate } = get();
    if (!updateInfo || downloadPercent !== null || checkingUpdate) return;
    set({ downloadPercent: 0, downloadMessage: "" });
    const progress = new Channel<number>();
    progress.onmessage = (percent) => {
      if (get().downloadPercent !== null) set({ downloadPercent: percent });
    };
    try {
      const path = await invoke<string>("download_update", { version: updateInfo.latest_version, progress });
      set({ downloadMessage: `SHA-256 проверен. Откройте установщик ${path}` });
    } catch (error) {
      set({ downloadMessage: `Не удалось скачать. ${String(error)}` });
    } finally {
      set({ downloadPercent: null });
    }
  },
  checkingUpdate: false,
  updateResult: localStorage.getItem("lastUpdateResult"),
  updateInfo: null,

  vibeApps: [],
  isLoadingCatalog: false,
  isInstallingService: false,
  isTogglingTunnel: false,
  launchingAppId: null,
  confirmRestartApp: null,

  isCheckingProxy: false,
  lastCheckResult: null,
  errorBanner: null,
  infoBanner: null,

  isAddDrawerOpen: false,
  editingProfileId: null,
  isGuideOpen: false,
  isSettingsOpen: false,

  bootstrap: async () => {
    try {
      const data = await invoke<BootstrapPayload>("get_app_bootstrap");
      set({
        loaded: true,
        appVersion: data.app_version ?? "0.1.3",
        config: data.config,
        tunnelStatus: data.tunnel_status,
        gatewayStatus: data.gateway_status ?? DEFAULT_GATEWAY,
        singboxReady: data.singbox_ready,
        errorBanner: null,
      });
      void get().refreshVibeCatalog(false);
      if (data.config.settings.check_updates) {
        void get().checkUpdates();
      }
    } catch (e) {
      set({
        loaded: true,
        errorBanner: typeof e === "string" ? e : "Не удалось загрузить конфигурацию IBR Proxy",
      });
    }
  },

  refreshVibeCatalog: async (forceRefresh = false) => {
    set({ isLoadingCatalog: true });
    try {
      const apps = await invoke<VibeAppItem[]>("get_vibe_catalog", { forceRefresh });
      set({ vibeApps: apps, isLoadingCatalog: false });
    } catch (e) {
      set({
        isLoadingCatalog: false,
        errorBanner: typeof e === "string" ? e : "Не удалось обновить список программ",
      });
    }
  },

  pollTunnelStatus: async () => {
    try {
      const [status, gateway] = await Promise.all([
        invoke<TunnelStatusPayload>("poll_tunnel_status"),
        invoke<GatewayStatus>("get_gateway_status"),
      ]);
      const previous = get().tunnelStatus;
      const newError = status.state === "error" && status.message &&
        (previous.state !== "error" || previous.message !== status.message);
      set({
        tunnelStatus: status,
        gatewayStatus: gateway,
        ...(newError ? { errorBanner: status.message } : {}),
      });
    } catch {
      // Ignore transient poll errors
    }
  },

  checkUpdates: async () => {
    if (get().checkingUpdate || get().downloadPercent !== null) return;
    set({ checkingUpdate: true });
    let result: string;
    try {
      const info = await invoke<UpdateInfo | null>("check_for_updates");
      set({ updateInfo: info, downloadMessage: "" });
      result = info ? `Доступна версия ${info.latest_version}` : "Новых версий нет";
    } catch (error) {
      result = `Проверка не удалась. ${String(error)}`;
    }
    const updateResult = `${new Date().toLocaleString("ru-RU")} · ${result}`;
    set({ checkingUpdate: false, updateResult });
    localStorage.setItem("lastUpdateResult", updateResult);
  },

  fetchDiagnosticLogs: async () => {
    return invoke<string[]>("get_diagnostic_logs");
  },

  openAddDrawer: (editProfileId = null) =>
    set({ isAddDrawerOpen: true, editingProfileId: editProfileId, errorBanner: null }),

  closeAddDrawer: () =>
    set({ isAddDrawerOpen: false, editingProfileId: null }),

  setGuideOpen: (open) => set({ isGuideOpen: open }),
  setSettingsOpen: (open) => set({ isSettingsOpen: open }),
  clearBanners: () => set({ errorBanner: null, infoBanner: null }),
  dismissRestartConfirm: () => set({ confirmRestartApp: null }),

  parsePreview: async (raw: string) => {
    return invoke<ParsedProxyPreview>("parse_proxy_preview", { raw });
  },

  saveProfile: async (payload: SaveProfilePayload, checkAfter = true) => {
    set({ errorBanner: null });
    const res = await invoke<SaveProfileResponse>("save_proxy_profile", { input: payload });
    set({
      config: res.config,
      isAddDrawerOpen: false,
      editingProfileId: null,
      lastCheckResult: null,
    });
    if (checkAfter) {
      await get().checkActiveProxy(res.saved_profile_id);
    }
  },

  deleteProfile: async (profileId: string) => {
    try {
      const updated = await invoke<AppConfig>("delete_proxy_profile", { profileId });
      set({ config: updated, lastCheckResult: null, errorBanner: null });
      void get().pollTunnelStatus();
    } catch (e) {
      set({ errorBanner: String(e) });
    }
  },

  selectActiveProfile: async (profileId: string) => {
    try {
      const updated = await invoke<AppConfig>("set_active_profile", { profileId });
      set({ config: updated, lastCheckResult: null, errorBanner: null });
      void get().pollTunnelStatus();
    } catch (e) {
      set({ errorBanner: String(e) });
    }
  },

  checkActiveProxy: async (profileIdOverride?: string) => {
    const profileId = profileIdOverride ?? get().config.active_profile_id;
    if (!profileId) {
      set({ errorBanner: "Сначала добавьте профиль прокси" });
      return;
    }
    set({ isCheckingProxy: true, errorBanner: null });
    try {
      const result = await invoke<ProxyCheckResult>("check_proxy_profile", { profileId });
      const refreshed = await invoke<BootstrapPayload>("get_app_bootstrap");
      set({
        isCheckingProxy: false,
        lastCheckResult: result,
        config: refreshed.config,
        tunnelStatus: refreshed.tunnel_status,
        gatewayStatus: refreshed.gateway_status ?? DEFAULT_GATEWAY,
      });
    } catch (e) {
      set({
        isCheckingProxy: false,
        errorBanner: typeof e === "string" ? e : "Ошибка при проверке прокси",
      });
    }
  },

  updateSettings: async (partial: Partial<AppSettings>) => {
    const nextSettings: AppSettings = {
      ...get().config.settings,
      ...partial,
    };
    try {
      const updated = await invoke<AppConfig>("update_settings", { settings: nextSettings });
      set({ config: updated, errorBanner: null });
    } catch (e) {
      set({ errorBanner: String(e) });
    }
  },

  installBackgroundService: async () => {
    set({ isInstallingService: true, errorBanner: null, infoBanner: null });
    try {
      const status = await invoke<TunnelStatusPayload>("install_service");
      set({
        isInstallingService: false,
        tunnelStatus: status,
        infoBanner: "Фоновая служба готова. Можно включить туннель.",
      });
    } catch (e) {
      set({
        isInstallingService: false,
        errorBanner: typeof e === "string" ? e : "Не удалось установить фоновую службу",
      });
    }
  },

  toggleTunnel: async () => {
    const { tunnelStatus, config } = get();
    const isRunning = !tunnelStatus.active_apps_count && (tunnelStatus.state === "active" || tunnelStatus.state === "degraded");
    set({ isTogglingTunnel: true, errorBanner: null, infoBanner: null });
    try {
      if (isRunning) {
        const st = await invoke<TunnelStatusPayload>("stop_tunnel");
        set({ tunnelStatus: st, isTogglingTunnel: false });
      } else {
        if (!config.active_profile_id) {
          set({
            isTogglingTunnel: false,
            isAddDrawerOpen: true,
            errorBanner: "Сначала добавьте профиль прокси.",
          });
          return;
        }
        const st = await invoke<TunnelStatusPayload>("start_tunnel");
        set({ tunnelStatus: st, isTogglingTunnel: false });
      }
    } catch (e) {
      set({
        isTogglingTunnel: false,
        errorBanner: typeof e === "string" ? e : "Не удалось переключить системный прокси",
      });
      void get().pollTunnelStatus();
    }
  },

  launchVibeApp: async (appId: string, forceRestart = false) => {
    const { config } = get();
    if (!config.active_profile_id) {
      set({
        isAddDrawerOpen: true,
        errorBanner: "Сначала добавьте профиль прокси, чтобы запустить программу под прокси.",
      });
      return;
    }

    set({ launchingAppId: appId, errorBanner: null, infoBanner: null });
    try {
      const res = await invoke<LaunchAppResponse>("launch_vibe_app", {
        appId,
        forceRestart,
      });
      if (res.outcome === "already_running") {
        set({
          launchingAppId: null,
          confirmRestartApp: { id: res.app_id, name: res.app_name },
        });
      } else {
        set({
          launchingAppId: null,
          confirmRestartApp: null,
          gatewayStatus: res.gateway,
          infoBanner: res.message,
        });
      }
    } catch (e) {
      set({
        launchingAppId: null,
        errorBanner: typeof e === "string" ? e : "Не удалось запустить программу через прокси",
      });
    } finally {
      void get().pollTunnelStatus();
    }
  },

  stopGateway: async () => {
    try {
      const gw = await invoke<GatewayStatus>("stop_local_gateway");
      void get().pollTunnelStatus();
      set({
        gatewayStatus: gw,
        confirmRestartApp: null,
        infoBanner: "Локальный прокси-шлюз остановлен.",
      });
    } catch (e) {
      set({ errorBanner: String(e) });
    }
  },
}));
