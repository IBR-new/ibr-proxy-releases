import { ArrowUpCircle } from "lucide-react";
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
  const updateInfo = useAppStore((s) => s.updateInfo);
  const appVersion = useAppStore((s) => s.appVersion);

  useEffect(() => {
    void bootstrap();
    const interval = setInterval(() => {
      void pollTunnelStatus();
    }, 3000);
    return () => clearInterval(interval);
  }, [bootstrap, pollTunnelStatus]);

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
          {updateInfo && (
            <div className="mt-3 px-3.5 py-2.5 rounded-2xl border border-[#E80F52]/30 bg-[#E80F52]/[0.08] flex items-center justify-between text-xs text-[#F2F1EE]">
              <span className="inline-flex items-center gap-2">
                <ArrowUpCircle className="w-3.5 h-3.5 text-[#E80F52]" />
                <span>Доступна версия v{updateInfo.latest_version}</span>
              </span>
              <a
                href={updateInfo.release_url}
                target="_blank"
                rel="noreferrer"
                className="font-semibold text-[#E80F52] hover:underline"
              >
                Скачать →
              </a>
            </div>
          )}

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
