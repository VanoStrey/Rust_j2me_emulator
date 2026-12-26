//! Mobile 3D Graphics (JSR-184 M3G) & MascotCapsule v3 software rendering engine.

pub mod math;
pub mod rasterizer;

pub use math::Mat4;
pub use rasterizer::{
    FogParams, MascotActionTable, MascotFigure, MascotGraphics3D, MascotUtil3D, SoftwareRenderer3D,
    Vertex3D, ViewportRect,
};
