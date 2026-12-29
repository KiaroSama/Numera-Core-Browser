//! Exact WGSL GPU port of `Numera Browser/dashboard/rust/theme_sweep.rs` Glimm silver sweep.
//! Uploads the single captured previous-theme frame as a `wgpu::Texture` and composites
//! the live silver crest & wake in one fullscreen pass with zero dual widget-tree redraw.

use std::sync::Arc;

use iced::{
    Rectangle,
    mouse::Cursor,
    wgpu,
    widget::shader::{self, Program},
};

use crate::theme_sweep::CapturedFrame;

/// Exact Glimm 0.4.1 silver palette WGSL shader ported from `theme_sweep.rs`.
const SWEEP_WGSL: &str = r#"
struct Uniforms {
    resolution: vec2<f32>,
    direction: f32,
    brightness: f32,
    progress: f32,
    seconds: f32,
    cut: f32,
    mode: f32,
};

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var old_tex: texture_2d<f32>;
@group(0) @binding(2) var old_samp: sampler;

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> @builtin(position) vec4<f32> {
    var pos = array<vec2<f32>, 4>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 1.0, -1.0),
        vec2<f32>(-1.0,  1.0),
        vec2<f32>( 1.0,  1.0),
    );
    return vec4<f32>(pos[vid], 0.0, 1.0);
}

fn silver(t: f32) -> vec3<f32> {
    return vec3<f32>(0.74, 0.75, 0.78) + 0.24 * cos(6.2831853 * (vec3<f32>(t) + vec3<f32>(0.0, 0.02, 0.05)));
}

@fragment
fn fs_main(@builtin(position) frag: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = vec2<f32>(frag.x / max(u.resolution.x, 1.0), frag.y / max(u.resolution.y, 1.0));
    if (u.mode > 0.5) {
        // Close fade mode: progress = alpha, seconds = scale, cut = y_offset.
        let centered = (uv - vec2<f32>(0.5, 0.5)) / max(u.seconds, 0.5) + vec2<f32>(0.5, 0.5);
        let sample_uv = vec2<f32>(centered.x, centered.y - u.cut);
        if (sample_uv.x < 0.0 || sample_uv.x > 1.0 || sample_uv.y < 0.0 || sample_uv.y > 1.0) {
            return vec4<f32>(0.0, 0.0, 0.0, 0.0);
        }
        let px = textureSample(old_tex, old_samp, sample_uv);
        let out_a = clamp(px.a * u.progress, 0.0, 1.0);
        return vec4<f32>(px.rgb * out_a, out_a);
    }
    let old_sample = textureSample(old_tex, old_samp, uv);

    // Match exact CSS clip cut direction:
    // direction = -1.0 (Dark->Light RTL): right side reveals live new view, left keeps old frame.
    // direction =  1.0 (Light->Dark LTR): left side reveals live new view, right keeps old frame.
    var keep_old = 0.0;
    if (u.direction < 0.0) {
        keep_old = select(0.0, 1.0, uv.x < (1.0 - u.cut));
    } else {
        keep_old = select(0.0, 1.0, uv.x > u.cut);
    }

    let center = 0.5 + u.direction * (1.4 * u.progress - 0.7);
    let wave = sin(uv.y * 4.2 + u.seconds * 0.08 + 0.3) * 0.0016;
    let d = uv.x - center - wave;
    let band = exp(-d * d * 14.0);
    let normal = normalize(vec3<f32>(5.04 * d * band, 0.0, 1.0));
    let behind = max(-d * u.direction, 0.0);
    let wake = smoothstep(0.0, 0.08, behind) * (1.0 - smoothstep(0.12, 0.65, behind)) * 0.10;
    let focus = 4.0 * u.progress * (1.0 - u.progress);
    let halo = exp(-d * d * 2.5) * 0.05 * focus;
    let intensity = clamp(max(band, wake) + halo * (1.0 - band), 0.0, 1.0);
    let ripple = sin(uv.y * 12.0 + uv.x * 3.0 + u.seconds * 0.40) * 0.015;
    let t = normal.x * 0.12 + uv.x * 0.90 + uv.y * 0.16 + ripple + 0.08 + u.seconds * 0.04;
    let color = (silver(t) * 0.50 + silver(t - 0.18) * 0.25 + silver(t + 0.18) * 0.25) * u.brightness;
    let half_light = normalize(normalize(vec3<f32>(0.35, 0.55, 0.9)) + vec3<f32>(0.0, 0.0, 1.0));
    let fresnel = pow(1.0 - clamp(normal.z, 0.0, 1.0), 3.0);
    let specular = pow(clamp(dot(normal, half_light), 0.0, 1.0), 80.0);
    let visibility = mix(0.2, 1.0, focus);
    let body = intensity * visibility;
    let highlight = band * visibility * 0.55;
    let light = (color * fresnel * 0.55 + vec3<f32>(specular) * 1.1) * highlight;
    let shimmer_rgb = color * body + light;
    let shimmer_a = clamp(body + (fresnel * 0.4 + specular * 0.9) * highlight, 0.0, 1.0);

    // Composite shimmer directly over old_sample (if un-swept) or transparent (revealing new live view).
    let base_a = keep_old;
    let base_rgb = old_sample.rgb * keep_old;
    let out_a = shimmer_a + base_a * (1.0 - shimmer_a);
    let out_rgb = shimmer_rgb + base_rgb * (1.0 - shimmer_a);
    return vec4<f32>(out_rgb, out_a);
}
"#;

