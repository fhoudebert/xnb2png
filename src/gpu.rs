//! Rendu wgpu : un appel de dessin par os, mélange alpha prémultiplié comme XNA.
use wgpu::util::DeviceExt;
use xnb2png::level::Lighting;
use xnb2png::menu;
use xnb2png::scene::{Mode, Vertex};
use xnb2png::xnb::Texture;

pub const BACKGROUND: wgpu::Color = wgpu::Color { r: 189.0 / 255.0, g: 150.0 / 255.0, b: 110.0 / 255.0, a: 1.0 };

pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    /// Couleur d'effacement.
    pub background: wgpu::Color,
    pipeline: wgpu::RenderPipeline,
    /// Halos (One, One), carte multiplicative (Zero, Src) et carte « additive » (Dst, Src).
    add: wgpu::RenderPipeline,
    multiply: wgpu::RenderPipeline,
    double: wgpu::RenderPipeline,
    format: wgpu::TextureFormat,
    images: Vec<wgpu::BindGroup>,
    /// Images du menu, numérotées à partir de menu::BASE.
    extra: Vec<wgpu::BindGroup>,
    /// L'image d'une vidéo, qui change sans cesse : menu::FILM.
    film: Option<(wgpu::Texture, wgpu::BindGroup)>,
    relief: Option<Relief>,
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
        // Une même disposition : les pipelines partagent les mêmes groupes de liaison.
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty, count: None };
        let image_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                entry(0, wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }),
                entry(1, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
            ],
        });
        let tint_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[entry(0, wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None })],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&image_layout), Some(&tint_layout)],
            immediate_size: 0,
        });
        let build = |blend: wgpu::BlendState| device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: Some(&layout),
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
                    blend: Some(blend),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let factors = |src, dst| {
            let part = wgpu::BlendComponent { src_factor: src, dst_factor: dst, operation: wgpu::BlendOperation::Add };
            wgpu::BlendState { color: part, alpha: part }
        };
        use wgpu::BlendFactor::{Dst, One, Src, Zero};
        let pipeline = build(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        let add = build(factors(One, One));
        let multiply = build(wgpu::BlendState { color: factors(Zero, Src).color, alpha: factors(Zero, One).color });
        let double = build(wgpu::BlendState { color: factors(Dst, Src).color, alpha: factors(Zero, One).color });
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
            layout: &tint_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: tint.as_entire_binding() }],
        });
        let mut gpu = Gpu { device, queue, background: BACKGROUND, pipeline, add, multiply, double, format, images: Vec::new(), extra: Vec::new(), film: None, relief: None, sampler, tint, tint_group };
        gpu.set_textures(textures);
        Ok(gpu)
    }

    /// Remplace les textures (changement de niveau).
    pub fn set_textures(&mut self, textures: &[Texture]) {
        self.images = self.upload(textures);
    }

    /// Les images du menu, qui restent d'un niveau à l'autre.
    pub fn set_menu(&mut self, textures: &[Texture]) {
        self.extra = self.upload(textures);
        self.relief = Some(Relief::new(&self.device, self.format));
    }

    /// Une image de vidéo ; la précédente lui cède sa place.
    #[allow(dead_code)] // view n'en montre pas
    pub fn set_film(&mut self, image: &Texture) {
        let size = wgpu::Extent3d { width: image.width, height: image.height, depth_or_array_layers: 1 };
        match &self.film {
            Some((texture, _)) if texture.size() == size => {
                let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(image.width * 4), rows_per_image: None };
                self.queue.write_texture(texture.as_image_copy(), &image.rgba, layout, size);
            }
            _ => self.film = self.upload_all(std::slice::from_ref(image)).pop(),
        }
    }

    fn upload(&self, textures: &[Texture]) -> Vec<wgpu::BindGroup> {
        self.upload_all(textures).into_iter().map(|t| t.1).collect()
    }

    fn upload_all(&self, textures: &[Texture]) -> Vec<(wgpu::Texture, wgpu::BindGroup)> {
        let layout = self.pipeline.get_bind_group_layout(0);
        textures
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
                        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                        view_formats: &[],
                        texture_binding_view_dimension: None,
                    },
                    Default::default(),
                    &image.rgba,
                );
                let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: None,
                    layout: &layout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&texture.create_view(&Default::default())) },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                    ],
                });
                (texture, group)
            })
            .collect()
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

    /// Une passe de rendu : `clear` efface d'abord la cible.
    fn pass(&self, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, clear: Option<wgpu::Color>, batches: &[(&wgpu::RenderPipeline, Vec<(&wgpu::BindGroup, [Vertex; 6])>)]) {
        let vertices: Vec<Vertex> = batches.iter().flat_map(|b| b.1.iter().flat_map(|q| q.1)).collect();
        let buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: bytemuck::cast_slice(&vertices),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let load = clear.map_or(wgpu::LoadOp::Load, wgpu::LoadOp::Clear);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        if vertices.is_empty() {
            return;
        }
        pass.set_vertex_buffer(0, buffer.slice(..));
        pass.set_bind_group(1, &self.tint_group, &[]);
        let mut first = 0;
        for (pipeline, quads) in batches {
            pass.set_pipeline(pipeline);
            for (group, _) in quads {
                pass.set_bind_group(0, *group, &[]);
                pass.draw(first..first + 6, 0..1);
                first += 6;
            }
        }
    }

    fn bound<'a>(&'a self, quads: &[(usize, [Vertex; 6])]) -> Vec<(&'a wgpu::BindGroup, [Vertex; 6])> {
        let group = |i: usize| match (i.checked_sub(menu::BASE), &self.film) {
            (None, Some((_, film))) if i == menu::FILM => film,
            (None, _) => &self.images[i],
            (Some(i), _) => &self.extra[i],
        };
        quads.iter().map(|(i, v)| (group(*i), *v)).collect()
    }

    /// Scène seule, sans éclairage.
    pub fn draw(&self, target: &wgpu::TextureView, quads: &[(usize, [Vertex; 6])]) {
        let mut encoder = self.device.create_command_encoder(&Default::default());
        self.pass(&mut encoder, target, Some(self.background), &[(&self.pipeline, self.bound(quads))]);
        self.queue.submit([encoder.finish()]);
    }

    /// Scène, éclairage de Krypton, puis `over` (FULLBRIGHT et interface) non éclairé.
    pub fn draw_lit(&self, target: &wgpu::TextureView, size: (u32, u32), scene: &[(usize, [Vertex; 6])], light: Option<&Lighting>, over: &[(usize, [Vertex; 6])]) {
        let mut encoder = self.device.create_command_encoder(&Default::default());
        self.pass(&mut encoder, target, Some(self.background), &[(&self.pipeline, self.bound(scene))]);
        if let Some(light) = light {
            let map = self.light_map(size);
            let double = self.light_map(size);
            let gray = |v: f64| wgpu::Color { r: v, g: v, b: v, a: 0.0 };
            // KryptonEngine : AmbientColor 0,1 ; la carte « additive » part d'un gris neutre.
            self.pass(&mut encoder, &map.0, Some(gray(0.1)), &[(&self.pipeline, self.bound(&light.map)), (&self.add, self.bound(&light.map_lights))]);
            self.pass(&mut encoder, &double.0, Some(gray(0.5)), &[(&self.pipeline, self.bound(&light.additive)), (&self.add, self.bound(&light.additive_lights))]);
            let screen = |group| vec![(group, fullscreen())];
            self.pass(&mut encoder, target, None, &[(&self.multiply, screen(&map.1)), (&self.double, screen(&double.1))]);
        }
        self.pass(&mut encoder, target, None, &[(&self.pipeline, self.bound(over))]);
        self.queue.submit([encoder.finish()]);
    }

    fn light_map(&self, (width, height): (u32, u32)) -> (wgpu::TextureView, wgpu::BindGroup) {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&Default::default());
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ],
        });
        (view, group)
    }

    /// ScreenEffects.Draw : le mur peint de l'accueil, éclairé de biais. `marks` : taches, relief et coins sombres.
    pub fn draw_wall(&self, target: &wgpu::TextureView, size: (u32, u32), scene: &[(usize, [Vertex; 6])], marks: [(usize, [Vertex; 6]); 3], light: (f32, f32)) {
        let Some(relief) = &self.relief else { return };
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let [surface, bump, dark] = marks;
        let color = |r, g, b| Some(wgpu::Color { r, g, b, a: 1.0 });
        let (wall, normals, corners, lit) = (self.light_map(size), self.light_map(size), self.light_map(size), self.light_map(size));
        let plain = |quads: &[(usize, [Vertex; 6])]| vec![(&self.pipeline, self.bound(quads))];
        self.pass(&mut encoder, &wall.0, color(0.0, 0.0, 0.0), &[plain(scene), plain(&[surface])].concat());
        self.pass(&mut encoder, &normals.0, color(128.0 / 255.0, 128.0 / 255.0, 1.0), &plain(&[bump]));
        self.pass(&mut encoder, &corners.0, color(0.5, 0.5, 0.5), &plain(&[dark]));
        let full = [size.0 as f32, size.1 as f32];
        let look = [full[0], full[1], light.0, light.1, 0.0, 0.0, 0.0, 0.0];
        relief.pass(&self.device, &mut encoder, &relief.light, &lit.0, [&wall.0, &normals.0], look);
        // ScreenShader : deux fois le produit, le gris moyen ne change rien.
        self.pass(&mut encoder, &lit.0, None, &[(&self.double, vec![(&corners.1, fullscreen())])]);
        let half = (size.0.div_ceil(2), size.1.div_ceil(2));
        let (a, b) = (self.light_map(half), self.light_map(half));
        let along = |x: f32, y: f32| [full[0], full[1], 0.0, 0.0, x / half.0 as f32, y / half.1 as f32, 0.0, 0.0];
        relief.pass(&self.device, &mut encoder, &relief.extract, &a.0, [&lit.0; 2], along(0.0, 0.0));
        relief.pass(&self.device, &mut encoder, &relief.blur, &b.0, [&a.0; 2], along(1.0, 0.0));
        relief.pass(&self.device, &mut encoder, &relief.blur, &a.0, [&b.0; 2], along(0.0, 1.0));
        relief.pass(&self.device, &mut encoder, &relief.combine, target, [&a.0, &lit.0], along(0.0, 0.0));
        self.queue.submit([encoder.finish()]);
    }

    /// Scène éclairée, relue (pour les vérifications).
    pub fn capture(&self, size: (u32, u32), quads: &[(usize, [Vertex; 6])], light: Option<&Lighting>, over: &[(usize, [Vertex; 6])]) -> Vec<u8> {
        self.read_back(size, |target| self.draw_lit(target, size, quads, light, over))
    }

    /// Dessine hors écran et relit les pixels RGBA.
    pub fn read_back(&self, (width, height): (u32, u32), paint: impl Fn(&wgpu::TextureView)) -> Vec<u8> {
        let extent = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
                        texture_binding_view_dimension: None,
        });
        paint(&texture.create_view(&Default::default()));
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
        let mut pixels: Vec<u8> = data.chunks(row as usize).flat_map(|l| l[..width as usize * 4].to_vec()).collect();
        if self.format == wgpu::TextureFormat::Bgra8Unorm {
            // La fenêtre range souvent le bleu avant le rouge.
            pixels.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p.swap(0, 2));
        }
        pixels
    }
}

