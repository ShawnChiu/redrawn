//! What a program window lets through: all that lies below it on the stage, or only the wallpaper,
//! blurred and with its colours made stronger.
use crate::draw::Behind;
use crate::dress::Dresser;
use crate::look::State;
use crate::overlay::size;
use crate::tree::Outer;
use windows::Foundation::{IPropertyValue, PropertyValue, Size};
use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
use windows::Graphics::Effects::*;
use windows::UI::Composition::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D1_BORDER_MODE_HARD;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D11::ID3D11Device;
use windows::Win32::System::WinRT::Composition::ICompositorInterop;
use windows::Win32::System::WinRT::Graphics::Direct2D::*;
use windows::core::*;
use windows_numerics::{Vector2, Vector3};

/// The names under which the effect knows its input, and what says where that is seen while a file draws the window.
const BEHIND: &str = "behind";
const MASK: &str = "mask";

pub struct Glass {
    compositor: Compositor,
    effects: Vec<(Kind, CompositionEffectFactory)>,
    /// What masks are drawn with.
    drawing: Option<CompositionGraphicsDevice>,
}

/// The blur, in pixels, and the saturation that an effect is for, and whether it has a mask.
type Kind = ([f32; 2], bool);

/// The glass of one window.
pub struct Pane {
    /// A sprite whose brush sees what was drawn before it: neither the window itself nor its
    /// shadow, as long as it is the lowest in its box. Or a layer that blurs what is in it.
    visual: Visual,
    /// What is in the layer: a picture of the wallpaper for this window alone.
    pub wallpaper: Option<Behind>,
    /// Those of its effect.
    kind: Option<Kind>,
    /// The frame, the part of it on the screen, and the state that it was made for.
    fitted: Option<(RECT, RECT, State)>,
}

impl Glass {
    pub fn new(compositor: Compositor) -> Self {
        Self {
            compositor,
            effects: vec![],
            drawing: None,
        }
    }

    /// Lets go of what windows may no longer look like.
    pub fn forget(&mut self) {
        self.effects.clear();
    }

    pub fn pane(&self, outer: &Outer, wallpaper: Option<Behind>) -> Result<Pane> {
        let Outer::Box(outer) = outer else {
            return Err(E_NOTIMPL.into());
        };
        let visual: Visual = if let Some(wallpaper) = &wallpaper {
            let layer = self.compositor.CreateLayerVisual()?;
            let inside = wallpaper.visual.cast::<Visual>()?;
            layer.Children()?.InsertAtTop(&inside)?;
            layer.cast()?
        } else {
            self.compositor.CreateSpriteVisual()?.cast()?
        };
        visual.SetBorderMode(CompositionBorderMode::Soft)?;
        outer.Children()?.InsertAtBottom(&visual)?;
        Ok(Pane {
            visual,
            wallpaper,
            kind: None,
            fitted: None,
        })
    }

    /// `frame` is where the window's frame is and `seen` the part of it on the screen, both in the
    /// coordinates of the box.
    pub fn fit(
        &mut self,
        pane: &mut Pane,
        dresser: &mut Dresser,
        frame: RECT,
        seen: RECT,
        state: State,
    ) -> Result<()> {
        if pane.fitted == Some((frame, seen, state)) {
            return Ok(());
        }
        self.paint(pane, state, None)?;
        // Beyond the screen there is nothing to be seen, which would show in the blur. And it
        // may not be larger than the window in order to see more: DWM does not draw it again
        // when only something beside the window changes.
        let (left, top) = (seen.left as f32, seen.top as f32);
        let (w, h) = size(&seen);
        let seen_size = Vector2::new(w.max(0) as f32, h.max(0) as f32);
        pane.visual.SetOffset(Vector3::new(left, top, 0.0))?;
        pane.visual.SetSize(seen_size)?;
        let (w, h) = size(&frame);
        // Only below the picture: the border lies on what is really behind the window.
        let edge = state.border();
        let clip = dresser.clip(w as f32, h as f32, state)?;
        clip.SetOffset(Vector2::new(
            frame.left as f32 + edge - left,
            frame.top as f32 + edge - top,
        ))?;
        pane.visual.SetClip(&clip)?;
        pane.fitted = Some((frame, seen, state));
        Ok(())
    }

    /// Something of this size to draw a mask on.
    pub fn surface(
        &mut self,
        device: &ID3D11Device,
        (w, h): (i32, i32),
    ) -> Result<CompositionDrawingSurface> {
        if self.drawing.is_none() {
            let interop: ICompositorInterop = self.compositor.cast()?;
            self.drawing = Some(unsafe { interop.CreateGraphicsDevice(device)? });
        }
        let size = Size {
            Width: w as f32,
            Height: h as f32,
        };
        let format = DirectXPixelFormat::B8G8R8A8UIntNormalized;
        let drawing = self.drawing.as_ref().ok_or(Error::empty())?;
        drawing.CreateDrawingSurface(size, format, DirectXAlphaMode::Premultiplied)
    }

    /// Lets the pane be seen as far as `mask` is opaque, which is as large as the screen. `at` is where that begins, in the
    /// coordinates of the box.
    pub fn mask(
        &mut self,
        pane: &mut Pane,
        mask: &CompositionDrawingSurface,
        (at, screen): (Vector2, Vector2),
        state: State,
    ) -> Result<()> {
        self.paint(pane, state, Some(mask))?;
        pane.visual.SetOffset(Vector3::new(at.X, at.Y, 0.0))?;
        pane.visual.SetSize(screen)?;
        pane.visual.SetClip(None)?;
        pane.fitted = None;
        if let Some(wallpaper) = &pane.wallpaper {
            wallpaper.seen_from(0, 0)?;
        }
        Ok(())
    }

