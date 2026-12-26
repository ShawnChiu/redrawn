//! What a program window lets through: all that lies below it on the stage, or only the wallpaper,
//! blurred and with its colours made stronger. The wallpaper is blurred once for all windows.
use crate::draw::Behind;
use crate::dress::Dresser;
use crate::look::State;
use crate::overlay::size;
use crate::tree::Outer;
use std::rc::{Rc, Weak};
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
    shared: Vec<Weak<Shared>>,
}

/// The blur, in pixels, and the saturation that an effect is for, and whether it has a mask.
type Kind = ([f32; 2], bool);

/// The wallpaper as all windows see it that let nothing else through.
pub struct Shared {
    kind: Kind,
    /// How much of the wallpaper is in it, from the upper left corner of the stage.
    screen: (i32, i32),
    wallpaper: Behind,
    /// Blurs what is in it.
    _layer: LayerVisual,
    surface: CompositionVisualSurface,
}

/// The glass of one window.
pub struct Pane {
    /// Its brush sees what was drawn before it: neither the window itself nor its shadow, as long as it is the lowest in its
    /// box.
    visual: SpriteVisual,
    /// Or this one shows only the wallpaper.
    wallpaper: Option<(Rc<Shared>, CompositionSurfaceBrush)>,
    /// Where it is in the box.
    at: (i32, i32),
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
            shared: vec![],
        }
    }

    /// Lets go of what windows may no longer look like.
    pub fn forget(&mut self) {
        self.effects.clear();
    }

    /// The wallpaper as windows like this one see it, if there is one that does so already.
    pub fn known(
        &mut self,
        wallpaper: &Behind,
        screen: (i32, i32),
        state: State,
    ) -> Option<Rc<Shared>> {
        self.shared.retain(|shared| shared.strong_count() > 0);
        let kind = kind(state);
        let is_it =
            |s: &Rc<Shared>| s.kind == kind && s.screen == screen && s.wallpaper.is_like(wallpaper);
        self.shared.iter().filter_map(Weak::upgrade).find(is_it)
    }

    /// The same for the first one. `wallpaper` is for this alone.
    pub fn share(
        &mut self,
        wallpaper: Behind,
        screen: (i32, i32),
        state: State,
    ) -> Result<Rc<Shared>> {
        let all = Vector2::new(screen.0 as f32, screen.1 as f32);
        let layer = self.compositor.CreateLayerVisual()?;
        layer.SetSize(all)?;
        wallpaper.seen_from(0, 0)?;
        let inside = wallpaper.visual.cast::<Visual>()?;
        layer.Children()?.InsertAtTop(&inside)?;
        // It gives the brush what is in it.
        layer.SetEffect(&self.brush(kind(state))?)?;
        let surface = self.compositor.CreateVisualSurface()?;
        surface.SetSourceVisual(&layer)?;
        surface.SetSourceSize(all)?;
        let new = Rc::new(Shared {
            kind: kind(state),
            screen,
            wallpaper,
            _layer: layer,
            surface,
        });
        self.shared.push(Rc::downgrade(&new));
        Ok(new)
    }

    /// How often the wallpaper is blurred.
    #[cfg(test)]
    pub fn count(&self) -> usize {
        self.shared.iter().filter(|s| s.strong_count() > 0).count()
    }

    /// `wallpaper` is what it shows if it is not to be all that is below it.
    pub fn pane(&self, outer: &Outer, wallpaper: Option<Rc<Shared>>) -> Result<Pane> {
        let Outer::Box(outer) = outer else {
            return Err(E_NOTIMPL.into());
        };
        let visual = self.compositor.CreateSpriteVisual()?;
        let wallpaper = match wallpaper {
            Some(shared) => {
                let surface = &shared.surface;
                let brush = self.compositor.CreateSurfaceBrushWithSurface(surface)?;
                brush.SetStretch(CompositionStretch::None)?;
                brush.SetHorizontalAlignmentRatio(0.0)?;
                brush.SetVerticalAlignmentRatio(0.0)?;
                Some((shared, brush))
            }
            None => None,
        };
        visual.SetBorderMode(CompositionBorderMode::Soft)?;
        outer.Children()?.InsertAtBottom(&visual)?;
        Ok(Pane {
            visual,
            wallpaper,
            at: (0, 0),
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
        let known = (frame, seen, state);
        // Beyond the screen there is nothing to be seen, which would show in the blur. And it
        // may not be larger than the window in order to see more: DWM does not draw it again
        // when only something beside the window changes. The wallpaper is blurred already.
        let seen = if pane.wallpaper.is_some() {
            frame
        } else {
            seen
        };
        let (left, top) = (seen.left as f32, seen.top as f32);
        let (w, h) = size(&seen);
        let seen_size = Vector2::new(w.max(0) as f32, h.max(0) as f32);
        pane.visual.SetOffset(Vector3::new(left, top, 0.0))?;
        pane.visual.SetSize(seen_size)?;
        pane.at = (seen.left, seen.top);
        // Only below the picture: the border lies on what is really behind the window.
        let (w, h) = size(&frame);
        let edge = state.border();
        let clip = dresser.clip(w as f32, h as f32, state)?;
        clip.SetOffset(Vector2::new(
            frame.left as f32 + edge - left,
            frame.top as f32 + edge - top,
        ))?;
        pane.visual.SetClip(&clip)?;
        pane.fitted = Some(known);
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
        (at, (w, h)): ((i32, i32), (i32, i32)),
        state: State,
    ) -> Result<()> {
        self.paint(pane, state, Some(mask))?;
        let offset = Vector3::new(at.0 as f32, at.1 as f32, 0.0);
        pane.visual.SetOffset(offset)?;
        pane.visual.SetSize(Vector2::new(w as f32, h as f32))?;
        pane.visual.SetClip(None)?;
        pane.at = at;
        pane.fitted = None;
        pane.seen_from(-at.0, -at.1)
    }

    fn paint(
        &mut self,
        pane: &mut Pane,
        state: State,
        mask: Option<&CompositionDrawingSurface>,
    ) -> Result<()> {
        let kind = (kind(state).0, mask.is_some());
        if pane.kind == Some(kind) {
            return Ok(());
        }
        let mask = match mask {
            Some(surface) => {
                let mask = self.compositor.CreateSurfaceBrushWithSurface(surface)?;
                mask.SetStretch(CompositionStretch::None)?;
                Some(mask)
            }
            None => None,
        };
        let brush: CompositionBrush = match (&pane.wallpaper, mask) {
            (Some((_, wallpaper)), None) => wallpaper.cast()?,
            (Some((_, wallpaper)), Some(mask)) => {
                let brush = self.compositor.CreateMaskBrush()?;
                brush.SetSource(wallpaper)?;
                brush.SetMask(&mask)?;
                brush.cast()?
            }
            (None, mask) => {
                let brush = self.brush(kind)?;
                let behind = self.compositor.CreateBackdropBrush()?;
                brush.SetSourceParameter(&BEHIND.into(), &behind)?;
                if let Some(mask) = &mask {
                    brush.SetSourceParameter(&MASK.into(), mask)?;
                }
                brush.cast()?
            }
        };
        pane.visual.SetBrush(&brush)?;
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

/// How the glass of a window blurs what lies below it.
fn kind(state: State) -> Kind {
    // Direct2D knows no wider blur.
    let blur = (state.look.blur * state.scale()).min(250.0);
    ([blur, state.look.blur_saturation], false)
}

impl Pane {
    /// Whether it shows that, or all that is below it.
    pub fn shows(&self, wallpaper: Option<&Rc<Shared>>) -> bool {
        match (&self.wallpaper, wallpaper) {
            (Some((known, _)), Some(wallpaper)) => Rc::ptr_eq(known, wallpaper),
            (None, None) => true,
            _ => false,
        }
    }

    /// Puts the wallpaper in it where it belongs, for a box that is at this point of the stage.
    pub fn seen_from(&self, x: i32, y: i32) -> Result<()> {
        let (x, y) = ((x + self.at.0) as f32, (y + self.at.1) as f32);
        match &self.wallpaper {
            Some((_, brush)) => brush.SetOffset(Vector2::new(-x, -y)),
            None => Ok(()),
        }
    }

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
