use std::borrow::Cow;

use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

use crate::layout::geometry::Rect;

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct PaneInstance {
    pos: [f32; 2],
    size: [f32; 2],
    color: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct Uniforms {
    screen_size: [f32; 2],
    pad: [f32; 2],
}

const QUAD_VERTS: [[f32; 2]; 6] = [
    [0.0, 0.0], [1.0, 0.0], [0.0, 1.0],
    [0.0, 1.0], [1.0, 0.0], [1.0, 1.0],
];


pub struct PanePipeline {
    pipeline: wgpu::RenderPipeline,
    vertex_buffer: wgpu::Buffer,
    instance_buffer: wgpu::Buffer,
    instance_capacity: usize,
    uniform_buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    cursor_buffer: wgpu::Buffer,
    spotlight_buffer: wgpu::Buffer,
    backdrop_buffer: wgpu::Buffer,
    selection_buffer: wgpu::Buffer,
    selection_capacity: usize,
    border_buffer: wgpu::Buffer,
}

impl PanePipeline {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("pane shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!(
                "../shaders/pane.wgsl"
            ))),
        });

        let bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("pane bind group layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            });

        let uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("pane uniforms"),
            contents: bytemuck::bytes_of(&Uniforms {
                screen_size: [1.0, 1.0],
                pad: [0.0, 0.0],
            }),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("pane bind group"),
            layout: &bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pane pipeline layout"),
            bind_group_layouts: &[&bind_group_layout],
            push_constant_ranges: &[],
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("pane pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: "vs_main",
                compilation_options: Default::default(),
                buffers: &[
                    // Vertex: corner del quad.
                    wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<[f32; 2]>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &[wgpu::VertexAttribute {
                            shader_location: 0,
                            offset: 0,
                            format: wgpu::VertexFormat::Float32x2,
                        }],
                    },
                    // Instance: PaneInstance.
                    wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<PaneInstance>() as u64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &[
                            wgpu::VertexAttribute {
                                shader_location: 1,
                                offset: 0,
                                format: wgpu::VertexFormat::Float32x2,
                            },
                            wgpu::VertexAttribute {
                                shader_location: 2,
                                offset: 8,
                                format: wgpu::VertexFormat::Float32x2,
                            },
                            wgpu::VertexAttribute {
                                shader_location: 3,
                                offset: 16,
                                format: wgpu::VertexFormat::Float32x4,
                            },
                        ],
                    },
                ],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: "fs_main",
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("quad vertex buffer"),
            contents: bytemuck::cast_slice(&QUAD_VERTS),
            usage: wgpu::BufferUsages::VERTEX,
        });

        let initial_capacity = 16usize;
        let instance_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("pane instance buffer"),
            size: (initial_capacity * std::mem::size_of::<PaneInstance>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let cursor_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("cursor instance buffer"),
            size: std::mem::size_of::<PaneInstance>() as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let spotlight_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("spotlight instance buffer"),
            size: std::mem::size_of::<PaneInstance>() as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let backdrop_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("backdrop instance buffer"),
            size: std::mem::size_of::<PaneInstance>() as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let selection_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("selection instance buffer"),
            size: (initial_capacity * std::mem::size_of::<PaneInstance>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // Borde del spotlight: 4 quads (arriba, abajo, izquierda, derecha).
        let border_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("border instance buffer"),
            size: (4 * std::mem::size_of::<PaneInstance>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        Self {
            pipeline,
            vertex_buffer,
            instance_buffer,
            instance_capacity: initial_capacity,
            uniform_buffer,
            bind_group,
            cursor_buffer,
            spotlight_buffer,
            backdrop_buffer,
            selection_buffer,
            selection_capacity: initial_capacity,
            border_buffer,
        }
    }

    pub fn update_backdrop(&self, queue: &wgpu::Queue, rect: Rect, color: [f32; 4]) {
        let instance = PaneInstance {
            pos: [rect.x, rect.y],
            size: [rect.w, rect.h],
            color,
        };
        queue.write_buffer(&self.backdrop_buffer, 0, bytemuck::bytes_of(&instance));
    }

    pub fn draw_backdrop(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
        pass.set_vertex_buffer(1, self.backdrop_buffer.slice(..));
        pass.draw(0..6, 0..1);
    }

    pub fn update_spotlight(&self, queue: &wgpu::Queue, rect: Rect, color: [f32; 4]) {
        let instance = PaneInstance {
            pos: [rect.x, rect.y],
            size: [rect.w, rect.h],
            color,
        };
        queue.write_buffer(&self.spotlight_buffer, 0, bytemuck::bytes_of(&instance));
    }

    pub fn draw_spotlight(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
        pass.set_vertex_buffer(1, self.spotlight_buffer.slice(..));
        pass.draw(0..6, 0..1);
    }

    /// Borde de grosor `t` (en píxeles) dibujado hacia adentro de `rect`.
    pub fn update_border(&self, queue: &wgpu::Queue, rect: Rect, t: f32, color: [f32; 4]) {
        let instances = [
            // arriba
            PaneInstance { pos: [rect.x, rect.y], size: [rect.w, t], color },
            // abajo
            PaneInstance { pos: [rect.x, rect.y + rect.h - t], size: [rect.w, t], color },
            // izquierda
            PaneInstance { pos: [rect.x, rect.y], size: [t, rect.h], color },
            // derecha
            PaneInstance { pos: [rect.x + rect.w - t, rect.y], size: [t, rect.h], color },
        ];
        queue.write_buffer(&self.border_buffer, 0, bytemuck::cast_slice(&instances));
    }

    pub fn draw_border(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
        pass.set_vertex_buffer(1, self.border_buffer.slice(..));
        pass.draw(0..6, 0..4);
    }

    pub fn update_cursor(&self, queue: &wgpu::Queue, rect: Rect, color: [f32; 4]) {
        let instance = PaneInstance {
            pos: [rect.x, rect.y],
            size: [rect.w, rect.h],
            color,
        };
        queue.write_buffer(&self.cursor_buffer, 0, bytemuck::bytes_of(&instance));
    }

    pub fn draw_cursor(&self, pass: &mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
        pass.set_vertex_buffer(1, self.cursor_buffer.slice(..));
        pass.draw(0..6, 0..1);
    }

    pub fn update_selection(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        rects: &[Rect],
        color: [f32; 4],
    ) {
        if rects.is_empty() {
            return;
        }
        let instances: Vec<PaneInstance> = rects
            .iter()
            .map(|r| PaneInstance {
                pos: [r.x, r.y],
                size: [r.w, r.h],
                color,
            })
            .collect();

        if instances.len() > self.selection_capacity {
            let new_cap = instances.len().next_power_of_two();
            self.selection_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("selection instance buffer (grown)"),
                size: (new_cap * std::mem::size_of::<PaneInstance>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.selection_capacity = new_cap;
        }

        queue.write_buffer(&self.selection_buffer, 0, bytemuck::cast_slice(&instances));
    }

    pub fn draw_selection(&self, pass: &mut wgpu::RenderPass<'_>, count: u32) {
        if count == 0 {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
        pass.set_vertex_buffer(1, self.selection_buffer.slice(..));
        pass.draw(0..6, 0..count);
    }

    pub fn update_uniforms(&self, queue: &wgpu::Queue, screen_size: [f32; 2]) {
        let u = Uniforms { screen_size, pad: [0.0, 0.0] };
        queue.write_buffer(&self.uniform_buffer, 0, bytemuck::bytes_of(&u));
    }

    pub fn update_instances(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        rects: &[Rect],
        focused: Option<usize>,
        pane_color: [f32; 4],
        focused_color: [f32; 4],
    ) {
        if rects.is_empty() {
            return;
        }

        let instances: Vec<PaneInstance> = rects
            .iter()
            .enumerate()
            .map(|(i, r)| PaneInstance {
                pos: [r.x, r.y],
                size: [r.w, r.h],
                color: if Some(i) == focused {
                    focused_color
                } else {
                    pane_color
                },
            })
            .collect();

        if instances.len() > self.instance_capacity {
            let new_cap = instances.len().next_power_of_two();
            self.instance_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("pane instance buffer (grown)"),
                size: (new_cap * std::mem::size_of::<PaneInstance>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.instance_capacity = new_cap;
        }

        queue.write_buffer(&self.instance_buffer, 0, bytemuck::cast_slice(&instances));
    }

    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>, instance_count: u32) {
        if instance_count == 0 {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
        pass.set_vertex_buffer(1, self.instance_buffer.slice(..));
        pass.draw(0..6, 0..instance_count);
    }
}
