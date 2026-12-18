import { ProxyProtocol } from "../types/ipc";

export function countryFlag(code?: string | null): string {
  if (!code || code.length !== 2) return "🌐";
  const upper = code.toUpperCase();
  const base = 0x1f1e6;
  const first = upper.charCodeAt(0) - 65;
  const second = upper.charCodeAt(1) - 65;
  if (first < 0 || first > 25 || second < 0 || second > 25) return "🌐";
  return String.fromCodePoint(base + first, base + second);
}

export function protocolBadge(protocol: ProxyProtocol): string {
  switch (protocol) {
    case "socks5":
      return "SOCKS5";
    case "http":
      return "HTTP";
    case "https":
      return "HTTPS";
    case "vless":
      return "VLESS";
    case "shadowsocks":
      return "SS";
    case "trojan":
      return "Trojan";
  }
}
