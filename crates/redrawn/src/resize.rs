//! An HLSL file of the user's that draws a window while its size changes.
use crate::contents::Contents;
use crate::files::{Sheet, Sort, Tools, larger, seed, surface};
use crate::look::State;
use crate::shader::CORNERS;
use crate::turn::Id;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;
use windows::Win32::Graphics::Direct3D11::ID3D11PixelShader;
use windows::Win32::Graphics::DirectComposition::*;
use windows::core::Result;

pub const SORT: Sort = Sort {
    declarations: DECLARATIONS,
    corners: CORNERS,
    before: SPREAD,
};

/// The numbers are named as in the files that windows go through all the time.
const DECLARATIONS: &str = "
Texture2D redrawn_old : register(t0);
Texture2D redrawn_new : register(t1);
SamplerState redrawn_smooth : register(s0);
cbuffer _redrawn_cbuffer : register(b0)
{
    float redrawn_progress; float redrawn_scale; float2 redrawn_size;
    float2 redrawn_old_size; float2 redrawn_new_size;
    float redrawn_active; float redrawn_dark; float redrawn_seed;
};
#line 1
";

/// Fills a picture from one of another size. Beyond the last pixels of that, it is as they are.
const SPREAD: &str = "
Texture2D Old : register(t0);
cbuffer Window : register(b0) { float4 Unused; float2 OldSize; };
float4 main(float4 at : SV_Position) : SV_Target { return Old[min(at.xy, OldSize - 1)]; }";

/// A window on its way to another size.
pub struct Resizing {
    tools: Arc<Tools>,
    seed: Rc<f32>,
    old: Sheet,
    /// Until there are new contents, the old ones.
    new: Sheet,
    /// When the picture came that is in `new`.
    at: Option<Instant>,
    /// What is drawn, and where it is shown from. The window may be smaller.
    drawn: Sheet,
    pub surface: IDCompositionSurface,
    /// See `Picture::copy`. That of new contents goes by the scale that the window has when they come.
    pub cut: (i32, i32),
}

/// What such a file is told, in the order of `DECLARATIONS`. The sizes are that of the window, and of `redrawn_old` and
/// `redrawn_new`.
pub fn numbers(
    (progress, seed): (f32, f32),
    (scale, active, dark): (f32, f32, bool),
    sizes: [(i32, i32); 3],
) -> [f32; 11] {
    let [(w, h), old, new] = sizes.map(|(w, h)| (w as f32, h as f32));
    let dark = dark as u8 as f32;
    [
        progress, scale, w, h, old.0, old.1, new.0, new.1, active, dark, seed,
    ]
}

fn draw(
    tools: &Tools,
    shader: &ID3D11PixelShader,
    [old, new]: [&Sheet; 2],
    (to, size): (&Sheet, (i32, i32)),
    (progress, seed, state): (f32, f32, Option<&State>),
) -> Result<()> {
    let state = state.map_or((1.0, 0.0, false), |s| {
        (s.scale(), s.active as u8 as f32, s.dark)
    });
    let sizes = [size, old.size, new.size];
    let numbers = numbers((progress, seed), state, sizes);
    let from = [old.from.clone(), new.from.clone()];
    tools.draw(shader, &from, (to, size), &numbers)
}

/// The same contents in another size.
fn spread(tools: &Tools, from: &Sheet, size: (i32, i32)) -> Result<Sheet> {
    let to = Sheet::new(&tools.device, size)?;
    let numbers = (0.0, 0.0, None);
    draw(tools, &tools.before, [from, from], (&to, size), numbers)?;
    Ok(to)
}

impl Resizing {
    /// From the size of its last contents to the size `to`.
    pub fn new(
        window: Id,
        tools: Arc<Tools>,
        dcomp: &IDCompositionDesktopDevice,
        last: &Contents,
        to: (i32, i32),
        cut: (i32, i32),
    ) -> Result<Self> {
        let old = Sheet::new(&tools.device, last.size())?;
        last.copy(&tools.context, &old, cut)?;
        let room = larger(old.size, to);
        Ok(Self {
            new: spread(&tools, &old, to)?,
            old,
            at: None,
            drawn: Sheet::new(&tools.device, room)?,
            surface: surface(dcomp, room)?,
            // The change before went to another size.
            seed: seed((window, (to.0 as u64) << 32 | to.1 as u64)),
            cut,
            tools,
        })
    }

    /// The window has got yet another size.
    pub fn go_to(&mut self, size: (i32, i32)) -> Result<()> {
        if size != self.new.size {
            self.new = spread(&self.tools, &self.new, size)?;
        }
        Ok(())
    }

    /// The program has painted. If that cannot be had right now, older contents will do.
    pub fn take(&mut self, new: &Contents) {
        let at = Some(new.at());
        if new.size() == self.new.size && self.at != at {
            let done = new.copy(&self.tools.context, &self.new, self.cut);
            self.at = if done.is_ok() { at } else { self.at };
        }
    }

    /// True if there is another surface.
    pub fn draw(
        &mut self,
        dcomp: &IDCompositionDesktopDevice,
        size: (i32, i32),
        progress: f32,
        state: Option<&State>,
    ) -> Result<bool> {
        let tools = &self.tools;
        let room = larger(self.drawn.size, size);
        let is_too_small = room != self.drawn.size;
        if is_too_small {
            self.drawn = Sheet::new(&tools.device, room)?;
            self.surface = surface(dcomp, room)?;
        }
        let from = [&self.old, &self.new];
        let to = (&self.drawn, size);
        let numbers = (progress, *self.seed, state);
        draw(tools, &tools.shader, from, to, numbers)?;
        self.drawn.show(&tools.context, &self.surface)?;
        Ok(is_too_small)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shader::Compiled;

    #[test]
    fn the_examples_are_good() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/examples/shaders");
        let mut names = vec![];
        for of in ["resize", "transition"] {
            for file in std::fs::read_dir(format!("{folder}/{of}")).unwrap() {
                let file = file.unwrap();
                let name = file.file_name().into_string().unwrap();
                let source = std::fs::read(file.path()).unwrap();
                if let Err(e) = Compiled::new(&source, &name, DECLARATIONS) {
                    panic!("{e}");
                }
                names.push(name);
            }
        }
        names.sort();
        assert_eq!(names, ["crop.hlsl", "spread.hlsl", "wipe.hlsl"]);
        assert!(Compiled::new(SPREAD.as_bytes(), "spread", "").is_ok());
    }
}
