//! The engine in a browser.
//!
//! The same three modules `shinra run` loads, on the browser's own
//! `WebAssembly` (through `se-vm`), replayed by the same `se-gpu` on wgpu's
//! WebGPU backend. The page only fetches files, collects input and drives the
//! frame loop; everything that touches the arena or the GPU is Rust.
//!
//! Differences from native: no fuel budget (the Web API has none, so a runaway
//! stage hangs the tab), no hot reload and no sound.

#![cfg(target_arch = "wasm32")]

use se_gpu::present::Presenter;
use se_gpu::{command, Gpu};
use se_vm::input::Keys;
use se_vm::memory::Slot;
use se_vm::Vm;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use wasm_bindgen::prelude::*;

/// Rows per pool, as `se-cli` places them.
const ROWS: u32 = 1024;
/// A surface format every WebGPU canvas accepts.
const SURFACE: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

fn js(e: impl std::fmt::Display) -> JsError {
    JsError::new(&format!("{e:#}"))
}

struct Screen {
    gpu: Gpu,
    surface: wgpu::Surface<'static>,
    presenter: Presenter,
}

#[wasm_bindgen]
pub struct Player {
    vm: Vm,
    screen: Option<Screen>,
    /// Simulation frames run so far.
    index: u32,
    /// Real time not yet spent on simulation steps.
    acc: f32,
    /// Keys held at the last frame that stepped, for the pressed/released edges.
    was: u32,
    /// Validation and other errors the device reported on its own.
    gpu_errors: Arc<AtomicU32>,
}

#[wasm_bindgen]
impl Player {
    #[wasm_bindgen(constructor)]
    pub fn new(contract_wasm: &[u8]) -> Result<Player, JsError> {
        std::panic::set_hook(Box::new(|p| web_sys::console::error_1(&p.to_string().into())));
        Ok(Player {
            vm: Vm::new(contract_wasm, ROWS).map_err(js)?,
            screen: None,
            index: 0,
            acc: 0.0,
            was: 0,
            gpu_errors: Arc::default(),
        })
    }

    /// Put a module in the `game`, `process` or `render` slot.
    pub fn load(&mut self, slot: &str, name: &str, bytes: Vec<u8>) -> Result<(), JsError> {
        let slot = Slot::ALL
            .into_iter()
            .find(|s| s.name() == slot)
            .ok_or_else(|| JsError::new(&format!("no slot `{slot}`")))?;
        self.vm.load(slot, name, bytes).map_err(js)
    }

