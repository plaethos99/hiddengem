pub mod config;
pub mod cursor;
pub mod filter;
pub mod platform;

pub use config::{AppConfig, CursorMode, VisibilityMode};
pub use cursor::{CursorRenderState, SmartCursorEngine};
pub use filter::{FilterResult, HiddenWindowCycler, WindowFilter};
pub use platform::{CaptureBackend, CursorSample, MonitorInfo, Point, Rect, WindowInfo};
