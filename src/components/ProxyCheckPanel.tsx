import { Check, Loader2, X } from "lucide-react";
import { useAppStore } from "../store/useAppStore";
import { AiServiceStatus } from "../types/ipc";
import { countryFlag } from "../utils/country";

function AiBadge({ name, status }: { name: string; status: AiServiceStatus }) {
  if (status === "ok") {
    return (
      <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-lg text-[10.5px] font-semibold bg-white/[0.04] border border-white/[0.08] text-[#F2F1EE]/90">
        <Check className="w-3 h-3 text-[#22C55E]" strokeWidth={2.8} />
        <span>{name}</span>
      </span>
    );
  }
  if (status === "geo_blocked") {
    return (
      <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-lg text-[10.5px] font-semibold bg-[#E80F52]/10 border border-[#E80F52]/30 text-[#F2F1EE]/85">
        <X className="w-3 h-3 text-[#E80F52]" strokeWidth={2.8} />
        <span>{name}: регион</span>
      </span>
    );
  }
  if (status === "unreachable") {
    return (
      <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-lg text-[10.5px] font-semibold bg-[#E80F52]/10 border border-[#E80F52]/30 text-[var(--mute)]">
        <X className="w-3 h-3 text-[#E80F52]" strokeWidth={2.8} />
        <span>{name}</span>
      </span>
    );
  }
  return (
    <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-lg text-[10.5px] bg-white/[0.03] border border-white/[0.06] text-[var(--faint)]">
      {name}
    </span>
  );
}

export function ProxyCheckPanel() {
  const isChecking = useAppStore((s) => s.isCheckingProxy);
  const result = useAppStore((s) => s.lastCheckResult);
  const config = useAppStore((s) => s.config);
  const activeProfile = config.profiles.find((p) => p.id === config.active_profile_id);

  if (isChecking) {
    return (
      <div className="pt-2.5 mt-2.5 border-t border-white/[0.07] flex items-center gap-2 text-[11px] text-[var(--mute)]">
        <Loader2 className="w-3.5 h-3.5 animate-spin text-[#E80F52] shrink-0" />
        <span>Проверяем пинг и доступ к Claude, ChatGPT, Gemini...</span>
      </div>
    );
  }

  if (!result && activeProfile?.last_check) {
    const s = activeProfile.last_check;
    return (
      <div className="pt-2.5 mt-2.5 border-t border-white/[0.07] flex items-center justify-between gap-2 flex-wrap">
        <div className="flex items-center gap-1.5 flex-wrap">
          <AiBadge name="Claude" status={s.ai_claude} />
          <AiBadge name="ChatGPT" status={s.ai_chatgpt} />
          <AiBadge name="Gemini" status={s.ai_gemini} />
        </div>
        <span className="font-tektur text-[11px] text-[var(--mute)]">
          {countryFlag(s.exit_country_code)} {s.exit_country_name ?? ""}
          {s.latency_ms !== null ? ` · ${s.latency_ms} мс` : ""}
        </span>
      </div>
    );
  }

  if (!result) return null;

  return (
    <div className="pt-2.5 mt-2.5 border-t border-white/[0.07] space-y-2">
      {result.human_error ? (
        <p className="text-[11px] text-[#E80F52] leading-relaxed">{result.human_error}</p>
      ) : (
        <>
          <div className="flex items-center justify-between text-[11px] text-[var(--mute)]">
            <span>
              {countryFlag(result.exit_country_code)}{" "}
              <strong className="text-[#F2F1EE] font-semibold">
                {result.exit_country_name ?? "Подключено"}
              </strong>
              {result.exit_ip_masked ? ` · ${result.exit_ip_masked}` : ""}
            </span>
            {result.latency_ms !== null && (
              <span className="font-tektur text-[11px] text-[#F2F1EE]">
                {result.latency_ms} мс
              </span>
            )}
          </div>

          <div className="flex items-center justify-between gap-2 flex-wrap">
            <div className="flex items-center gap-1.5 flex-wrap">
              <AiBadge name="Claude" status={result.ai_claude} />
              <AiBadge name="ChatGPT" status={result.ai_chatgpt} />
              <AiBadge name="Gemini" status={result.ai_gemini} />
            </div>
            <span className="font-mono-ibr text-[10px] text-[var(--faint)]">
              {result.udp_supported ? "UDP OK" : "TCP / QUIC"}
            </span>
          </div>
        </>
      )}

      {result.warnings.map((w, i) => (
        <p
          key={i}
          className="text-[11px] text-[#F2F1EE]/80 bg-[#E80F52]/[0.08] border border-[#E80F52]/30 rounded-xl px-2.5 py-2 leading-relaxed"
        >
          {w}
        </p>
      ))}
    </div>
  );
}
