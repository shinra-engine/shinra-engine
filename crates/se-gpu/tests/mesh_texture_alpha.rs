//! A mesh draw that also names a texture samples it at the mesh's own UV,
//! and the pipeline's existing alpha-blend state composites that sample
//! against whatever the pass already drew -- the combination `mesh_draw.rs`
//! (no texture) and `texture_draw.rs` (no mesh) each separately prove but
//! neither exercises together.

use anyhow::Result;
use se_gpu::command::{Command, BEGIN_PASS, DRAW_INSTANCED, END_PASS};
use se_gpu::resources::{MeshData, Resource};
use se_gpu::Gpu;
use se_vm::Vm;
use std::path::PathBuf;

// Same screen-space mapping `texture_draw.rs` samples a fullscreen quad
// with (`p` in 0..1, `uv = (p.x, 1 - p.y)`), but driven by `MeshVertex.uv`
// instead of a vertex-index trick, so a real mesh's UV attribute is what is
// under test.
const SHADER: &str = r#"
struct VsOut { @builtin(position) clip: vec4<f32>, @location(0) uv: vec2<f32> };
@vertex
fn vs_main(inst: TransformInstance, v: MeshVertex) -> VsOut {
    var o: VsOut;
    o.clip = vec4<f32>(v.pos.xy + inst.pos.xy, 0.0, 1.0);
    o.uv = v.uv;
    return o;
}
@fragment
fn fs_main(i: VsOut) -> @location(0) vec4<f32> { return textureSample(se_tex, se_samp, i.uv); }
"#;

fn cmd(kind: u32) -> Command {
    Command {
        kind,
        vertices: 0,
        shader: 0,
        column: u32::MAX,
        count: 0,
        uniform_off: 0,
        uniform_len: 0,
        mesh: u32::MAX,
        texture: u32::MAX,
        clear: [0.0, 0.0, 0.0, 1.0],
        target: 0,
        sample: 0,
        render_flags: 0,
    }
}

/// A full-viewport quad, built directly as `[pos.xyz, normal.xyz, uv.xy]`
/// (task-303's 8-float shape) rather than via `parse_obj`, so the corner UVs
/// below are exactly the values the shader sees -- no OBJ V-flip involved.
/// Corner UVs are the four `texture_draw.rs`-style quadrant corners
/// `(0,0)`, `(1,0)`, `(1,1)`, `(0,1)`, assigned so the same screen position
/// -> UV -> texel correspondence `texture_draw.rs` established still holds.
fn quad() -> MeshData {
    let v = |x: f32, y: f32, u: f32, w: f32| [x, y, 0.0, 0.0, 0.0, 1.0, u, w];
    let (bl, br, tr, tl) = (v(-1.0, -1.0, 0.0, 1.0), v(1.0, -1.0, 1.0, 1.0), v(1.0, 1.0, 1.0, 0.0), v(-1.0, 1.0, 0.0, 0.0));
    MeshData { vertices: vec![bl, br, tr, bl, tr, tl] }
}

/// A 2x2 texture whose RGB is white at every texel -- only alpha varies --
/// so a blended pixel's departure from white is attributable to alpha alone.
/// `alphas` is `[top-left, top-right, bottom-left, bottom-right]`, matching
/// `texture_draw.rs`'s own `colours` quadrant order.
fn texture(alphas: [u8; 4]) -> Result<Resource> {
    let colours: Vec<u8> = alphas.iter().flat_map(|&a| [255, 255, 255, a]).collect();
    let img = image::RgbaImage::from_raw(2, 2, colours).unwrap();
    let mut png = std::io::Cursor::new(Vec::new());
    img.write_to(&mut png, image::ImageFormat::Png)?;
    Ok(se_gpu::resources::decode("png", png.get_ref())?.unwrap())
}

#[test]
fn a_mesh_draw_with_a_bound_texture_blends_its_alpha() -> Result<()> {
    let wit = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../se-contract/tests/game1.wit");
    let g = se_contract::generate(&wit)?;
    let column = g.contract.components().iter().position(|r| r.name == "transform").unwrap() as u32;
    let vm = Vm::new(&g.module, 128)?;
    let mut gpu = Gpu::new(&vm.meta, &format!("{}\n{SHADER}", g.wgsl), 64, 64)?;
    gpu.set_resource(0, Resource::Mesh(quad()));
    gpu.set_resource(1, texture([255, 0, 128, 128])?);

    let pass = Command { clear: [0.0, 0.0, 1.0, 1.0], ..cmd(BEGIN_PASS) };
    let draw = Command { kind: DRAW_INSTANCED, column, count: 1, mesh: 0, texture: 1, ..cmd(0) };
    gpu.replay(&vm.meta, &vm.world, vm.bytes(), &[pass, draw, cmd(END_PASS)])?;
    let px = gpu.pixels()?;
    let at = |x: usize, y: usize| &px[(y * 64 + x) * 4..(y * 64 + x) * 4 + 4];
    let near = |got: &[u8], want: [u8; 4]| got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 16);

    // top-left (alpha 255): the texture's own white shows outright.
    assert!(near(at(16, 16), [255, 255, 255, 255]), "opaque texel: {:?}", at(16, 16));
    // top-right (alpha 0): fully transparent, the blue clear colour alone shows.
    assert!(near(at(48, 16), [0, 0, 255, 255]), "transparent texel: {:?}", at(48, 16));
    // bottom-left/bottom-right (alpha 128, ~0.5): strictly between white and blue,
    // not equal to either -- the signal that alpha is actually reaching the blend
    // stage rather than being ignored (which would read as solid white).
    for (x, y) in [(16, 48), (48, 48)] {
        let got = at(x, y);
        assert!(near(got, [128, 128, 255, 255]), "mid-alpha texel at ({x},{y}): {got:?}");
        assert!(got[0] < 240 && got[0] > 15, "mid-alpha texel at ({x},{y}) is not a blend: {got:?}");
    }
    Ok(())
}