    fn paint(
        &mut self,
        pane: &mut Pane,
        state: State,
        mask: Option<&CompositionDrawingSurface>,
    ) -> Result<()> {
        let look = state.look;
        // Direct2D knows no wider blur.
        let blur = (look.blur * state.scale()).min(250.0);
        let kind = ([blur, look.blur_saturation], mask.is_some());
        if pane.kind == Some(kind) {
            return Ok(());
        }
        let brush = self.brush(kind)?;
        if let Some(mask) = mask {
            let mask = self.compositor.CreateSurfaceBrushWithSurface(mask)?;
            mask.SetStretch(CompositionStretch::None)?;
            brush.SetSourceParameter(&MASK.into(), &mask)?;
        }
        if pane.wallpaper.is_some() {
            // It gives the brush what is in it.
            pane.visual.cast::<LayerVisual>()?.SetEffect(&brush)?;
        } else {
            let behind = self.compositor.CreateBackdropBrush()?;
            brush.SetSourceParameter(&BEHIND.into(), &behind)?;
            pane.visual.cast::<SpriteVisual>()?.SetBrush(&brush)?;
        }
        pane.kind = Some(kind);
        Ok(())
    }

    fn brush(&mut self, kind: Kind) -> Result<CompositionEffectBrush> {
        if let Some((_, factory)) = self.effects.iter().find(|(of, _)| *of == kind) {
            return factory.CreateBrush();
        }
        let effect = effect(kind)?;
        let factory = self.compositor.CreateEffectFactory(&effect)?;
        let brush = factory.CreateBrush();
        self.effects.push((kind, factory));
        brush
    }
}

impl Pane {
    /// If it has a mask, it has it no longer, and is to be fitted again.
    pub fn unmask(&mut self) {
        if self.kind.is_some_and(|(_, has_mask)| has_mask) {
            (self.kind, self.fitted) = (None, None);
        }
    }

    pub fn remove(self, outer: &Outer) -> Result<()> {
        match outer {
            Outer::Box(outer) => outer.Children()?.Remove(&self.visual),
            Outer::Plain(_) => Ok(()),
        }
    }
}

fn effect(([blur, saturation], has_mask): Kind) -> Result<IGraphicsEffect> {
    let source = CompositionEffectSourceParameter::Create(&BEHIND.into())?;
    let blurred: IGraphicsEffect = Effect {
        name: "blur",
        id: CLSID_D2D1GaussianBlur,
        sources: vec![source.cast()?],
        properties: vec![
            PropertyValue::CreateSingle(blur)?.cast()?,
            PropertyValue::CreateUInt32(D2D1_GAUSSIANBLUR_OPTIMIZATION_BALANCED.0 as u32)?
                .cast()?,
            PropertyValue::CreateUInt32(D2D1_BORDER_MODE_HARD.0 as u32)?.cast()?,
        ],
    }
    .into();
    let saturated: IGraphicsEffect = Effect {
        name: "saturation",
        id: CLSID_D2D1Saturation,
        sources: vec![blurred.cast()?],
        properties: vec![PropertyValue::CreateSingle(saturation)?.cast()?],
    }
    .into();
    if !has_mask {
        return Ok(saturated);
    }
    let mask = CompositionEffectSourceParameter::Create(&MASK.into())?;
    let masked = Effect {
        name: "masked",
        id: CLSID_D2D1AlphaMask,
        sources: vec![saturated.cast()?, mask.cast()?],
        properties: vec![],
    };
    Ok(masked.into())
}

/// How Windows.UI.Composition takes an effect of Direct2D.
#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct Effect {
    /// Two in one chain may not have the same.
    name: &'static str,
    id: GUID,
    sources: Vec<IGraphicsEffectSource>,
    /// In the order of Direct2D's indices.
    properties: Vec<IPropertyValue>,
}

impl IGraphicsEffectSource_Impl for Effect_Impl {}

impl IGraphicsEffect_Impl for Effect_Impl {
    fn Name(&self) -> Result<HSTRING> {
        Ok(self.name.into())
    }

    fn SetName(&self, _: &HSTRING) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
}

impl IGraphicsEffectD2D1Interop_Impl for Effect_Impl {
    fn GetEffectId(&self) -> Result<GUID> {
        Ok(self.id)
    }

    fn GetNamedPropertyMapping(
        &self,
        _: &PCWSTR,
        _: *mut u32,
        _: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> Result<()> {
        Err(E_INVALIDARG.into())
    }

    fn GetPropertyCount(&self) -> Result<u32> {
        Ok(self.properties.len() as u32)
    }

    fn GetProperty(&self, index: u32) -> Result<IPropertyValue> {
        let property = self.properties.get(index as usize);
        property.cloned().ok_or(E_BOUNDS.into())
    }

    fn GetSource(&self, index: u32) -> Result<IGraphicsEffectSource> {
        let source = self.sources.get(index as usize);
        source.cloned().ok_or(E_BOUNDS.into())
    }

    fn GetSourceCount(&self) -> Result<u32> {
        Ok(self.sources.len() as u32)
    }
}
