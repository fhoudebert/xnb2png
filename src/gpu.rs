//! Rendu wgpu : un appel de dessin par os, mélange alpha prémultiplié comme XNA.
use wgpu::util::DeviceExt;
use xnb2png::scene::Vertex;
use xnb2png::xnb::Texture;

pub const BACKGROUND: wgpu::Color = wgpu::Color { r: 189.0 / 255.0, g: 150.0 / 255.0, b: 110.0 / 255.0, a: 1.0 };

pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    /// Couleur d'effacement.
    pub background: wgpu::Color,
    pipeline: wgpu::RenderPipeline,
    images: Vec<wgpu::BindGroup>,
    sampler: wgpu::Sampler,
    tint: wgpu::Buffer,
    tint_group: wgpu::BindGroup,
}

impl Gpu {
    pub fn new(adapter: &wgpu::Adapter, format: wgpu::TextureFormat, textures: &[Texture], address: wgpu::AddressMode) -> Result<Self, wgpu::RequestDeviceError> {
        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor { required_limits: adapter.limits(), ..Default::default() },
        ))?;
        let shader = device.create_shader_module(wgpu::include_wgsl!("shader.wgsl"));
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4, 3 => Uint32],
                })],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fragment"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: address,
            address_mode_v: address,
            ..Default::default()
        });
        // [couleur du personnage, couleur du niveau]
        let tint = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::cast_slice(&[[0.0_f32; 4], [1.0; 4]]),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let tint_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(1),
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: tint.as_entire_binding() }],
        });
        let mut gpu = Gpu { device, queue, background: BACKGROUND, pipeline, images: Vec::new(), sampler, tint, tint_group };
        gpu.set_textures(textures);
        Ok(gpu)
    }

    /// Remplace les textures (changement de niveau).
    pub fn set_textures(&mut self, textures: &[Texture]) {
        let layout = self.pipeline.get_bind_group_layout(0);
        self.images = textures
            .iter()
            .map(|image| {
                let texture = self.device.create_texture_with_data(
                    &self.queue,
                    &wgpu::TextureDescriptor {
                        label: None,
                        size: wgpu::Extent3d { width: image.width, height: image.height, depth_or_array_layers: 1 },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: wgpu::TextureFormat::Rgba8Unorm,
                        usage: wgpu::TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                        texture_binding_view_dimension: None,
                    },
                    Default::default(),
                    &image.rgba,
                );
                self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: None,
                    layout: &layout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&texture.create_view(&Default::default())) },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                    ],
                })
            })
            .collect();
    }

    /// Couleur de remplacement des parties vertes (None : couleurs d'origine).
    pub fn set_character_color(&self, rgb: Option<[u8; 3]>) {
        let color = rgb.map_or([0.0; 4], |c| {
            let [r, g, b] = c.map(|v| f32::from(v) / 255.0);
            [r, g, b, 1.0]
        });
        self.queue.write_buffer(&self.tint, 0, bytemuck::cast_slice(&color));
    }

    /// Couleur que prennent les traits gris (LevelSection.Color).
    #[allow(dead_code)] // pas encore utilisé par view
    pub fn set_level_color(&self, color: [f32; 4]) {
        self.queue.write_buffer(&self.tint, 16, bytemuck::cast_slice(&color));
    }

    pub fn draw(&self, target: &wgpu::TextureView, quads: &[(usize, [Vertex; 6])]) {
        let vertices: Vec<Vertex> = quads.iter().flat_map(|q| q.1).collect();
        let buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::cast_slice(&vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(self.background), store: wgpu::StoreOp::Store },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.set_bind_group(1, &self.tint_group, &[]);
            for (i, (image, _)) in quads.iter().enumerate() {
                pass.set_bind_group(0, &self.images[*image], &[]);
                let first = i as u32 * 6;
                pass.draw(first..first + 6, 0..1);
            }
        }
        self.queue.submit([encoder.finish()]);
    }

    /// Dessine hors écran et relit les pixels RGBA (pour les vérifications).
    pub fn capture(&self, (width, height): (u32, u32), quads: &[(usize, [Vertex; 6])]) -> Vec<u8> {
        let extent = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
                        texture_binding_view_dimension: None,
        });
        self.draw(&texture.create_view(&Default::default()), quads);
        // Chaque ligne d'une copie vers un tampon doit être alignée sur 256 octets.
        let row = (width * 4).next_multiple_of(256);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(row * height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None },
            },
            extent,
        );
        self.queue.submit([encoder.finish()]);
        buffer.slice(..).map_async(wgpu::MapMode::Read, |r| r.expect("lecture du tampon"));
        self.device.poll(wgpu::PollType::Wait { submission_index: None, timeout: None }).expect("attente du GPU");
        let data = buffer.slice(..).get_mapped_range().expect("tampon non projeté");
        data.chunks(row as usize).flat_map(|l| l[..width as usize * 4].to_vec()).collect()
    }
}
