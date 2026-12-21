//! 暴露给前端的 Tauri Commands（通过 `invoke` 调用）。

pub mod ai;
pub mod app;
pub mod cache;
pub mod deeplink;
pub mod local_music;
pub mod ncm;
pub mod player;
pub mod proxy;
pub mod settings;

pub use ai::*;
pub use app::*;
pub use cache::*;
pub use deeplink::*;
pub use local_music::*;
pub use ncm::*;
pub use player::*;
pub use proxy::*;
pub use settings::*;
