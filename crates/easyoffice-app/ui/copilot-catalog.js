// EasyOffice 코파일럿 공급자·모델 메타데이터 카탈로그(공식 엔드포인트 기본값, 컨텍스트 창 및 추론/고속 형제 모델 식별).

(function (host) {
  "use strict";

  const PROVIDERS = Object.freeze([
    Object.freeze({ id: "openai", label: "OpenAI", shortLabel: "OpenAI", defaultBaseUrl: "https://api.openai.com/v1", requiresKey: true, isLocal: false }),
    Object.freeze({ id: "anthropic", label: "Anthropic", shortLabel: "Anthropic", defaultBaseUrl: "https://api.anthropic.com/v1", requiresKey: true, isLocal: false }),
    Object.freeze({ id: "google", label: "Google", shortLabel: "Google", defaultBaseUrl: "https://generativelanguage.googleapis.com/v1beta", requiresKey: true, isLocal: false }),
    Object.freeze({ id: "deepseek", label: "DeepSeek", shortLabel: "DeepSeek", defaultBaseUrl: "https://api.deepseek.com", requiresKey: true, isLocal: false }),
    Object.freeze({ id: "openrouter", label: "OpenRouter", shortLabel: "OpenRouter", defaultBaseUrl: "https://openrouter.ai/api/v1", requiresKey: true, isLocal: false }),
    Object.freeze({ id: "mistral", label: "Mistral", shortLabel: "Mistral", defaultBaseUrl: "https://api.mistral.ai/v1", requiresKey: true, isLocal: false }),
    Object.freeze({ id: "groq", label: "Groq", shortLabel: "Groq", defaultBaseUrl: "https://api.groq.com/openai/v1", requiresKey: true, isLocal: false }),
    Object.freeze({ id: "xai", label: "xAI", shortLabel: "xAI", defaultBaseUrl: "https://api.x.ai/v1", requiresKey: true, isLocal: false }),
    Object.freeze({ id: "ollama", label: "Ollama (로컬)", shortLabel: "Ollama", defaultBaseUrl: "http://127.0.0.1:11434/v1", requiresKey: false, isLocal: true }),
    Object.freeze({ id: "lmstudio", label: "LM Studio (로컬)", shortLabel: "LM Studio", defaultBaseUrl: "http://127.0.0.1:1234/v1", requiresKey: false, isLocal: true }),
    Object.freeze({ id: "remote_https", label: "OpenAI 호환 HTTPS API", shortLabel: "호환 HTTPS", defaultBaseUrl: "", requiresKey: false, isLocal: false }),
    Object.freeze({ id: "local_http", label: "사용자 지정 로컬 서버 (127.0.0.1)", shortLabel: "로컬 서버", defaultBaseUrl: "", requiresKey: false, isLocal: true }),
  ]);

  const PROVIDER_MAP = new Map(PROVIDERS.map((p) => [p.id, p]));
  PROVIDER_MAP.set("custom", PROVIDER_MAP.get("remote_https"));

  const QUICK_PROVIDER_ITEMS = Object.freeze([
    Object.freeze({ kind: "openai", title: "OpenAI", subtitle: "api.openai.com" }),
    Object.freeze({ kind: "anthropic", title: "Anthropic", subtitle: "api.anthropic.com" }),
    Object.freeze({ kind: "google", title: "Google", subtitle: "generativelanguage.googleapis.com" }),
    Object.freeze({ kind: "deepseek", title: "DeepSeek", subtitle: "api.deepseek.com" }),
    Object.freeze({ kind: "openrouter", title: "OpenRouter", subtitle: "openrouter.ai" }),
    Object.freeze({ kind: "ollama", title: "Ollama (로컬)", subtitle: "127.0.0.1:11434" }),
    Object.freeze({ kind: "lmstudio", title: "LM Studio (로컬)", subtitle: "127.0.0.1:1234" }),
  ]);

  const DEFAULT_REASONING_EFFORT = "medium";
  const REASONING_EFFORTS = Object.freeze([
    Object.freeze({ value: "low", label: "낮음" }),
    Object.freeze({ value: "medium", label: "보통" }),
    Object.freeze({ value: "high", label: "높음" }),
  ]);
  const EFFORT_LABELS = Object.freeze({ low: "낮음", medium: "보통", high: "높음" });

  const REASONING_MODEL_RE = /(?:reason|thinking|r1|qwq|gpt-5|gpt-6|claude-3-7|claude-(?:sonnet|opus|haiku)-4|claude-[45]|gemini-(?:2\.5|3|4)|magistral|grok-3-mini|grok-4|qwen3|(?:^|\/)o[134])/i;
  const LIGHT_MODEL_RE = /(-mini\b|-nano\b|flash-lite|\bflash\b|-haiku\b|haiku|deepseek-chat|-small\b|-instant\b|ministral)/i;

  const FAST_SIBLING_PRIORITY = Object.freeze({
    openai: ["gpt-5-mini", "gpt-5-nano", "gpt-4.1-mini", "gpt-4.1-nano", "gpt-4o-mini", "o4-mini", "o3-mini", "-mini", "-nano"],
    anthropic: ["claude-haiku-4-5", "claude-3-5-haiku", "claude-3-haiku", "haiku"],
    google: ["gemini-2.5-flash-lite", "gemini-3-flash", "gemini-2.5-flash", "gemini-2.0-flash", "flash-lite", "flash"],
    deepseek: ["deepseek-chat"],
    xai: ["grok-3-mini", "grok-3-fast", "-mini", "-fast"],
    mistral: ["mistral-small-latest", "mistral-small", "ministral", "-small"],
  });

  const DEFAULT_CONTEXT_RULES = [
    [/gemini/, 1000000],
    [/claude|gpt-5|\bo[34]/, 200000],
    [/gpt-4o|gpt-4\.1|grok/, 128000],
    [/deepseek/, 64000],
  ];

  const getProvider = (kind) => PROVIDER_MAP.get(String(kind || "")) || null;

  function formatContextWindow(tokens) {
    const n = Number(tokens) || 0;
    if (n <= 0) return "";
    if (n >= 1000000) return Math.round(n / (n % 1048576 === 0 ? 1048576 : 1000000)) + "M";
    if (n % 1000 === 0) return Math.round(n / 1000) + "K";
    return Math.round(n / 1024) + "K";
  }

  function discoveredModelsFor(kind, discoveredMap) {
    const prov = getProvider(kind);
    if (!prov) return [];
    const live = discoveredMap?.get(prov.id);
    return Array.isArray(live) ? live : [];
  }

  function findModelInfo(kind, modelId, discoveredMap) {
    const id = String(modelId || "").trim();
    if (!kind || !id) return null;
    return discoveredModelsFor(kind, discoveredMap).find((m) => m.id === id) || null;
  }

  function inferReasoningSupport(modelId) {
    const lower = String(modelId || "").trim().toLowerCase();
    if (!lower || (lower.includes("flash-lite") && lower.includes("gemini-2.5"))) return false;
    return REASONING_MODEL_RE.test(lower);
  }

  function supportsReasoning(kind, modelId, discoveredMap) {
    if (!kind || !modelId) return false;
    const info = findModelInfo(kind, modelId, discoveredMap);
    if (info && typeof info.supportsReasoning === "boolean") return info.supportsReasoning;
    return inferReasoningSupport(modelId);
  }

  function formatButtonLabel(kind, modelId, effort, discoveredMap) {
    if (!kind || !modelId) return "모델 선택";
    const info = findModelInfo(kind, modelId, discoveredMap);
    const base = info ? info.name : modelId;
    return supportsReasoning(kind, modelId, discoveredMap) && effort && EFFORT_LABELS[effort]
      ? `${base} · ${EFFORT_LABELS[effort]}`
      : base;
  }

  function findFastSiblingModel(kind, modelId, discoveredMap) {
    const id = String(modelId || "").trim();
    if (!kind || !id || LIGHT_MODEL_RE.test(id)) return null;
    const list = discoveredModelsFor(kind, discoveredMap).filter((m) => m?.id && m.id !== id);
    if (list.length === 0) return null;
    const lower = id.toLowerCase(), slash = lower.indexOf("/");
    const vendorPrefix = kind === "openrouter" && slash > 0 ? lower.slice(0, slash + 1) : "";
    const pool = vendorPrefix ? list.filter((m) => String(m.id || "").toLowerCase().startsWith(vendorPrefix)) : list;
    const scoped = pool.length > 0 ? pool : list;
    const vendorGuess = vendorPrefix ? vendorPrefix.slice(0, -1).replace("x-ai", "xai") : kind;
    const priority = FAST_SIBLING_PRIORITY[vendorGuess] || [];
    for (const pat of priority) {
      const hit = scoped.find((m) => String(m.id || "").toLowerCase().includes(pat));
      if (hit) return hit.id;
    }
    return scoped.find((m) => LIGHT_MODEL_RE.test(String(m.id || "")))?.id || null;
  }

  function getModelContextWindow(kind, modelId, discoveredMap) {
    const info = findModelInfo(kind, modelId, discoveredMap);
    if (info && Number(info.contextWindow) > 0) return Number(info.contextWindow);
    const lower = String(modelId || "").trim().toLowerCase();
    if (!lower) return 0;
    const match = DEFAULT_CONTEXT_RULES.find(([rx]) => rx.test(lower));
    return match ? match[1] : 0;
  }

  host.__EASYOFFICE_COPILOT_CATALOG__ = Object.freeze({
    PROVIDERS,
    QUICK_PROVIDER_ITEMS,
    DEFAULT_REASONING_EFFORT,
    REASONING_EFFORTS,
    EFFORT_LABELS,
    getProvider,
    formatContextWindow,
    discoveredModelsFor,
    findModelInfo,
    findFastSiblingModel,
    supportsReasoning,
    formatButtonLabel,
    getModelContextWindow,
  });
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