#[derive(Debug, Clone)]
pub struct GlimmSweepProgram {
    pub frame: CapturedFrame,
    pub from_dark: bool,
    pub progress: f32,
    pub seconds: f32,
    pub cut: f32,
    pub close_fade: bool,
}

impl GlimmSweepProgram {
    /// Reuse the compiled Glimm GPU pipeline for the smooth close fade-out pass.
    #[must_use]
    pub fn close_fade(frame: CapturedFrame, alpha: f32, scale: f32, y_offset: f32) -> Self {
        Self {
            frame,
            from_dark: true,
            progress: alpha,
            seconds: scale,
            cut: y_offset,
            close_fade: true,
        }
    }
}

impl<Message> Program<Message> for GlimmSweepProgram {
    type State = ();
    type Primitive = GlimmSweepPrimitive;

    fn draw(&self, _state: &Self::State, _cursor: Cursor, _bounds: Rectangle) -> Self::Primitive {
        GlimmSweepPrimitive {
            frame_id: self.frame.id,
            rgba: Arc::clone(&self.frame.rgba),
            tex_width: self.frame.width,
            tex_height: self.frame.height,
            from_dark: self.from_dark,
            progress: self.progress,
            seconds: self.seconds,
            cut: self.cut,
            close_fade: self.close_fade,
        }
    }
}

#[derive(Debug)]
pub struct GlimmSweepPrimitive {
    frame_id: u64,
    rgba: Arc<[u8]>,
    tex_width: u32,
    tex_height: u32,
    from_dark: bool,
    progress: f32,
    seconds: f32,
    cut: f32,
    close_fade: bool,
}

pub struct GlimmSweepPipeline {
    pipeline: wgpu::RenderPipeline,
    uniform_buf: wgpu::Buffer,
    bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    target_is_srgb: bool,
    uploaded_id: u64,
    bind_group: Option<wgpu::BindGroup>,
}

impl std::fmt::Debug for GlimmSweepPipeline {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GlimmSweepPipeline")
            .field("uploaded_id", &self.uploaded_id)
            .finish_non_exhaustive()
    }
}

impl shader::Pipeline for GlimmSweepPipeline {
    fn new(device: &wgpu::Device, _queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("numera-glimm-sweep-wgsl"),
            source: wgpu::ShaderSource::Wgsl(SWEEP_WGSL.into()),
        });
        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("numera-glimm-uniforms"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("numera-glimm-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("numera-glimm-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("numera-glimm-pl"),
            bind_group_layouts: &[&bind_group_layout],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("numera-glimm-rp"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            multiview: None,
            cache: None,
        });
        Self {
            pipeline,
            uniform_buf,
            bind_group_layout,
            sampler,
            target_is_srgb: format.is_srgb(),
            uploaded_id: 0,
            bind_group: None,
        }
    }
}

/// Select the RGBA texture format matching the target swapchain color space.
pub(crate) fn frame_texture_format(target_is_srgb: bool) -> wgpu::TextureFormat {
    if target_is_srgb {
        wgpu::TextureFormat::Rgba8UnormSrgb
    } else {
        wgpu::TextureFormat::Rgba8Unorm
    }
}

/// Pack Glimm shader uniforms into the exact 32-byte WGSL uniform layout.
pub(crate) fn pack_sweep_uniforms(
    width: f32,
    height: f32,
    from_dark: bool,
    progress: f32,
    seconds: f32,
    cut: f32,
    close_fade: bool,
) -> [u8; 32] {
    let data: [f32; 8] = [
        width,
        height,
        if from_dark { -1.0 } else { 1.0 },
        if from_dark { 0.85 } else { 1.0 },
        progress,
        seconds,
        cut,
        if close_fade { 1.0 } else { 0.0 },
    ];
    let mut bytes = [0u8; 32];
    for (i, val) in data.iter().enumerate() {
        bytes[i * 4..(i + 1) * 4].copy_from_slice(&val.to_ne_bytes());
    }
    bytes
}

