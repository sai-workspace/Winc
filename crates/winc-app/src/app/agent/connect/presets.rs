//! 【Winc Agent】【Magpie 风格本地供应商预设目录】按「本机服务 / 模型厂商 / 聚合中转」三类
//! 组织常用本地与云端模型供应商预设，并提供 Key 展示状态与分类归属判定。

use winc_agent::kernel::discovery::ProtocolChoice;
use winc_agent::provider_store::{LocalProviderRecord, is_local_server_url, mask_api_key};

/// 供应商来源分类（对应 Magpie `KindLocal` / `KindVendor` / `KindRelay` / 自定义）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProviderKind {
    /// 本机或局域网自托管推理服务（Ollama / LM Studio / oMLX / llama.cpp 等）
    Local,
    /// 模型官方直连 API（OpenAI / Anthropic / Gemini / `DeepSeek` 等）
    Vendor,
    /// 聚合中转与多厂商网关（`OpenRouter` / `SiliconFlow` / `AiHubMix` / Together 等）
    Relay,
    /// 用户手写地址的自定义兼容服务
    Custom,
}

impl ProviderKind {
    /// 返回用于列表行徽标的紧凑分类短词。
    pub(crate) const fn badge(self) -> &'static str {
        match self {
            Self::Local => "本机",
            Self::Vendor => "厂商",
            Self::Relay => "中转",
            Self::Custom => "自建",
        }
    }

    /// 返回预设网格分组标题与一句话说明。
    pub(crate) const fn section_meta(self) -> (&'static str, &'static str) {
        match self {
            Self::Local => ("本机服务", "本地运行，默认无需 API Key"),
            Self::Vendor => ("模型厂商", "厂商官方直连接口"),
            Self::Relay => ("聚合中转", "一把密钥接入多家模型"),
            Self::Custom => ("自定义", "任意 OpenAI / Anthropic / Gemini 兼容服务"),
        }
    }
}

/// 单条 Magpie 风格静态供应商预设定义。
#[derive(Debug, Clone, Copy)]
pub(crate) struct ProviderPresetSpec {
    pub(crate) id: &'static str,
    pub(crate) name: &'static str,
    pub(crate) short_tag: &'static str,
    pub(crate) kind: ProviderKind,
    pub(crate) base_url: &'static str,
    pub(crate) protocol: ProtocolChoice,
    pub(crate) env_hint: &'static str,
    pub(crate) no_key: bool,
    pub(crate) note: &'static str,
}

/// Magpie 风格 Key 状态胶囊分类（对应 `.key.on` / `.key.free` / `.key.none`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum KeyPillStatus {
    /// 已配置 Key（展示脱敏串或 `$ENV_VAR`）
    Set(String),
    /// 本机服务免密钥
    NoKey,
    /// 远程厂商尚未配置 Key
    Missing,
}