    /// Run frame 0 and build the pipeline for what the render module draws,
    /// onto `canvas`, at the canvas's own size.
    pub async fn start(
        &mut self,
        canvas: web_sys::HtmlCanvasElement,
        contract_wgsl: String,
    ) -> Result<(), JsError> {
        self.vm.frame(0).map_err(js)?;
        let render = self.vm.module(Slot::Render).ok_or_else(|| JsError::new("no render module"))?;
        let wgsl = se_contract::wasm::section(&render.bytes, "se.wgsl").map_err(js)?;
        let wgsl = std::str::from_utf8(wgsl).map_err(js)?;
        let shader = format!("{contract_wgsl}\n{wgsl}");

        // WebGPU only: there is no WebGL fallback to slide into unnoticed.
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::BROWSER_WEBGPU,
            ..Default::default()
        });
        let (width, height) = (canvas.width(), canvas.height());
        let surface = instance
            .create_surface(wgpu::SurfaceTarget::Canvas(canvas))
            .map_err(js)?;
        let gpu =
            Gpu::from_instance(&instance, Some(&surface), &self.vm.meta, &shader, width, height)
                .await
                .map_err(js)?;
        let errors = self.gpu_errors.clone();
        gpu.device.on_uncaptured_error(Arc::new(move |e| {
            errors.fetch_add(1, Ordering::Relaxed);
            web_sys::console::error_1(&format!("wgpu: {e}").into());
        }));
        surface.configure(
            &gpu.device,
            &wgpu::SurfaceConfiguration {
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                format: SURFACE,
                width,
                height,
                present_mode: wgpu::PresentMode::Fifo,
                desired_maximum_frame_latency: 2,
                alpha_mode: wgpu::CompositeAlphaMode::Opaque,
                view_formats: vec![],
            },
        );
        let presenter = Presenter::new(&gpu, SURFACE);
        self.screen = Some(Screen { gpu, surface, presenter });
        Ok(())
    }

    /// One asset, by id: meshes and images go to the GPU, anything else into
    /// the arena as a blob. Call after `start`.
    pub fn asset(&mut self, id: u32, name: &str, bytes: &[u8]) -> Result<(), JsError> {
        self.vm.check_contract(name, bytes).map_err(js)?;
        let payload = se_contract::wasm::section(bytes, "se.asset").map_err(js)?;
        let kind = se_contract::wasm::section(bytes, "se.asset.kind")
            .ok()
            .and_then(|k| std::str::from_utf8(k).ok())
            .unwrap_or("");
        match se_gpu::resources::decode(kind, payload).map_err(js)? {
            Some(r) => self.screen.as_mut().ok_or_else(not_started)?.gpu.set_resource(id, r),
            None => {
                self.vm.put_blob(id, payload).map_err(js)?;
            }
        }
        Ok(())
    }

    /// One displayed frame: advance by whole fixed steps for `dt` seconds of
    /// real time, then draw. Returns the steps taken, so the page knows
    /// whether the keys it passed were consumed.
    pub fn frame(
        &mut self,
        dt: f32,
        held: u32,
        mouse_x: f32,
        mouse_y: f32,
        mouse_down: bool,
    ) -> Result<u32, JsError> {
        self.acc += dt.min(0.1);
        let steps = ((self.acc / se_vm::clock::STEP) as u32).min(4);
        self.acc -= steps as f32 * se_vm::clock::STEP;
        let keys = Keys::from_held(held, self.was, [mouse_x, mouse_y], mouse_down);
        self.vm.set_input(keys).map_err(js)?;
        if steps == 0 {
            self.vm.record_only().map_err(js)?;
        } else {
            self.was = held;
        }
        for _ in 0..steps {
            self.vm.frame(self.index).map_err(js)?;
            self.index += 1;
        }
        for o in self.vm.take_overruns() {
            web_sys::console::warn_1(&o.into());
        }
        self.draw()?;
        Ok(steps)
    }

    /// Exactly what `shinra shot -n frames` does after `start`, so the two
    /// pictures can be compared pixel for pixel.
    pub fn run_frames(&mut self, frames: u32) -> Result<(), JsError> {
        for f in 0..frames.max(1) {
            self.vm.frame(f).map_err(js)?;
            self.draw()?;
        }
        self.index = frames.max(1);
        Ok(())
    }

    /// The last frame drawn, RGBA8, read back from the GPU.
    pub async fn pixels(&self) -> Result<Vec<u8>, JsError> {
        let screen = self.screen.as_ref().ok_or_else(not_started)?;
        screen.gpu.pixels_async().await.map_err(js)
    }

    /// Resolves when the GPU has finished the work submitted so far.
    pub async fn done(&self) {
        if let Some(s) = &self.screen {
            s.gpu.work_done().await;
        }
    }

    /// What wgpu says it is running on.
    pub fn backend(&self) -> String {
        match &self.screen {
            Some(s) => format!("{:?} {}", s.gpu.backend, s.gpu.adapter()),
            None => "not started".to_string(),
        }
    }

    pub fn gpu_errors(&self) -> u32 {
        self.gpu_errors.load(Ordering::Relaxed)
    }

    pub fn frames(&self) -> u32 {
        self.index
    }
}

impl Player {
    fn draw(&mut self) -> Result<(), JsError> {
        // `bytes()` copies the whole memory on the web, so take it once.
        let mem = self.vm.bytes();
        let (cmds, _) = command::read(&self.vm.meta, mem).map_err(js)?;
        let s = self.screen.as_mut().ok_or_else(not_started)?;
        s.gpu.replay(&self.vm.meta, &self.vm.world, mem, &cmds).map_err(js)?;
        let frame = s.surface.get_current_texture().map_err(js)?;
        let view = frame.texture.create_view(&Default::default());
        s.presenter.present(&s.gpu, &view);
        frame.present();
        Ok(())
    }
}

fn not_started() -> JsError {
    JsError::new("call start() first")
}
