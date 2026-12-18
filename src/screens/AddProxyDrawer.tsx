import { ChevronDown, ChevronUp, ClipboardPaste, Loader2, Sparkles, X } from "lucide-react";
import { useEffect, useState } from "react";
import { useAppStore } from "../store/useAppStore";
import { ParsedProxyPreview, ProxyProtocol } from "../types/ipc";
import { protocolBadge } from "../utils/country";

const PROTOCOLS: { value: ProxyProtocol; label: string }[] = [
  { value: "socks5", label: "SOCKS5" },
  { value: "http", label: "HTTP" },
  { value: "https", label: "HTTPS" },
  { value: "vless", label: "VLESS" },
  { value: "shadowsocks", label: "Shadowsocks" },
  { value: "trojan", label: "Trojan" },
];

export function AddProxyDrawer() {
  const isOpen = useAppStore((s) => s.isAddDrawerOpen);
  const editingId = useAppStore((s) => s.editingProfileId);
  const config = useAppStore((s) => s.config);
  const closeAddDrawer = useAppStore((s) => s.closeAddDrawer);
  const parsePreview = useAppStore((s) => s.parsePreview);
  const saveProfile = useAppStore((s) => s.saveProfile);

  const editingProfile = editingId
    ? config.profiles.find((p) => p.id === editingId) ?? null
    : null;

  const [rawInput, setRawInput] = useState("");
  const [preview, setPreview] = useState<ParsedProxyPreview | null>(null);
  const [parseError, setParseError] = useState<string | null>(null);

  const [showManual, setShowManual] = useState(false);
  const [name, setName] = useState("");
  const [protocol, setProtocol] = useState<ProxyProtocol>("socks5");
  const [host, setHost] = useState("");
  const [port, setPort] = useState("");
  const [username, setUsername] = useState("");
  const [passwordOrUuid, setPasswordOrUuid] = useState("");
  const [saving, setSaving] = useState(false);
  const [submitError, setSubmitError] = useState<string | null>(null);

  useEffect(() => {
    if (!isOpen) return;
    setSubmitError(null);
    setParseError(null);
    setPreview(null);
    if (editingProfile) {
      setRawInput("");
      setShowManual(true);
      setName(editingProfile.name);
      setProtocol(editingProfile.protocol);
      setHost(editingProfile.host);
      setPort(String(editingProfile.port));
      setUsername(editingProfile.username ?? "");
      setPasswordOrUuid("");
    } else {
      setRawInput("");
      setShowManual(false);
      setName("");
      setProtocol("socks5");
      setHost("");
      setPort("");
      setUsername("");
      setPasswordOrUuid("");
    }
  }, [isOpen, editingProfile]);

  useEffect(() => {
    if (!isOpen) return;
    const trimmed = rawInput.trim();
    if (!trimmed) {
      setPreview(null);
      setParseError(null);
      return;
    }

    const timer = setTimeout(() => {
      parsePreview(trimmed)
        .then((res) => {
          setPreview(res);
          setParseError(null);
          if (!name.trim()) setName(res.name);
          setProtocol(res.protocol);
          setHost(res.host);
          setPort(String(res.port));
          setUsername(res.username ?? "");
        })
        .catch((err) => {
          setPreview(null);
          setParseError(typeof err === "string" ? err : "Не удалось разобрать строку прокси");
        });
    }, 180);

    return () => clearTimeout(timer);
  }, [rawInput, isOpen]);

  if (!isOpen) return null;

  const handlePasteClipboard = async () => {
    try {
      const text = await navigator.clipboard.readText();
      if (text) setRawInput(text.trim());
    } catch {
      setParseError("Не удалось прочитать буфер обмена - вставьте строку через Ctrl+V");
    }
  };

  const handleSubmit = async (checkAfter: boolean) => {
    setSubmitError(null);
    setSaving(true);
    try {
      const trimmedRaw = rawInput.trim();
      await saveProfile(
        {
          id: editingProfile?.id ?? null,
          raw_input: trimmedRaw ? trimmedRaw : null,
          name: name.trim() || null,
          protocol: showManual || editingProfile ? protocol : null,
          host: host.trim() || null,
          port: port.trim() ? Number(port.trim()) : null,
          username: username.trim() || null,
          password_or_uuid: passwordOrUuid || null,
          transport_params: preview?.transport_params ?? editingProfile?.transport_params ?? null,
          auto_probe_protocol:
            trimmedRaw && !showManual ? (preview?.needs_protocol_probe ?? false) : false,
        },
        checkAfter
      );
    } catch (e) {
      setSubmitError(typeof e === "string" ? e : "Не удалось сохранить профиль");
    } finally {
      setSaving(false);
    }
  };

  const canSave = Boolean(
    (rawInput.trim() && preview && !parseError) ||
      (host.trim() && Number(port) > 0 && Number(port) <= 65535)
  );

  return (
    <div className="fixed inset-0 z-30 bg-black/70 backdrop-blur-md flex items-end sm:items-center justify-center p-3">
      <div className="w-full max-w-md max-h-[90vh] overflow-y-auto rounded-[22px] bg-[#0E1016]/95 border border-white/[0.11] shadow-[0_28px_64px_rgba(0,0,0,0.65),inset_0_1px_0_rgba(255,255,255,0.08)] p-4 space-y-3.5 text-[#F2F1EE]">
        <div className="flex items-center justify-between">
          <div>
            <div className="text-[10px] font-bold tracking-[2.4px] uppercase text-[#E80F52]">
              Профиль
            </div>
            <h2 className="text-[16px] font-light tracking-[-0.3px] mt-0.5">
              {editingProfile ? (
                <>
                  Редактировать <strong className="font-bold">прокси</strong>
                </>
              ) : (
                <>
                  Добавить <strong className="font-bold">прокси</strong>
                </>
              )}
            </h2>
          </div>
          <button
            type="button"
            onClick={closeAddDrawer}
            className="btn-glass p-1.5 rounded-xl text-[var(--mute)] hover:text-[#F2F1EE] cursor-pointer"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {/* Smart 1-line Paste Block */}
        <div className="space-y-1.5">
          <div className="flex items-center justify-between">
            <label className="text-xs font-semibold text-[#F2F1EE]/85 flex items-center gap-1.5">
              <Sparkles className="w-3.5 h-3.5 text-[#E80F52]" />
              <span>Умная вставка одной строкой</span>
            </label>
            <button
              type="button"
              onClick={handlePasteClipboard}
              className="inline-flex items-center gap-1 text-[11px] font-semibold text-[#E80F52] hover:underline cursor-pointer"
            >
              <ClipboardPaste className="w-3.5 h-3.5" />
              <span>Из буфера</span>
            </button>
          </div>
          <textarea
            rows={3}
            value={rawInput}
            onChange={(e) => setRawInput(e.target.value)}
            placeholder="185.22.33.44:8000:login:pass или socks5://... или vless://..."
            className="glass-input font-mono-ibr w-full rounded-xl px-3 py-2.5 text-xs resize-none"
          />

          {preview && (
            <div className="rounded-xl bg-white/[0.04] border border-white/[0.1] p-2.5 text-[11px] space-y-1">
              <div className="font-semibold flex items-center justify-between text-[#F2F1EE]">
                <span>
                  {preview.needs_protocol_probe
                    ? "SOCKS5 / HTTP (авто)"
                    : protocolBadge(preview.protocol)}
                </span>
                <span className="font-mono-ibr text-[var(--mute)]">
                  {preview.host}:{preview.port}
                </span>
              </div>
              <div className="text-[var(--mute)]">
                {preview.username ? `Логин: ${preview.username} · ` : ""}
                {preview.has_secret
                  ? "Секрет зашифруется в хранилище ОС"
                  : "Без авторизации"}
              </div>
            </div>
          )}

          {parseError && <p className="text-[11px] text-[#E80F52]">{parseError}</p>}
        </div>

        {/* Name Field */}
        <div className="space-y-1">
          <label className="text-[11px] font-semibold text-[var(--mute)]">
            Название профиля (необязательно)
          </label>
          <input
            type="text"
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder="Например: Нидерланды IPv4"
            className="glass-input w-full rounded-xl px-3 py-2 text-xs"
          />
        </div>

        {/* Collapsible Manual Fields */}
        <div className="border-t border-white/[0.08] pt-2.5">
          <button
            type="button"
            onClick={() => setShowManual((v) => !v)}
            className="w-full flex items-center justify-between text-xs font-semibold text-[var(--mute)] hover:text-[#F2F1EE] py-1 cursor-pointer"
          >
            <span>Параметры вручную</span>
            {showManual ? <ChevronUp className="w-4 h-4" /> : <ChevronDown className="w-4 h-4" />}
          </button>

          {showManual && (
            <div className="mt-2.5 grid grid-cols-2 gap-2.5">
              <div className="col-span-2">
                <label className="block text-[11px] text-[var(--faint)] mb-1">Протокол</label>
                <select
                  value={protocol}
                  onChange={(e) => setProtocol(e.target.value as ProxyProtocol)}
                  className="glass-input w-full rounded-xl px-3 py-2 text-xs"
                >
                  {PROTOCOLS.map((p) => (
                    <option key={p.value} value={p.value}>
                      {p.label}
                    </option>
                  ))}
                </select>
              </div>

              <div>
                <label className="block text-[11px] text-[var(--faint)] mb-1">Хост / IP</label>
                <input
                  type="text"
                  value={host}
                  onChange={(e) => setHost(e.target.value)}
                  placeholder="185.22.33.44"
                  className="glass-input font-mono-ibr w-full rounded-xl px-3 py-2 text-xs"
                />
              </div>

              <div>
                <label className="block text-[11px] text-[var(--faint)] mb-1">Порт</label>
                <input
                  type="number"
                  min={1}
                  max={65535}
                  value={port}
                  onChange={(e) => setPort(e.target.value)}
                  placeholder="8000"
                  className="glass-input font-mono-ibr w-full rounded-xl px-3 py-2 text-xs"
                />
              </div>

              <div>
                <label className="block text-[11px] text-[var(--faint)] mb-1">Логин</label>
                <input
                  type="text"
                  value={username}
                  onChange={(e) => setUsername(e.target.value)}
                  placeholder="необязательно"
                  className="glass-input w-full rounded-xl px-3 py-2 text-xs"
                />
              </div>

              <div>
                <label className="block text-[11px] text-[var(--faint)] mb-1">
                  {protocol === "vless" ? "UUID" : "Пароль"}
                </label>
                <input
                  type="password"
                  value={passwordOrUuid}
                  onChange={(e) => setPasswordOrUuid(e.target.value)}
                  placeholder={editingProfile?.has_secret ? "••••••" : "пароль / ключ"}
                  className="glass-input w-full rounded-xl px-3 py-2 text-xs"
                />
              </div>
            </div>
          )}
        </div>

        {submitError && (
          <div className="p-2.5 rounded-xl bg-[#E80F52]/10 border border-[#E80F52]/35 text-xs text-[#F2F1EE]">
            {submitError}
          </div>
        )}

        <div className="flex items-center justify-end gap-2 pt-1">
          <button
            type="button"
            onClick={closeAddDrawer}
            className="btn-glass px-3.5 py-2 rounded-xl text-xs font-semibold text-[var(--mute)] hover:text-[#F2F1EE] cursor-pointer"
          >
            Отмена
          </button>
          <button
            type="button"
            disabled={!canSave || saving}
            onClick={() => handleSubmit(true)}
            className="btn-crimson inline-flex items-center gap-1.5 px-4 py-2 rounded-xl text-xs font-bold disabled:opacity-40 disabled:cursor-not-allowed cursor-pointer"
          >
            {saving && <Loader2 className="w-3.5 h-3.5 animate-spin" />}
            <span>{saving ? "Сохраняем..." : "Сохранить и проверить"}</span>
          </button>
        </div>
      </div>
    </div>
  );
}