impl shader::Primitive for GlimmSweepPrimitive {
    type Pipeline = GlimmSweepPipeline;

    fn prepare(
        &self,
        pipeline: &mut Self::Pipeline,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _bounds: &Rectangle,
        viewport: &shader::Viewport,
    ) {
        if pipeline.uploaded_id != self.frame_id && self.tex_width > 0 && self.tex_height > 0 {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("numera-glimm-old-frame"),
                size: wgpu::Extent3d {
                    width: self.tex_width,
                    height: self.tex_height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: frame_texture_format(pipeline.target_is_srgb),
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &self.rgba,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4 * self.tex_width),
                    rows_per_image: Some(self.tex_height),
                },
                wgpu::Extent3d {
                    width: self.tex_width,
                    height: self.tex_height,
                    depth_or_array_layers: 1,
                },
            );
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            pipeline.bind_group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("numera-glimm-bg"),
                layout: &pipeline.bind_group_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: pipeline.uniform_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&pipeline.sampler),
                    },
                ],
            }));
            pipeline.uploaded_id = self.frame_id;
        }
        let phys = viewport.physical_size();
        let bytes = pack_sweep_uniforms(
            phys.width as f32,
            phys.height as f32,
            self.from_dark,
            self.progress,
            self.seconds,
            self.cut,
            self.close_fade,
        );
        queue.write_buffer(&pipeline.uniform_buf, 0, &bytes);
    }

    fn draw(&self, pipeline: &Self::Pipeline, render_pass: &mut wgpu::RenderPass<'_>) -> bool {
        let Some(bg) = &pipeline.bind_group else {
            return false;
        };
        render_pass.set_pipeline(&pipeline.pipeline);
        render_pass.set_bind_group(0, bg, &[]);
        render_pass.draw(0..4, 0..1);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shader_uniforms_format_and_program_draw_match_contract() {
        assert_eq!(
            frame_texture_format(true),
            wgpu::TextureFormat::Rgba8UnormSrgb
        );
        assert_eq!(frame_texture_format(false), wgpu::TextureFormat::Rgba8Unorm);

        let dark_bytes = pack_sweep_uniforms(1280.0, 720.0, true, 0.5, 0.34, 0.5, false);
        let dir_dark =
            f32::from_ne_bytes([dark_bytes[8], dark_bytes[9], dark_bytes[10], dark_bytes[11]]);
        let bright_dark = f32::from_ne_bytes([
            dark_bytes[12],
            dark_bytes[13],
            dark_bytes[14],
            dark_bytes[15],
        ]);
        assert_eq!(dir_dark, -1.0);
        assert_eq!(bright_dark, 0.85);

        let light_bytes = pack_sweep_uniforms(1280.0, 720.0, false, 0.25, 0.17, 0.15, false);
        let dir_light = f32::from_ne_bytes([
            light_bytes[8],
            light_bytes[9],
            light_bytes[10],
            light_bytes[11],
        ]);
        assert_eq!(dir_light, 1.0);

        let fade_bytes = pack_sweep_uniforms(1280.0, 720.0, true, 0.6, 0.985, 0.01, true);
        let mode_fade = f32::from_ne_bytes([
            fade_bytes[28],
            fade_bytes[29],
            fade_bytes[30],
            fade_bytes[31],
        ]);
        assert_eq!(mode_fade, 1.0);

        assert!(SWEEP_WGSL.contains("fn silver("));
        assert!(SWEEP_WGSL.contains("fn vs_main("));
        assert!(SWEEP_WGSL.contains("fn fs_main("));

        let prog = GlimmSweepProgram {
            frame: CapturedFrame {
                rgba: Arc::from([0u8; 4].as_slice()),
                width: 1,
                height: 1,
                id: 7,
            },
            from_dark: true,
            progress: 0.4,
            seconds: 0.2,
            cut: 0.36,
            close_fade: false,
        };
        let prim = <GlimmSweepProgram as Program<()>>::draw(
            &prog,
            &(),
            Cursor::Unavailable,
            Rectangle::with_size(iced::Size::new(100.0, 100.0)),
        );
        assert_eq!(prim.frame_id, 7);
        assert!(prim.from_dark);
        assert!(!prim.close_fade);

        let fade_prog = GlimmSweepProgram::close_fade(
            CapturedFrame {
                rgba: Arc::from([0u8; 4].as_slice()),
                width: 1,
                height: 1,
                id: 9,
            },
            0.5,
            0.99,
            0.01,
        );
        let fade_prim = <GlimmSweepProgram as Program<()>>::draw(
            &fade_prog,
            &(),
            Cursor::Unavailable,
            Rectangle::with_size(iced::Size::new(100.0, 100.0)),
        );
        assert_eq!(fade_prim.frame_id, 9);
        assert!(fade_prim.close_fade);
    }
}
