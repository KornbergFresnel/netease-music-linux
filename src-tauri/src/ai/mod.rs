//! AI 能力：
//! - [`llm`]：OpenAI 兼容的对话接口客户端与配置（服务地址、模型、密钥存系统钥匙串）。
//! - [`station`]：AI 推歌台，负责偏好初始化、候选歌曲召回、AI 选歌与反馈驱动的偏好演化。

pub mod llm;
pub mod station;

pub use llm::{LlmClient, LlmConfig, LlmConfigView};
pub use station::{
    AiStation, AiStationSnapshot, FeedbackKind, SeedSelection, StationHistoryItem, StationPick,
    TasteProfile,
};