/// 全部内置供应商预设列表（分组顺序：本机服务 -> 模型厂商 -> 聚合中转）。
pub(crate) const PROVIDER_PRESETS: &[ProviderPresetSpec] = &[
    // 1. 本机服务（On this machine）
    ProviderPresetSpec {
        id: "ollama",
        name: "Ollama",
        short_tag: "OL",
        kind: ProviderKind::Local,
        base_url: "http://localhost:11434/v1",
        protocol: ProtocolChoice::OpenAiCompletions,
        env_hint: "",
        no_key: true,
        note: "本机模型服务，默认端口 11434",
    },
    ProviderPresetSpec {
        id: "lmstudio",
        name: "LM Studio",
        short_tag: "LM",
        kind: ProviderKind::Local,
        base_url: "http://localhost:1234/v1",
        protocol: ProtocolChoice::OpenAiCompletions,
        env_hint: "",
        no_key: true,
        note: "本机推理服务，默认端口 1234",
    },
    ProviderPresetSpec {
        id: "omlx",
        name: "oMLX",
        short_tag: "MX",
        kind: ProviderKind::Local,
        base_url: "http://localhost:8000/v1",
        protocol: ProtocolChoice::OpenAiCompletions,
        env_hint: "",
        no_key: true,
        note: "Apple Silicon 本机服务，默认端口 8000",
    },
    ProviderPresetSpec {
        id: "llamacpp",
        name: "llama.cpp",
        short_tag: "LL",
        kind: ProviderKind::Local,
        base_url: "http://localhost:9931/v1",
        protocol: ProtocolChoice::OpenAiCompletions,
        env_hint: "",
        no_key: true,
        note: "llama-server，默认端口 9931（旧版 8080）",
    },
    ProviderPresetSpec {
        id: "mlx-serve",
        name: "MLX-Serve",
        short_tag: "MS",
        kind: ProviderKind::Local,
        base_url: "http://localhost:11234/v1",
        protocol: ProtocolChoice::OpenAiCompletions,
        env_hint: "",
        no_key: true,
        note: "MLX 本机服务，默认端口 11234",
    },
    ProviderPresetSpec {
        id: "gpustack",
        name: "GPUStack",
        short_tag: "GS",
        kind: ProviderKind::Local,
        base_url: "http://localhost/v1",
        protocol: ProtocolChoice::OpenAiCompletions,
        env_hint: "",
        no_key: false,
        note: "自托管集群服务，按需填端口与 Key",
    },
    // 2. 模型厂商（Vendors）
    ProviderPresetSpec {
        id: "openai",
        name: "OpenAI",
        short_tag: "OA",
        kind: ProviderKind::Vendor,
        base_url: "https://api.openai.com/v1",
        protocol: ProtocolChoice::OpenAiResponses,
        env_hint: "$OPENAI_API_KEY",
        no_key: false,
        note: "GPT / o 系列 · Responses API",
    },
    ProviderPresetSpec {
        id: "anthropic",
        name: "Anthropic",
        short_tag: "CL",
        kind: ProviderKind::Vendor,
        base_url: "https://api.anthropic.com",
        protocol: ProtocolChoice::AnthropicMessages,
        env_hint: "$ANTHROPIC_API_KEY",
        no_key: false,
        note: "Claude 系列 · Extended Thinking",
    },
    ProviderPresetSpec {
        id: "google",
        name: "Google Gemini",
        short_tag: "GM",
        kind: ProviderKind::Vendor,
        base_url: "https://generativelanguage.googleapis.com/v1beta",
        protocol: ProtocolChoice::GoogleGenerativeAi,
        env_hint: "$GEMINI_API_KEY",
        no_key: false,
        note: "Gemini 原生接口",
    },
    ProviderPresetSpec {
        id: "deepseek",
        name: "DeepSeek",
        short_tag: "DS",
        kind: ProviderKind::Vendor,
        base_url: "https://api.deepseek.com/v1",
        protocol: ProtocolChoice::OpenAiCompletions,
        env_hint: "$DEEPSEEK_API_KEY",
        no_key: false,
        note: "deepseek-chat / deepseek-reasoner",
    },
    ProviderPresetSpec {
        id: "xai",
        name: "xAI (Grok)",
        short_tag: "XA",
        kind: ProviderKind::Vendor,
        base_url: "https://api.x.ai/v1",
        protocol: ProtocolChoice::OpenAiCompletions,
        env_hint: "$XAI_API_KEY",
        no_key: false,
        note: "Grok API 官方直连",
    },
    ProviderPresetSpec {
        id: "moonshot",
        name: "Kimi (Moonshot)",
        short_tag: "KM",
        kind: ProviderKind::Vendor,
        base_url: "https://api.moonshot.cn/v1",
        protocol: ProtocolChoice::OpenAiCompletions,
        env_hint: "$MOONSHOT_API_KEY",
        no_key: false,
        note: "Kimi 系列直连接口",
    },
    ProviderPresetSpec {
        id: "zhipu",
        name: "Zhipu GLM",
        short_tag: "ZP",
        kind: ProviderKind::Vendor,
        base_url: "https://open.bigmodel.cn/api/paas/v4",
        protocol: ProtocolChoice::OpenAiCompletions,
        env_hint: "$ZHIPU_API_KEY",
        no_key: false,
        note: "智谱开放平台 GLM 系列",
    },
    ProviderPresetSpec {
        id: "minimax",
        name: "MiniMax",
        short_tag: "MM",
        kind: ProviderKind::Vendor,
        base_url: "https://api.minimax.chat/v1",
        protocol: ProtocolChoice::OpenAiCompletions,
        env_hint: "$MINIMAX_API_KEY",
        no_key: false,
        note: "MiniMax 开放平台",
    },
    ProviderPresetSpec {
        id: "qwen",
        name: "Qwen (DashScope)",
        short_tag: "QW",
        kind: ProviderKind::Vendor,
        base_url: "https://dashscope.aliyuncs.com/compatible-mode/v1",
        protocol: ProtocolChoice::OpenAiCompletions,
        env_hint: "$DASHSCOPE_API_KEY",
        no_key: false,
        note: "阿里云百炼兼容模式",
    },
    ProviderPresetSpec {
        id: "volcengine",
        name: "Volcengine Ark",
        short_tag: "VA",
        kind: ProviderKind::Vendor,
        base_url: "https://ark.cn-beijing.volces.com/api/v3",
        protocol: ProtocolChoice::OpenAiCompletions,
        env_hint: "$ARK_API_KEY",
        no_key: false,
        note: "火山方舟推理接口",
    },
    // 3. 聚合中转（Relays）
    ProviderPresetSpec {
        id: "openrouter",
        name: "OpenRouter",
        short_tag: "OR",
        kind: ProviderKind::Relay,
        base_url: "https://openrouter.ai/api/v1",
        protocol: ProtocolChoice::Auto,
        env_hint: "$OPENROUTER_API_KEY",
        no_key: false,
        note: "聚合多厂商模型统一网关",
    },
    ProviderPresetSpec {
        id: "siliconflow",
        name: "SiliconFlow",
        short_tag: "SF",
        kind: ProviderKind::Relay,
        base_url: "https://api.siliconflow.cn/v1",
        protocol: ProtocolChoice::OpenAiCompletions,
        env_hint: "$SILICONFLOW_API_KEY",
        no_key: false,
        note: "硅基流动推理网关",
    },
    ProviderPresetSpec {
        id: "aihubmix",
        name: "AiHubMix",
        short_tag: "AH",
        kind: ProviderKind::Relay,
        base_url: "https://aihubmix.com/v1",
        protocol: ProtocolChoice::Auto,
        env_hint: "$AIHUBMIX_API_KEY",
        no_key: false,
        note: "多协议聚合中转",
    },
    ProviderPresetSpec {
        id: "together",
        name: "Together AI",
        short_tag: "TG",
        kind: ProviderKind::Relay,
        base_url: "https://api.together.xyz/v1",
        protocol: ProtocolChoice::OpenAiCompletions,
        env_hint: "$TOGETHER_API_KEY",
        no_key: false,
        note: "开源大模型托管推理",
    },
];

