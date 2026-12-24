//! What a program window lets through: all that lies below it on the stage, or only the wallpaper,
//! blurred and with its colours made stronger.
use crate::draw::Behind;
use crate::dress::Dresser;
use crate::look::State;
use crate::overlay::size;
use crate::tree::Outer;
use windows::Foundation::{IPropertyValue, PropertyValue};
use windows::Graphics::Effects::*;
use windows::UI::Composition::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D1_BORDER_MODE_HARD;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::System::WinRT::Graphics::Direct2D::*;
use windows::core::*;
use windows_numerics::{Vector2, Vector3};

/// The name under which the effect knows its input.
const BEHIND: &str = "behind";

pub struct Glass {
    compositor: Compositor,
    /// With the blur, in pixels, and the saturation that each is for.
    effects: Vec<([f32; 2], CompositionEffectFactory)>,
}

/// The glass of one window.
pub struct Pane {
    /// A sprite whose brush sees what was drawn before it: neither the window itself nor its
    /// shadow, as long as it is the lowest in its box. Or a layer that blurs what is in it.
    visual: Visual,
    /// What is in the layer: a picture of the wallpaper for this window alone.
    pub wallpaper: Option<Behind>,
    /// Those of its effect.
    kind: Option<[f32; 2]>,
    /// The frame, the part of it on the screen, and the state that it was made for.
    fitted: Option<(RECT, RECT, State)>,
}

impl Glass {
    pub fn new(compositor: Compositor) -> Self {
        Self {
            compositor,
            effects: vec![],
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
        dresser: &Dresser,
        frame: RECT,
        seen: RECT,
        state: State,
    ) -> Result<()> {
        if pane.fitted == Some((frame, seen, state)) {
            return Ok(());
        }
        let look = state.look;
        // Direct2D knows no wider blur.
        let kind = [(look.blur * state.scale()).min(250.0), look.blur_saturation];
        if pane.kind != Some(kind) {
            let brush = self.brush(kind)?;
            if pane.wallpaper.is_some() {
                // It gives the brush what is in it.
                pane.visual.cast::<LayerVisual>()?.SetEffect(&brush)?;
            } else {
                let behind = self.compositor.CreateBackdropBrush()?;
                brush.SetSourceParameter(&BEHIND.into(), &behind)?;
                pane.visual.cast::<SpriteVisual>()?.SetBrush(&brush)?;
            }
            pane.kind = Some(kind);
        }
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
        let radius = look.radius * state.scale() - edge;
        let clip = dresser.clip(w as f32 - 2.0 * edge, h as f32 - 2.0 * edge, radius, look)?;
        clip.SetOffset(Vector2::new(
            frame.left as f32 + edge - left,
            frame.top as f32 + edge - top,
        ))?;
        pane.visual.SetClip(&clip)?;
        pane.fitted = Some((frame, seen, state));
        Ok(())
    }

    fn brush(&mut self, kind: [f32; 2]) -> Result<CompositionEffectBrush> {
        if let Some((_, factory)) = self.effects.iter().find(|(of, _)| *of == kind) {
            return factory.CreateBrush();
        }
        let effect = effect(kind[0], kind[1])?;
        let factory = self.compositor.CreateEffectFactory(&effect)?;
        let brush = factory.CreateBrush();
        self.effects.push((kind, factory));
        brush
    }
}

impl Pane {
    pub fn remove(self, outer: &Outer) -> Result<()> {
        match outer {
            Outer::Box(outer) => outer.Children()?.Remove(&self.visual),
            Outer::Plain(_) => Ok(()),
        }
    }
}

fn effect(blur: f32, saturation: f32) -> Result<IGraphicsEffect> {
    let source = CompositionEffectSourceParameter::Create(&BEHIND.into())?;
    let blurred: IGraphicsEffect = Effect {
        name: "blur",
        id: CLSID_D2D1GaussianBlur,
        source: source.cast()?,
        properties: vec![
            PropertyValue::CreateSingle(blur)?.cast()?,
            PropertyValue::CreateUInt32(D2D1_GAUSSIANBLUR_OPTIMIZATION_BALANCED.0 as u32)?
                .cast()?,
            PropertyValue::CreateUInt32(D2D1_BORDER_MODE_HARD.0 as u32)?.cast()?,
        ],
    }
    .into();
    let saturated = Effect {
        name: "saturation",
        id: CLSID_D2D1Saturation,
        source: blurred.cast()?,
        properties: vec![PropertyValue::CreateSingle(saturation)?.cast()?],
    };
    Ok(saturated.into())
}

/// How Windows.UI.Composition takes an effect of Direct2D.
#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct Effect {
    /// Two in one chain may not have the same.
    name: &'static str,
    id: GUID,
    source: IGraphicsEffectSource,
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

    fn GetSource(&self, _: u32) -> Result<IGraphicsEffectSource> {
        Ok(self.source.clone())
    }

    fn GetSourceCount(&self) -> Result<u32> {
        Ok(1)
    }
}
