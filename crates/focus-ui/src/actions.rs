//! The vocabulary between the UI and the application shell.

/// Requests the UI makes of the shell. The UI performs no I/O itself; the shell executes these.
#[derive(Debug, Clone, PartialEq)]
pub enum UiAction {
    /// Switch between borderless fullscreen and the windowed fallback.
    ToggleFullscreen,
    /// Enter (`true`) or leave (`false`) fullscreen explicitly.
    SetFullscreen(bool),
    /// The configuration was edited; the shell should persist it (debounced) and re-plan repaints.
    ConfigChanged,
    /// Change timers (the shell executes it against the timer engine).
    Timer(focus_core::TimerCommand),
    /// Change the stopwatch.
    Stopwatch(focus_core::StopwatchCommand),
    /// Change focus mode (the shell executes it against the focus engine).
    Focus(focus_core::FocusCommand),
    /// Quit the application.
    Quit,
}

/// Diagnostic information the shell supplies for display (never used for timekeeping).
#[derive(Debug, Clone, PartialEq)]
pub struct RenderInfo {
    /// Smoothed frames per second actually being presented.
    pub fps: f32,
    /// Smoothed time between frames in milliseconds.
    pub frame_ms: f32,
    /// The repaint rate the performance governor is currently aiming for.
    pub target_fps: f32,
    /// GPU adapter name, e.g. `NVIDIA GeForce RTX 4070`.
    pub adapter: String,
    /// Graphics backend, e.g. `Dx12`, `Vulkan`.
    pub backend: String,
    /// Whether the shader runs at full quality (`false` in the Ambient profile).
    pub full_quality: bool,
}

impl Default for RenderInfo {
    fn default() -> Self {
        Self {
            fps: 0.0,
            frame_ms: 0.0,
            target_fps: 60.0,
            adapter: "unknown".to_owned(),
            backend: "unknown".to_owned(),
            full_quality: true,
        }
    }
}