/// 按供应商 ID 查找匹配的静态预设元数据。
///
/// 参数:
/// - `provider_id`: 供应商 ID（大小写不敏感）
///
/// 返回:
/// - 命中预设时返回 `Some(&ProviderPresetSpec)`
pub(crate) fn find_preset_by_id(provider_id: &str) -> Option<&'static ProviderPresetSpec> {
    PROVIDER_PRESETS
        .iter()
        .find(|p| p.id.eq_ignore_ascii_case(provider_id.trim()))
}

/// 推断已配置本地供应商的展示分类与短标识（优先匹配预设，其次按地址判断本机服务）。
///
/// 参数:
/// - `rec`: 已配置供应商记录
///
/// 返回:
/// - `(ProviderKind, 显示名称, 2 字符短徽标)`
pub(crate) fn classify_provider_record(rec: &LocalProviderRecord) -> (ProviderKind, String, String) {
    if let Some(preset) = find_preset_by_id(&rec.id) {
        return (
            preset.kind,
            preset.name.to_owned(),
            preset.short_tag.to_owned(),
        );
    }
    let kind = if is_local_server_url(&rec.base_url) {
        ProviderKind::Local
    } else {
        ProviderKind::Custom
    };
    let tag: String = rec
        .id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(2)
        .collect::<String>()
        .to_ascii_uppercase();
    let tag = if tag.is_empty() { "AI".into() } else { tag };
    (kind, rec.id.clone(), tag)
}

/// 计算单条本地供应商在列表右侧展示的 Magpie 风格 Key 状态胶囊。
///
/// 参数:
/// - `rec`: 已配置供应商记录
///
/// 返回:
/// - 对应状态枚举 [`KeyPillStatus`]
pub(crate) fn key_pill_status(rec: &LocalProviderRecord) -> KeyPillStatus {
    let trimmed = rec.api_key.trim();
    if !trimmed.is_empty() {
        return KeyPillStatus::Set(mask_api_key(trimmed));
    }
    let preset_no_key = find_preset_by_id(&rec.id).is_some_and(|p| p.no_key);
    if preset_no_key || is_local_server_url(&rec.base_url) {
        KeyPillStatus::NoKey
    } else {
        KeyPillStatus::Missing
    }
}

/// 将 `ProtocolChoice` 映射为 Magpie 分段按钮上展示的紧凑协议短名。
///
/// 参数:
/// - `protocol`: 协议选项
///
/// 返回:
/// - 简短分段标签文本
pub(crate) const fn protocol_short_label(protocol: ProtocolChoice) -> &'static str {
    match protocol {
        ProtocolChoice::Auto => "自动",
        ProtocolChoice::OpenAiCompletions => "Chat",
        ProtocolChoice::OpenAiResponses => "Responses",
        ProtocolChoice::AnthropicMessages => "Anthropic",
        ProtocolChoice::GoogleGenerativeAi => "Gemini",
    }
}
