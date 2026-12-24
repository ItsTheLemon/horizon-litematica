// `ChunkRenderBatchDraw` and `renderBlockOverlay`: the schematic's blocks, then the overlay quads and
// lines, in the world pass where the game draws its block outline.
fn litematica_draw(renderer: &Renderer, pass: &mut wgpu::RenderPass<'_>, edges: u32, high_contrast: bool) {
    fn ghosts(renderer: &Renderer, pass: &mut wgpu::RenderPass<'_>) {
        use mod_litematica::ghost::{Built, GPU, SCENE};
        struct Chunk {
            version: u64,
            solid: Option<(wgpu::Buffer, u32)>,
            translucent: Option<(wgpu::Buffer, u32)>,
            order: Option<wgpu::Buffer>,
            sorted_at: [f64; 3],
            quads: Option<(wgpu::Buffer, u32)>,
            lines: Option<(wgpu::Buffer, u32)>,
        }
        struct Gpu {
            device: wgpu::Device,
            format: (wgpu::TextureFormat, bool),
            at: wgpu::Buffer,
            group: wgpu::BindGroup,
            solid: [wgpu::RenderPipeline; 2],
            translucent: [wgpu::RenderPipeline; 2],
            quads: [wgpu::RenderPipeline; 2],
            lines: [wgpu::RenderPipeline; 2],
            indices: wgpu::Buffer,
            quads_indexed: u32,
            chunks: std::collections::HashMap<(i32, i32), Chunk>,
        }
        const SHADER: &str = "
    struct GhostAt { at: vec4<f32> }
    @group(1) @binding(40) var<uniform> ghost_at: GhostAt;
    @vertex fn vs_ghost(@location(0) position: vec3<f32>, @location(1) uv: vec2<u32>,
        @location(2) layer: u32, @location(3) color: vec4<f32>, @location(4) light: vec2<u32>) -> TerrainWire {
        let w = 1.0 / 32768.0;
        var o = terrain_vertex(position, terrain_uv(uv, w), layer, color, light, ghost_at.at.xyz, w);
        o.visibility = ghost_at.at.w;
        return to_wire(o);
    }
    @fragment fn fs_ghost(wire: TerrainWire) -> @location(0) vec4<f32> {
        let in = from_wire(wire);
        let texel = sprite(in.uv, in.layer & 0x7fffu);
        if texel.a < 0.5 && (in.layer & 0x8000u) == 0u { discard; }
        return frame_stored(vec4(texel.rgb * in.color.rgb, 1.0));
    }
    @fragment fn fs_ghost_translucent(wire: TerrainWire) -> @location(0) vec4<f32> {
        let in = from_wire(wire);
        let texel = sprite(in.uv, in.layer & 0x7fffu);
        var a = texel.a;
        if (in.layer & 0x8000u) != 0u { a = 1.0; }
        let color = vec4(texel.rgb * in.color.rgb, a * in.visibility);
        if color.a < 0.1 { discard; }
        return frame_stored(color);
    }
    struct GhostOut { @builtin(position) clip: vec4<f32>, @location(0) color: vec4<f32> }
    @vertex fn vs_ghost_quad(@location(0) position: vec3<f32>, @location(1) argb: vec4<f32>) -> GhostOut {
        return GhostOut(globals.view_proj * vec4(world_warp_point(position + ghost_at.at.xyz), 1.0), argb.zyxw);
    }
    @vertex fn vs_ghost_line(@builtin(vertex_index) vertex: u32, @location(0) start: vec3<f32>,
        @location(1) end: vec3<f32>, @location(2) argb: vec4<f32>, @location(3) width: f32) -> GhostOut {
        let o = ghost_at.at.xyz;
        let position = select(start, end, vertex >= 2u) + o;
        let shrink = 1.0 - 1.0 / 256.0;
        let a = globals.view_proj * vec4(world_warp_point(position) * shrink, 1.0);
        let b = globals.view_proj * vec4(world_warp_point(position + (end - start)) * shrink, 1.0);
        let ndc1 = a.xyz / a.w;
        let ndc2 = b.xyz / b.w;
        let screen = globals.outline_params.xy;
        let direction = normalize((ndc2.xy - ndc1.xy) * screen);
        var offset = vec2(-direction.y, direction.x) * width / screen;
        if offset.x < 0.0 { offset = -offset; }
        if vertex % 2u != 0u { offset = -offset; }
        return GhostOut(vec4((ndc1 + vec3(offset, 0.0)) * a.w, a.w), argb.zyxw);
    }
    @fragment fn fs_ghost_color(in: GhostOut) -> @location(0) vec4<f32> {
        if in.color.a == 0.0 { discard; }
        return frame_stored(in.color);
    }
    ";
        let scene = SCENE.read().unwrap_or_else(|e| e.into_inner());
        let near = if scene.blocks || scene.overlay { scene.near() } else { Vec::new() };
        if near.is_empty() || !mod_litematica::ghost::active() {
            return;
        }
        let device = &renderer.device;
        let format = (renderer.output.frame.format, renderer.output.frame.linear_light);
        let mut slot = GPU.lock().unwrap_or_else(|e| e.into_inner());
        let fits = slot.as_ref().and_then(|g| g.downcast_ref::<Gpu>()).is_some_and(|g| g.device == *device && g.format == format);
        if !fits {
            let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Litematica"),
                source: wgpu::ShaderSource::Wgsl((terrain_shader() + SHADER).into()),
            });
            let entry = wgpu::BindGroupLayoutEntry {
                binding: 40,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: true, min_binding_size: None },
                count: None,
            };
            let at_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("Litematica origin"), entries: &[entry] });
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Litematica"),
                bind_group_layouts: &[Some(&renderer.terrain_layout), Some(&at_layout)],
                ..Default::default()
            });
            let at = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Litematica origins"),
                size: 256 * 4096,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Litematica origin"),
                layout: &at_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 40,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &at, offset: 0, size: std::num::NonZeroU64::new(16) }),
                }],
            });
            let [arrays, split] = renderer.terrain_sprites;
            let field = |shader_location: u32, offset: u64, format: wgpu::VertexFormat| wgpu::VertexAttribute { format, offset, shader_location };
            let color = [field(0, 0, wgpu::VertexFormat::Float32x3), field(1, 12, wgpu::VertexFormat::Unorm8x4)];
            let lines = [
                field(0, 0, wgpu::VertexFormat::Float32x3),
                field(1, 12, wgpu::VertexFormat::Float32x3),
                field(2, 24, wgpu::VertexFormat::Unorm8x4),
                field(3, 28, wgpu::VertexFormat::Float32),
            ];
            let make = |vertex: &str, fragment: &str, stride: u64, attributes: &[wgpu::VertexAttribute], line: bool, cull: bool, write: bool, test: bool, blend: bool, bias: Option<(i32, f32)>| {
                let mut constants = Vec::from([("SPRITE_ARRAYS", arrays), ("SPRITE_SPLIT", split), ("HDR_LIGHTING", 0.0)]);
                // `linear_blend::frame_constants`.
                constants.push(("HDR_WRITE_LIGHT", f64::from(u8::from(format.0 == wgpu::TextureFormat::Rgba16Float))));
                constants.push(("FRAME_LINEAR", f64::from(u8::from(format.1))));
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("Litematica"),
                    layout: Some(&layout),
                    vertex: wgpu::VertexState {
                        module: &shader,
                        entry_point: Some(vertex),
                        compilation_options: Default::default(),
                        buffers: &[Some(wgpu::VertexBufferLayout {
                            array_stride: stride,
                            step_mode: if line { wgpu::VertexStepMode::Instance } else { wgpu::VertexStepMode::Vertex },
                            attributes,
                        })],
                    },
                    primitive: wgpu::PrimitiveState {
                        topology: if line { wgpu::PrimitiveTopology::TriangleStrip } else { wgpu::PrimitiveTopology::TriangleList },
                        cull_mode: cull.then_some(wgpu::Face::Back),
                        ..Default::default()
                    },
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: wgpu::TextureFormat::Depth32Float,
                        depth_write_enabled: Some(write),
                        depth_compare: Some(if test { wgpu::CompareFunction::GreaterEqual } else { wgpu::CompareFunction::Always }),
                        stencil: Default::default(),
                        bias: bias.map_or(Default::default(), |(constant, slope_scale)| wgpu::DepthBiasState { constant, slope_scale, clamp: 0.0 }),
                    }),
                    multisample: Default::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &shader,
                        entry_point: Some(fragment),
                        compilation_options: wgpu::PipelineCompilationOptions { constants: &constants, ..Default::default() },
                        targets: &[Some(wgpu::ColorTargetState {
                            format: format.0,
                            blend: blend.then_some(wgpu::BlendState::ALPHA_BLENDING),
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    multiview_mask: None,
                    cache: None,
                })
            };
            let block = |fragment, blend, bias| make("vs_ghost", fragment, 24, &TERRAIN_ATTRIBUTES, false, true, true, true, blend, bias);
            let near = Some((1, 0.3));
            let over = Some((1, 0.4));
            *slot = Some(Box::new(Gpu {
                device: device.clone(),
                format,
                solid: [block("fs_ghost", false, None), block("fs_ghost", false, near)],
                translucent: [block("fs_ghost_translucent", true, None), block("fs_ghost_translucent", true, near)],
                quads: [make("vs_ghost_quad", "fs_ghost_color", 16, &color, false, false, false, true, true, over), make("vs_ghost_quad", "fs_ghost_color", 16, &color, false, false, false, false, true, None)],
                lines: [make("vs_ghost_line", "fs_ghost_color", 32, &lines, true, false, false, true, true, over), make("vs_ghost_line", "fs_ghost_color", 32, &lines, true, false, false, false, true, None)],
                at,
                group,
                indices: device.create_buffer(&wgpu::BufferDescriptor { label: None, size: 4, usage: wgpu::BufferUsages::INDEX, mapped_at_creation: false }),
                quads_indexed: 0,
                chunks: Default::default(),
            }));
        }
        let Some(gpu) = slot.as_mut().and_then(|g| g.downcast_mut::<Gpu>()) else { return };
        let buffer = |bytes: &[u8], usage: wgpu::BufferUsages| {
            let b = device.create_buffer(&wgpu::BufferDescriptor { label: Some("Litematica chunk"), size: bytes.len() as u64, usage, mapped_at_creation: true });
            if let Ok(mut view) = b.slice(..).get_mapped_range_mut() {
                view.copy_from_slice(bytes);
            }
            b.unmap();
            b
        };
        let near: Vec<&std::sync::Arc<Built>> = near.into_iter().take(4096).collect();
        gpu.chunks.retain(|c, _| scene.chunks.contains_key(c));
        let mut most = 0;
        for b in &near {
            most = most.max(b.solid.len() / 96).max(b.translucent.len() / 96).max(b.quads.len() / 4);
            if gpu.chunks.get(&b.at).is_none_or(|c| c.version != b.version) {
                let v = wgpu::BufferUsages::VERTEX;
                let some = |bytes: &[u8], each: usize| (!bytes.is_empty()).then(|| (buffer(bytes, v), (bytes.len() / each) as u32));
                gpu.chunks.insert(
                    b.at,
                    Chunk {
                        version: b.version,
                        solid: some(&b.solid, 96),
                        translucent: some(&b.translucent, 96),
                        order: None,
                        sorted_at: [f64::MAX; 3],
                        quads: some(bytemuck::cast_slice(&b.quads), 64),
                        lines: some(bytemuck::cast_slice(&b.lines), 32),
                    },
                );
            }
        }
        if most as u32 > gpu.quads_indexed {
            let n = (most as u32).next_power_of_two();
            let list: Vec<u32> = (0..n).flat_map(|q| [0, 1, 2, 0, 2, 3].map(|k| q * 4 + k)).collect();
            gpu.indices = buffer(bytemuck::cast_slice(&list), wgpu::BufferUsages::INDEX);
            gpu.quads_indexed = n;
        }
        let mut at: Vec<u8> = std::iter::repeat_n(0u8, near.len() * 256).collect();
        for (n, b) in near.iter().enumerate() {
            let o = scene.origin(b);
            at[n * 256..n * 256 + 16].copy_from_slice(bytemuck::cast_slice(&[o[0], o[1], o[2], scene.alpha]));
        }
        renderer.queue.write_buffer(&gpu.at, 0, &at);
        let mut sorts = 0;
        if scene.blocks {
            for b in near.iter().filter(|b| !b.translucent.is_empty()) {
                let Some(c) = gpu.chunks.get_mut(&b.at) else { continue };
                let moved = (0..3).map(|i| (c.sorted_at[i] - scene.camera[i]).powi(2)).sum::<f64>() > 1.0;
                if scene.sort && (c.order.is_none() || (moved && sorts < 15)) {
                    sorts += 1;
                    c.sorted_at = scene.camera;
                    c.order = Some(buffer(bytemuck::cast_slice(&mod_litematica::ghost::sorted(b, scene.origin(b))), wgpu::BufferUsages::INDEX));
                }
            }
        }
        pass.set_bind_group(0, &renderer.group, &[]);
        let at_chunk = |pass: &mut wgpu::RenderPass<'_>, n: usize| pass.set_bind_group(1, &gpu.group, &[n as u32 * 256]);
        if scene.blocks {
            let k = usize::from(scene.offset);
            pass.set_pipeline(&gpu.solid[k]);
            pass.set_index_buffer(gpu.indices.slice(..), wgpu::IndexFormat::Uint32);
            for (n, b) in near.iter().enumerate() {
                if let Some((v, quads)) = &gpu.chunks[&b.at].solid {
                    at_chunk(pass, n);
                    pass.set_vertex_buffer(0, v.slice(..));
                    pass.draw_indexed(0..quads * 6, 0, 0..1);
                }
            }
            pass.set_pipeline(&gpu.translucent[k]);
            for (n, b) in near.iter().enumerate().rev() {
                let c = &gpu.chunks[&b.at];
                if let Some((v, quads)) = &c.translucent {
                    at_chunk(pass, n);
                    pass.set_index_buffer(c.order.as_ref().unwrap_or(&gpu.indices).slice(..), wgpu::IndexFormat::Uint32);
                    pass.set_vertex_buffer(0, v.slice(..));
                    pass.draw_indexed(0..quads * 6, 0, 0..1);
                }
            }
        }
        if scene.overlay {
            let k = usize::from(scene.through);
            pass.set_pipeline(&gpu.quads[k]);
            pass.set_index_buffer(gpu.indices.slice(..), wgpu::IndexFormat::Uint32);
            for (n, b) in near.iter().enumerate().rev() {
                if let Some((v, quads)) = &gpu.chunks[&b.at].quads {
                    at_chunk(pass, n);
                    pass.set_vertex_buffer(0, v.slice(..));
                    pass.draw_indexed(0..quads * 6, 0, 0..1);
                }
            }
            pass.set_pipeline(&gpu.lines[k]);
            for (n, b) in near.iter().enumerate().rev() {
                if let Some((v, lines)) = &gpu.chunks[&b.at].lines {
                    at_chunk(pass, n);
                    pass.set_vertex_buffer(0, v.slice(..));
                    pass.draw(0..4, 0..*lines);
                }
            }
        }
        pass.set_bind_group(0, &renderer.group, &[]);
        pass.set_index_buffer(renderer.indices.slice(..), wgpu::IndexFormat::Uint32);
    }
    ghosts(renderer, pass);
    // The outline there would be without the ghosts: the game's own, or none. It is drawn here as `draw_outline`
    // does with the built-in lines (a resource pack's `rendertype_lines` shader is private to the game's crate).
    if !mod_litematica::ghost::own_outline() {
        return;
    }
    pass.set_vertex_buffer(0, renderer.outline.slice(..));
    if high_contrast {
        pass.set_pipeline(&renderer.lines_secondary);
        pass.draw(0..4, 0..edges);
    }
    pass.set_pipeline(&renderer.lines);
    let first = if high_contrast { edges } else { 0 };
    pass.draw(0..4, first..first + edges);
}
