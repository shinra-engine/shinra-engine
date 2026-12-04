//! Standing a `Gpu` up. Native callers block on it; a browser awaits it,
//! because there the adapter and device only arrive through the event loop.

use crate::{command, resources, Gpu, Target};
use crate::{INSTANCE_BYTES, TARGET_USAGE, UNIFORM_BYTES, UNIFORM_SLOTS};
use anyhow::Result;
use se_vm::world::Meta;
use std::cell::Cell;
use std::collections::HashMap;
use std::time::Duration;

impl Gpu {
    /// `shader` is `contract.wgsl` followed by the module's own `se.wgsl`, so
    /// the shader's instance input is the component record itself.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn new(meta: &Meta, shader: &str, width: u32, height: u32) -> Result<Gpu> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        pollster::block_on(Gpu::from_instance(&instance, None, meta, shader, width, height))
    }

    /// The same, on an instance the caller made. A caller that will present to
    /// a surface passes it, so the adapter chosen can actually draw to it.
    pub async fn from_instance(
        instance: &wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
        meta: &Meta,
        shader: &str,
        width: u32,
        height: u32,
    ) -> Result<Gpu> {
        command::check_layout(meta)?;

        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                compatible_surface: surface,
                ..Default::default()
            })
            .await
            .map_err(|e| anyhow::anyhow!("no WebGPU adapter: {e:?}"))?;
        let info = adapter.get_info();
        let (device, queue) = adapter.request_device(&wgpu::DeviceDescriptor::default()).await?;

        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("contract.wgsl + se.wgsl"),
            source: wgpu::ShaderSource::Wgsl(shader.into()),
        });

        let bind_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[&bind_layout],
            push_constant_ranges: &[],
        });
        let (texture, view) = Gpu::make_texture(
            &device,
            width,
            height,
            TARGET_USAGE,
        );
        let row_bytes = (width * 4).div_ceil(256) * 256;
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (row_bytes * height) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("uniform"),
            size: (UNIFORM_BYTES * UNIFORM_SLOTS) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let instances = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("a column, verbatim"),
            size: INSTANCE_BYTES as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let white = resources::upload_texture(
            &device,
            &queue,
            &resources::ImageData { width: 1, height: 1, rgba: vec![255; 4] },
        )
        .view;

        Ok(Gpu {
            device,
            queue,
            adapter_name: info.name,
            backend: info.backend,
            target: Target { width, height, row_bytes, texture, view, readback },
            offscreen: HashMap::new(),
            depth: HashMap::new(),
            module,
            pipe_layout: layout,
            pipelines: HashMap::new(),
            bind_layout,
            uniform,
            instances,
            resources: Vec::new(),
            sampler,
            white,
            last_cost: Cell::new(Duration::ZERO),
        })
    }
}
