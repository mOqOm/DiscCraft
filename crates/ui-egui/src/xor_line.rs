//! The line of a dragged pick whip or flowchart link, drawn over what is under it as Encore's is (M6.1311).
//!
//! Encore draws these lines straight onto the screen by XOR-ing what is under them with orange (#FF9933): yellow-green
//! (191, 217, 115) on its grey 64, orange on black, blue on white, purple on a light picture. A graphics card's blending
//! cannot XOR, and egui cannot read what it has drawn, so the window's renderer (wgpu) blends the line with what is
//! under it, channel by channel, as `line · (1 − under) + constant · under`: a straight line from `line` over black to
//! `constant` over white. [`LINE`] and [`CONSTANT`] are chosen so that it is Encore's colour exactly on Encore's grey 64
//! (and on DiscCraft's panels, 60, nearly so) and on white, and changes with the ground in between as Encore's does
//! (yellow over black, where Encore's is orange). Without wgpu (another renderer, the tests) the line is the colour it
//! has on the grey 64.

use eframe::egui_wgpu::{self, CallbackResources, CallbackTrait, ScreenDescriptor};
use eframe::wgpu;
use egui::{Color32, Context, Id, Painter, Pos2, Rect, Shape, Stroke};

/// The line's own colour: what it is over black.
const LINE: [u8; 3] = [255, 255, 85];
/// The blend constant: the line's colour over white (Encore's: white XOR #FF9933).
const CONSTANT: [u8; 3] = [0, 102, 204];

/// The width of the line (Encore's: 3 pixels).
pub(crate) const WIDTH: f32 = 3.0;

/// The line's colour over `under`, as the renderer blends it (and the colour of the line without wgpu, over the grey
/// 64).
pub(crate) fn over(under: Color32) -> Color32 {
    let blend = |line: u8, constant: u8, under: u8| {
        let under = u32::from(under);
        let mixed = u32::from(line) * (255 - under) + u32::from(constant) * under;
        u8::try_from((mixed + 127) / 255).unwrap_or(u8::MAX)
    };
    crate::theme::rgb(
        blend(LINE[0], CONSTANT[0], under.r()),
        blend(LINE[1], CONSTANT[1], under.g()),
        blend(LINE[2], CONSTANT[2], under.b()),
    )
}

/// The colour of the line where the renderer cannot blend it: over Encore's grey 64.
fn plain() -> Color32 {
    over(crate::theme::gray(64))
}

/// What the window draws into, noted when DiscCraft starts on wgpu ([`XorLines::install`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Target {
    format: wgpu::TextureFormat,
    samples: u32,
    depth: Option<wgpu::TextureFormat>,
}

fn target_id() -> Id {
    Id::unique("disccraft_xor_line_target")
}

/// How the window's renderer draws, taken from eframe's options before they go to `run_native`, so that the line's
/// pipeline matches its render pass.
#[derive(Clone, Copy, Debug)]
pub struct XorLines {
    samples: u16,
    depth: Option<wgpu::TextureFormat>,
}

impl XorLines {
    /// The renderer `options` set up.
    pub fn for_options(options: &eframe::NativeOptions) -> Self {
        Self {
            samples: options.multisampling,
            depth: egui_wgpu::depth_format_from_bits(options.depth_buffer, options.stencil_buffer),
        }
    }

    /// Let the lines be blended with what is under them when the window is drawn with wgpu (call once, as the app is
    /// created).
    pub fn install(self, cc: &eframe::CreationContext<'_>) {
        let Some(state) = cc.wgpu_render_state.as_ref() else {
            return;
        };
        let target = Target {
            format: state.target_format,
            samples: u32::from(self.samples.max(1)),
            depth: self.depth,
        };
        cc.egui_ctx
            .data_mut(|data| data.insert_temp(target_id(), target));
    }
}

/// Draw the line from `from` to `to` with `painter` (a layer above every panel): blended with what is under it when
/// the renderer can, else in [`plain`]. Nothing for a line shorter than a point.
pub(crate) fn draw(ctx: &Context, painter: &Painter, from: Pos2, to: Pos2) {
    let along = to - from;
    let length = along.length();
    if !length.is_finite() || length < 1.0 {
        return;
    }
    let target = ctx.data(|data| data.get_temp::<Target>(target_id()));
    let screen = ctx.content_rect();
    match target {
        Some(target) if screen.width() > 0.0 && screen.height() > 0.0 => {
            let side = along.rot90() / length * (WIDTH / 2.0);
            let corners = [from + side, from - side, to + side, to - side]
                .map(|corner| device_point(screen, corner));
            let _ = painter.add(Shape::Callback(egui_wgpu::Callback::new_paint_callback(
                screen,
                XorLine { corners, target },
            )));
        }
        _ => {
            painter.line_segment([from, to], Stroke::new(WIDTH, plain()));
        }
    }
}

/// `point` in the render pass's coordinates over `screen` (−1 to 1, up).
fn device_point(screen: Rect, point: Pos2) -> [f32; 2] {
    [
        (point.x - screen.min.x) / screen.width() * 2.0 - 1.0,
        1.0 - (point.y - screen.min.y) / screen.height() * 2.0,
    ]
}

