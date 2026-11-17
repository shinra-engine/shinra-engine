//! Browser driver: the same `Vm`+`Gpu` wiring `se-cli::live.rs` uses
//! natively, over a canvas `Surface` instead of a terminal. Nothing here
//! builds a game — the HTML/JS harness (story-305 T4) `fetch()`es
//! already-compiled wasm bytes and hands them in; this crate only ever
//! drives the host, never the toolchain.
//!
//! `wasm-bindgen` constructors cannot be `async` (JS `new` cannot return a
//! `Promise`), so `Game::create` is a static async factory instead — JS
//! calls `await Game.create(...)`, not `new Game(...)`.
#![cfg(target_arch = "wasm32")]

use anyhow::{Context, Result};
use se_gpu::command;
use se_gpu::Gpu;
use se_vm::memory::Slot;
use se_vm::Vm;
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

/// Matches `se-cli::live.rs::ROWS` — a pool is homogeneous by construction,
/// so its columns cannot want different capacities.
const ROWS: u32 = 1024;

#[wasm_bindgen]
pub struct Game {
    vm: Vm,
    gpu: Gpu,
    surface: wgpu::Surface<'static>,
}

#[wasm_bindgen]
impl Game {
    /// `wgsl` is `contract.wgsl` followed by the render module's own
    /// `se.wgsl` section, exactly as `se-cli::live.rs::make_gpu` builds it
    /// natively — the harness reads the section and concatenates it the
    /// same way; this crate does not parse wasm custom sections itself, to
    /// stay a pure host rather than a second toolchain.
    pub async fn create(
        canvas: HtmlCanvasElement,
        contract_wasm: Vec<u8>,
        game_wasm: Vec<u8>,
        process_wasm: Vec<u8>,
        render_wasm: Vec<u8>,
        wgsl: String,
    ) -> Result<Game, JsValue> {
        Self::try_create(canvas, contract_wasm, game_wasm, process_wasm, render_wasm, wgsl)
            .await
            .map_err(|e| JsValue::from_str(&format!("{e:#}")))
    }

    /// Simulate and render one frame. The HTML harness drives this from its
    /// own `requestAnimationFrame` loop — nothing here keeps a clock of its
    /// own, matching the engine's host-owns-the-clock invariant (`frame` is
    /// the frame index, never wall-clock time).
    pub fn tick(&mut self, frame: u32) -> Result<(), JsValue> {
        self.try_tick(frame).map_err(|e| JsValue::from_str(&format!("{e:#}")))
    }
}

impl Game {
    async fn try_create(
        canvas: HtmlCanvasElement,
        contract_wasm: Vec<u8>,
        game_wasm: Vec<u8>,
        process_wasm: Vec<u8>,
        render_wasm: Vec<u8>,
        wgsl: String,
    ) -> Result<Game> {
        let width = canvas.width();
        let height = canvas.height();

        let mut vm = Vm::new(&contract_wasm, ROWS)?;
        vm.load(Slot::Game, "game", game_wasm)?;
        vm.load(Slot::Process, "process", process_wasm)?;
        vm.load(Slot::Render, "render", render_wasm)?;
        vm.frame(0).context("initializing game frame 0")?;

        // `Gpu::new` acquires its own adapter/device with no surface in
        // mind at all; a canvas present needs one acquired with this exact
        // surface as `compatible_surface`, so that part is redone here
        // rather than reused, then handed to `Gpu::build` for everything
        // past that point (identical to every other target).
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let surface = instance
            .create_surface(wgpu::SurfaceTarget::Canvas(canvas))
            .map_err(|e| anyhow::anyhow!("creating a canvas surface: {e:?}"))?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await
            .map_err(|e| anyhow::anyhow!("no WebGPU adapter: {e:?}"))?;
        let adapter_name = adapter.get_info().name.clone();

        // se-gpu's pipelines are all built for one fixed format
        // (`se_gpu::FORMAT`), shared by every target, not chosen per
        // surface. Untested against a real browser yet (T4/T5's job) —
        // refuse cleanly here instead of configuring a mismatched format
        // and hitting a wgpu validation panic deep inside the first real
        // render pass.
        let caps = surface.get_capabilities(&adapter);
        if !caps.formats.contains(&se_gpu::FORMAT) {
            anyhow::bail!(
                "canvas surface does not support {:?}; it supports {:?}",
                se_gpu::FORMAT,
                caps.formats
            );
        }

        let (device, queue) = adapter.request_device(&wgpu::DeviceDescriptor::default()).await?;
        surface.configure(
            &device,
            &wgpu::SurfaceConfiguration {
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                format: se_gpu::FORMAT,
                width,
                height,
                present_mode: caps.present_modes[0],
                alpha_mode: caps.alpha_modes[0],
                view_formats: vec![],
                desired_maximum_frame_latency: 2,
            },
        );

        let gpu = Gpu::build(&vm.meta, &wgsl, width, height, adapter_name, device, queue)?;
        Ok(Game { vm, gpu, surface })
    }

    fn try_tick(&mut self, frame: u32) -> Result<()> {
        self.vm.frame(frame)?;
        let (cmds, _epoch) = command::read(&self.vm.meta, self.vm.bytes())?;
        let frame_tex = self
            .surface
            .get_current_texture()
            .map_err(|e| anyhow::anyhow!("acquiring the surface's current frame: {e:?}"))?;
        let view = frame_tex.texture.create_view(&Default::default());
        self.gpu.replay_to_surface(&self.vm.meta, &self.vm.world, self.vm.bytes(), &cmds, &view)?;
        frame_tex.present();
        Ok(())
    }
}
