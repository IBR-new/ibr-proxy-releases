import { UpdateDownload } from "./components/UpdateDownload";
import { useEffect } from "react";
import { ErrorBanner } from "./components/ErrorBanner";
import { Header } from "./components/Header";
import { SystemProxyHero } from "./components/SystemProxyHero";
import { VibeAppsLauncher } from "./components/VibeAppsLauncher";
import { AddProxyDrawer } from "./screens/AddProxyDrawer";
import { ProxyGuideModal } from "./screens/ProxyGuideModal";
import { SettingsDrawer } from "./screens/SettingsDrawer";
import { useAppStore } from "./store/useAppStore";

export function App() {
  const bootstrap = useAppStore((s) => s.bootstrap);
  const pollTunnelStatus = useAppStore((s) => s.pollTunnelStatus);
  const switching = useAppStore(s => s.isTogglingTunnel || !!s.launchingAppId || s.tunnelStatus.state === "connecting");
  const updateInfo = useAppStore((s) => s.updateInfo);
  const appVersion = useAppStore((s) => s.appVersion);

  useEffect(() => {
    void bootstrap();
  }, [bootstrap]);

  useEffect(() => {
    const interval = setInterval(() => {
      void pollTunnelStatus();
    }, switching ? 500 : 3000);
    return () => clearInterval(interval);
  }, [switching, pollTunnelStatus]);

  return (
    <div className="relative min-h-full flex flex-col bg-[#0A0B0F] text-[#F2F1EE]">
      {/* Fixed Dark Glass ambient backdrop */}
      <div className="ibr-bg" aria-hidden="true">
        <div className="ibr-bg__c1" />
        <div className="ibr-bg__c2" />
        <div className="ibr-bg__c3" />
        <div className="ibr-bg__noise" />
        <i className="ibr-bg__mark" />
      </div>

      <div className="relative z-10 min-h-full flex flex-col">
        <Header />

        <main className="flex-1 overflow-y-auto px-4 pb-6">
          {updateInfo && <UpdateDownload />}
          <ErrorBanner />
          <SystemProxyHero />
          <VibeAppsLauncher />

          <footer className="mt-7 pt-4 border-t border-white/[0.07] flex items-center justify-between">
            <i
              className="ibr-logo-full text-[#1B1C23] hover:text-[#E80F52]"
              aria-label="ibragimov"
            />
            <span className="font-tektur text-[10px] tracking-[2px] text-[var(--faint)] uppercase">
              v{appVersion}
            </span>
          </footer>
        </main>
      </div>

      <AddProxyDrawer />
      <ProxyGuideModal />
      <SettingsDrawer />
    </div>
  );
}

export default App;
