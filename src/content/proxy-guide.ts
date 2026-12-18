export interface ProxyExampleFormat {
  label: string;
  sample: string;
  note: string;
}

export interface MarketReferenceItem {
  name: string;
  note: string;
}

export const PROXY_GUIDE_CONTENT = {
  disclaimerTitle: "Важная пометка об отсутствии партнёрок",
  disclaimerBody:
    "Студия IBR не продаёт прокси, не сотрудничает с магазинами и не размещает реферальных ссылок. Названия сервисов ниже приведены исключительно как справочные примеры рынка — это не прямая рекомендация. Выбирайте любого удобного провайдера и проверяйте условия тарифа самостоятельно.",

  checklist: [
    {
      title: "Индивидуальный (Dedicated) IPv4 — строго не Shared и не IPv6",
      body: "Общие (Shared) IP делятся между несколькими покупателями — из-за этого Claude, OpenAI и Google часто выдают капчи или блокировку. А IPv6-only прокси не поддерживаются многими десктопными приложениями.",
    },
    {
      title: "Страна за пределами РФ и РБ",
      body: "Лучше всего для нейросетей подходят Нидерланды, Германия, Финляндия, США или Великобритания. Минимальный пинг до РФ обычно дают Финляндия, Германия и Нидерланды.",
    },
    {
      title: "Протокол SOCKS5, HTTP(S) или личный VPS (VLESS / SS / Trojan)",
      body: "Для обычного магазина прокси берите SOCKS5 (поддерживает и TCP, и при наличии у провайдера — голосовой UDP) либо HTTP(S). Если у вас уже есть свой зарубежный VPS, можно вставить готовую ссылку vless://, ss:// или trojan://.",
    },
  ],

  searchTips: [
    "Введите в поиске: «купить индивидуальный прокси IPv4 Нидерланды SOCKS5» или «индивидуальные прокси IPv4 Германия».",
    "Перед оплатой проверьте в описании тарифа, что магазин не блокирует домены openai.com, chatgpt.com, claude.ai и google.com (на самых дешёвых серверных тарифах иногда стоят ограничения по сайтам).",
    "Для теста достаточно взять 1 прокси на минимальный срок (обычно 3–30 дней), вставить в IBR Proxy и нажать «Проверить прокси» — приложение сразу покажет зелёные галочки Claude, ChatGPT и Gemini.",
  ],

  referenceMarkets: [
    { name: "Proxy6", note: "Популярный магазин серверных IPv4/IPv6 (берите именно IPv4, не Shared)" },
    { name: "Proxyline", note: "Индивидуальные серверные IPv4 с выбором подсетей и протокола SOCKS5/HTTP" },
    { name: "SpaceProxy", note: "Индивидуальные IPv4 для Европы и США" },
    { name: "Proxy-Seller", note: "Серверные и ISP-прокси разных стран" },
    { name: "Webshare", note: "Зарубежный провайдер (требует зарубежную карту)" },
    { name: "Свой зарубежный VPS (VLESS Reality)", note: "Максимальная стабильность и свой чистый IP" },
  ] as MarketReferenceItem[],

  examples: [
    {
      label: "Самый частый формат в магазинах (IP:Порт:Логин:Пароль)",
      sample: "185.22.33.44:8000:user123:pass456",
      note: "IBR Proxy сам определит, это SOCKS5 или HTTP.",
    },
    {
      label: "Строка с протоколом SOCKS5 или HTTP",
      sample: "socks5://user123:pass456@185.22.33.44:8000",
      note: "Также поддерживаются http://, https:// и формат login:pass@ip:port.",
    },
    {
      label: "Ссылка-ключ со своего сервера (VLESS / Shadowsocks / Trojan)",
      sample: "vless://uuid@nl.example.com:443?security=reality&sni=...#NL",
      note: "Можно вставлять ссылки из Xray / 3x-ui / vless-setup целиком.",
    },
  ] as ProxyExampleFormat[],
};