/// One line for the renderer: its four corners (a strip of two triangles).
struct XorLine {
    corners: [[f32; 2]; 4],
    target: Target,
}

impl XorLine {
    /// The uniform: the corners, then the line's colour.
    fn uniform(&self) -> Vec<u8> {
        let colour = LINE.map(|channel| f32::from(channel) / 255.0);
        self.corners
            .iter()
            .flatten()
            .chain(colour.iter())
            .chain(std::iter::once(&1.0))
            .flat_map(|value| value.to_le_bytes())
            .collect()
    }
}

/// The size of the uniform: four corners and a colour.
const UNIFORM_SIZE: u64 = 12 * 4;

/// The line's pipeline, made once for the window's target.
struct Gpu {
    target: Target,
    pipeline: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

const SHADER: &str = r"
struct Line {
    ab: vec4<f32>,
    cd: vec4<f32>,
    colour: vec4<f32>,
};
@group(0) @binding(0) var<uniform> line: Line;

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    var point: vec2<f32>;
    switch index {
        case 0u: { point = line.ab.xy; }
        case 1u: { point = line.ab.zw; }
        case 2u: { point = line.cd.xy; }
        default: { point = line.cd.zw; }
    }
    return vec4<f32>(point, 0.0, 1.0);
}

@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return line.colour;
}
";

impl Gpu {
    fn new(device: &wgpu::Device, target: Target) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("disccraft_xor_line"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("disccraft_xor_line"),
            size: UNIFORM_SIZE,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("disccraft_xor_line"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: std::num::NonZeroU64::new(UNIFORM_SIZE),
                },
                count: None,
            }],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("disccraft_xor_line"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("disccraft_xor_line"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("disccraft_xor_line"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..wgpu::PrimitiveState::default()
            },
            depth_stencil: target.depth.map(|format| wgpu::DepthStencilState {
                format,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: target.samples,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target.format,
                    // line · (1 − under) + constant · under; the window's alpha stays.
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::OneMinusDst,
                            dst_factor: wgpu::BlendFactor::Constant,
                            operation: wgpu::BlendOperation::Add,
                        },
                        alpha: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::Zero,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Add,
                        },
                    }),
                    write_mask: wgpu::ColorWrites::COLOR,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            multiview_mask: None,
            cache: None,
        });
        Self {
            target,
            pipeline,
            uniform,
            bind_group,
        }
    }
}

impl CallbackTrait for XorLine {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen: &ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        // Made on the first line, and again if the window's renderer was made again (a lost device) for another target.
        if resources
            .get::<Gpu>()
            .is_none_or(|gpu| gpu.target != self.target)
        {
            let _ = resources.insert(Gpu::new(device, self.target));
        }
        // One uniform: one line a frame (one drag at a time).
        if let Some(gpu) = resources.get::<Gpu>() {
            queue.write_buffer(&gpu.uniform, 0, &self.uniform());
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        render_pass: &mut wgpu::RenderPass<'static>,
        resources: &CallbackResources,
    ) {
        let Some(gpu) = resources.get::<Gpu>() else {
            return;
        };
        let [r, g, b] = CONSTANT.map(|channel| f64::from(channel) / 255.0);
        render_pass.set_pipeline(&gpu.pipeline);
        render_pass.set_bind_group(0, &gpu.bind_group, &[]);
        render_pass.set_blend_constant(wgpu::Color { r, g, b, a: 0.0 });
        render_pass.draw(0..4, 0..1);
    }
}

#[cfg(test)]
mod tests {
    use super::{CONSTANT, LINE, over};
    use crate::theme::{gray, rgb};

    /// Encore's colour: what is under the line XOR #FF9933.
    fn xor(under: u8) -> egui::Color32 {
        rgb(under ^ 0xFF, under ^ 0x99, under ^ 0x33)
    }

    /// M6.1311: the line is Encore's colour on Encore's grey 64 and on white, and nearly so on DiscCraft's panels
    /// (60); over black it is yellow (Encore's orange cannot be had with the grey's yellow-green from one blend).
    #[test]
    fn the_line_is_encores_xor_on_its_grey_and_on_white() {
        assert_eq!(over(gray(64)), xor(64));
        assert_eq!(over(gray(64)), rgb(191, 217, 115));
        assert_eq!(over(gray(255)), xor(255));
        let panel = over(gray(60));
        let encore = rgb(191, 217, 115);
        for (ours, theirs) in [
            (panel.r(), encore.r()),
            (panel.g(), encore.g()),
            (panel.b(), encore.b()),
        ] {
            assert!(ours.abs_diff(theirs) <= 4, "{panel:?}");
        }
        assert_eq!(over(gray(0)), rgb(LINE[0], LINE[1], LINE[2]));
        assert_eq!(over(gray(255)), rgb(CONSTANT[0], CONSTANT[1], CONSTANT[2]));
        // The light theme's panels (242): blue, as Encore's XOR.
        let light = over(gray(242));
        let theirs = xor(242);
        for (ours, theirs) in [
            (light.r(), theirs.r()),
            (light.g(), theirs.g()),
            (light.b(), theirs.b()),
        ] {
            assert!(ours.abs_diff(theirs) <= 6, "{light:?}");
        }
    }
}
