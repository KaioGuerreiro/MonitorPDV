pub mod renderer;

pub use egui_wgpu;
pub use egui_wgpu::wgpu;
pub use renderer::{
    compute_fit_uniforms, QuadUniforms, SharedVideoRegistry, VideoGpuRegistry, VideoPaintCallback,
};