/// Les effets de l'écran d'accueil (relief.wgsl).
struct Relief {
    light: wgpu::RenderPipeline,
    extract: wgpu::RenderPipeline,
    blur: wgpu::RenderPipeline,
    combine: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
}

impl Relief {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Relief {
        let shader = device.create_shader_module(wgpu::include_wgsl!("relief.wgsl"));
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty, count: None };
        let image = wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false };
        let uniform = wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[entry(0, image), entry(1, image), entry(2, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)), entry(3, uniform)],
        });
        let shape = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        let build = |name| device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: Some(&shape),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vertex"), compilation_options: Default::default(), buffers: &[] },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some(name), compilation_options: Default::default(), targets: &[Some(format.into())] }),
            multiview_mask: None,
            cache: None,
        });
        let linear = wgpu::FilterMode::Linear;
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor { mag_filter: linear, min_filter: linear, ..Default::default() });
        Relief { light: build("relief"), extract: build("extract"), blur: build("blur"), combine: build("combine"), layout, sampler }
    }

    fn pass(&self, device: &wgpu::Device, encoder: &mut wgpu::CommandEncoder, pipeline: &wgpu::RenderPipeline, target: &wgpu::TextureView, [first, second]: [&wgpu::TextureView; 2], look: [f32; 8]) {
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(&look), usage: wgpu::BufferUsages::UNIFORM });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(first) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(second) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                wgpu::BindGroupEntry { binding: 3, resource: uniform.as_entire_binding() },
            ],
        });
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..3, 0..1);
    }
}

/// Un rectangle couvrant l'écran, pour appliquer une carte de lumière.
fn fullscreen() -> [Vertex; 6] {
    let corner = |x: f32, y: f32| Vertex {
        position: [x * 2.0 - 1.0, 1.0 - y * 2.0],
        uv: [x, y],
        color: [1.0; 4],
        mode: Mode::Plain as u32,
    };
    let q = [corner(0.0, 0.0), corner(1.0, 0.0), corner(0.0, 1.0), corner(1.0, 1.0)];
    [q[0], q[1], q[2], q[2], q[1], q[3]]
}
