//! What a program window lets through: all that lies below it on the stage, or only the wallpaper,
//! blurred and with its colours made stronger. The wallpaper is blurred once for all windows. And
//! what is in the window itself, for both are seen through the same mask.
use crate::draw::Behind;
use crate::dress::{Dresser, Mask};
use crate::files::Sheet;
use crate::look::{Form, State};
use crate::overlay::size;
use crate::tree::Outer;
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use windows::Foundation::{IPropertyValue, PropertyValue, Size};
use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
use windows::Graphics::Effects::*;
use windows::UI::Composition::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D1_BORDER_MODE_HARD;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D11::ID3D11Device;
use windows::Win32::Graphics::DirectComposition::IDCompositionVisual;
use windows::Win32::System::WinRT::Composition::ICompositorInterop;
use windows::Win32::System::WinRT::Graphics::Direct2D::*;
use windows::core::*;
use windows_collections::IIterable;
use windows_numerics::{Vector2, Vector3};

/// The names under which the effect knows its input, and what says where that is seen.
const BEHIND: &str = "behind";
const MASK: &str = "mask";
/// Those of its two numbers, by which each brush can be given others at any time.
const BLUR: &str = "blur.BlurAmount";
const SATURATION: &str = "saturation.Saturation";
/// So many masks are kept.
const MOST: usize = 64;
/// The surface of a window grows by so many pixels at a time.
const ROOM: u32 = 128;

pub struct Glass {
    compositor: Compositor,
    device: ID3D11Device,
    /// The effect without a mask and with one. Making it takes long.
    effects: [Option<CompositionEffectFactory>; 2],
    /// What masks are drawn with.
    drawing: Option<CompositionGraphicsDevice>,
    /// Opaque where the contents of a window are, by its form and by those of its sides that have no room for whole corners.
    /// And how wide the mask is.
    corners: HashMap<(Form, [i32; 2]), (CompositionBrush, i32)>,
    shared: Vec<Weak<Shared>>,
}

/// The blur, in pixels, and the saturation.
type Kind = [f32; 2];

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
    /// Those of its effect, and where it is seen.
    kind: Option<(Kind, Option<CompositionBrush>)>,
    /// As a file has drawn that.
    drawn: Option<CompositionBrush>,
    /// The frame, the part of it on the screen, and the state that it was made for.
    fitted: Option<(RECT, RECT, State)>,
}

/// What is in one window. DWM draws that only when something in it changes, and then shows it as one picture: all else that
/// cuts a window out or lets something shine through it costs a surface of its size in every frame.
pub struct Front {
    /// Above the border and the shadow, which are made to lie below the picture.
    visual: SpriteVisual,
    holds: ContainerVisual,
    surface: CompositionVisualSurface,
    brush: CompositionMaskBrush,
    fitted: Option<(RECT, Form)>,
}

impl Glass {
    pub fn new(compositor: Compositor, device: ID3D11Device) -> Self {
        Self {
            compositor,
            device,
            effects: [None, None],
            drawing: None,
            corners: HashMap::new(),
            shared: vec![],
        }
    }

    /// Lets go of what windows may no longer look like.
    pub fn forget(&mut self) {
        self.corners.clear();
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
        layer.SetEffect(&self.brush(false, kind(state))?)?;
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
            drawn: None,
            fitted: None,
        })
    }

    /// Takes `contents` out of the tree. They are seen above `below`, which is in `outer`.
    pub fn front(
        &self,
        outer: &Outer,
        below: &Visual,
        contents: &IDCompositionVisual,
    ) -> Result<Front> {
        let Outer::Box(outer) = outer else {
            return Err(E_NOTIMPL.into());
        };
        let holds = self.compositor.CreateContainerVisual()?;
        holds.Children()?.InsertAtTop(&contents.cast::<Visual>()?)?;
        let surface = self.compositor.CreateVisualSurface()?;
        surface.SetSourceVisual(&holds)?;
        // Always read evenly, for so is the mask then.
        let picture = self.compositor.CreateSurfaceBrushWithSurface(&surface)?;
        picture.SetStretch(CompositionStretch::None)?;
        picture.SetHorizontalAlignmentRatio(0.0)?;
        picture.SetVerticalAlignmentRatio(0.0)?;
        let brush = self.compositor.CreateMaskBrush()?;
        brush.SetSource(&picture)?;
        let visual = self.compositor.CreateSpriteVisual()?;
        visual.SetBrush(&brush)?;
        outer.Children()?.InsertAbove(&visual, below)?;
        Ok(Front {
            visual,
            holds,
            surface,
            brush,
            fitted: None,
        })
    }

    /// `frame` is as in `fit`, and where the contents have their origin.
    pub fn fit_front(
        &mut self,
        front: &mut Front,
        dresser: &mut Dresser,
        frame: RECT,
        state: State,
    ) -> Result<()> {
        let wanted = Some((frame, state.form()));
        if front.fitted == wanted {
            return Ok(());
        }
        let (w, h) = size(&frame);
        front
            .brush
            .SetMask(&self.corners(dresser, state, (w, h))?)?;
        // With a new surface for each size, DWM leaves out frames when many windows change theirs.
        let [room_w, room_h] =
            [w, h].map(|side| (side.max(0) as u32).next_multiple_of(ROOM) as f32);
        front.surface.SetSourceSize(Vector2::new(room_w, room_h))?;
        let all = Vector2::new(w.max(0) as f32, h.max(0) as f32);
        front.visual.SetSize(all)?;
        let offset = Vector3::new(frame.left as f32, frame.top as f32, 0.0);
        front.visual.SetOffset(offset)?;
        front.fitted = wanted;
        Ok(())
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
        if seen == frame {
            let corners = self.corners(dresser, state, (w, h))?;
            self.paint(pane, state, Some(corners))?;
            pane.visual.SetClip(None)?;
        } else {
            // This costs DWM much more: another picture as large as the window.
            self.paint(pane, state, None)?;
            let (w, h) = size(&frame);
            let edge = state.border();
            let clip = dresser.clip(w as f32, h as f32, state)?;
            clip.SetOffset(Vector2::new(
                frame.left as f32 + edge - left,
                frame.top as f32 + edge - top,
            ))?;
            pane.visual.SetClip(&clip)?;
        }
        pane.fitted = Some(known);
        Ok(())
    }

    /// The mask for a window of such a look and size.
    fn corners(
        &mut self,
        dresser: &mut Dresser,
        state: State,
        (w, h): (i32, i32),
    ) -> Result<CompositionBrush> {
        const LARGE: i32 = 10_000;
        let form = state.form();
        let (any, from) = self.mask_of(dresser, state, (form, [LARGE; 2]))?;
        let sides = [w, h].map(|side| if side < from { side } else { LARGE });
        if sides == [LARGE; 2] {
            return Ok(any);
        }
        Ok(self.mask_of(dresser, state, (form, sides))?.0)
    }

    fn mask_of(
        &mut self,
        dresser: &mut Dresser,
        state: State,
        key: (Form, [i32; 2]),
    ) -> Result<(CompositionBrush, i32)> {
        if let Some(known) = self.corners.get(&key) {
            return Ok(known.clone());
        }
        let Mask {
            size,
            insets: [x, y],
            pixels,
        } = dresser.mask(state, key.1);
        let surface = self.surface(size)?;
        let sheet = Sheet::of(&self.device, size, &pixels)?;
        let context = unsafe { self.device.GetImmediateContext()? };
        sheet.show_in_brush(&context, &surface)?;
        let whole = self.compositor.CreateSurfaceBrushWithSurface(&surface)?;
        whole.SetStretch(CompositionStretch::Fill)?;
        let corners = self.compositor.CreateNineGridBrush()?;
        corners.SetSource(&whole)?;
        let [x, y] = [x, y].map(|inset| inset as f32);
        corners.SetInsetsWithValues(x, y, x, y)?;
        if self.corners.len() >= MOST {
            self.corners.clear(); // Those that are on the stage stay there.
        }
        let new: (CompositionBrush, _) = (corners.cast()?, size.0);
        self.corners.insert(key, new.clone());
        Ok(new)
    }

    /// Something of this size to draw a mask on.
    pub fn surface(&mut self, (w, h): (i32, i32)) -> Result<CompositionDrawingSurface> {
        if self.drawing.is_none() {
            let interop: ICompositorInterop = self.compositor.cast()?;
            self.drawing = Some(unsafe { interop.CreateGraphicsDevice(&self.device)? });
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
        let drawn = match &pane.drawn {
            Some(drawn) => drawn.clone(),
            None => {
                let new = self.compositor.CreateSurfaceBrushWithSurface(mask)?;
                new.SetStretch(CompositionStretch::None)?;
                pane.drawn.insert(new.cast()?).clone()
            }
        };
        self.paint(pane, state, Some(drawn))?;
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
        mask: Option<CompositionBrush>,
    ) -> Result<()> {
        let kind = (kind(state), mask);
        if pane.kind.as_ref() == Some(&kind) {
            return Ok(());
        }
        let brush: CompositionBrush = match (&pane.wallpaper, &kind.1) {
            (Some((_, wallpaper)), None) => wallpaper.cast()?,
            (Some((_, wallpaper)), Some(mask)) => {
                let brush = self.compositor.CreateMaskBrush()?;
                brush.SetSource(wallpaper)?;
                brush.SetMask(mask)?;
                brush.cast()?
            }
            (None, mask) => {
                let brush = self.brush(mask.is_some(), kind.0)?;
                let behind = self.compositor.CreateBackdropBrush()?;
                brush.SetSourceParameter(&BEHIND.into(), &behind)?;
                if let Some(mask) = mask {
                    brush.SetSourceParameter(&MASK.into(), mask)?;
                }
                brush.cast()?
            }
        };
        pane.visual.SetBrush(&brush)?;
        pane.kind = Some(kind);
        Ok(())
    }

    fn brush(&mut self, has_mask: bool, kind: Kind) -> Result<CompositionEffectBrush> {
        let factory = match &mut self.effects[has_mask as usize] {
            Some(factory) => factory,
            none => {
                let numbers = [BLUR, SATURATION].map(HSTRING::from).to_vec();
                let (effect, numbers) = (effect(has_mask)?, IIterable::from(numbers));
                let compositor = &self.compositor;
                none.insert(compositor.CreateEffectFactoryWithProperties(&effect, &numbers)?)
            }
        };
        let brush = factory.CreateBrush()?;
        set(&brush, kind)?;
        Ok(brush)
    }
}

/// How the glass of a window blurs what lies below it.
fn kind(state: State) -> Kind {
    // Direct2D knows no wider blur.
    let blur = (state.choice.look.blur * state.scale()).min(250.0);
    [blur, state.choice.look.blur_saturation]
}

fn set(brush: &CompositionEffectBrush, [blur, saturation]: Kind) -> Result<()> {
    let numbers = brush.Properties()?;
    numbers.InsertScalar(&BLUR.into(), blur)?;
    numbers.InsertScalar(&SATURATION.into(), saturation)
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

    /// If a file has said where it is seen, that no longer counts, and it is to be fitted again.
    pub fn unmask(&mut self) {
        if self.drawn.take().is_some() {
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

impl Front {
    pub fn set_opacity(&self, opacity: f32) -> Result<()> {
        self.visual.SetOpacity(opacity)
    }

    pub fn show(&self, is_seen: bool) -> Result<()> {
        self.visual.SetIsVisible(is_seen)
    }

    pub fn remove(self, outer: &Outer) -> Result<()> {
        // Or the contents could not be put anywhere else.
        self.holds.Children()?.RemoveAll()?;
        match outer {
            Outer::Box(outer) => outer.Children()?.Remove(&self.visual),
            Outer::Plain(_) => Ok(()),
        }
    }
}

/// Its numbers are those of each brush.
fn effect(has_mask: bool) -> Result<IGraphicsEffect> {
    let source = CompositionEffectSourceParameter::Create(&BEHIND.into())?;
    let blurred: IGraphicsEffect = Effect {
        name: "blur",
        id: CLSID_D2D1GaussianBlur,
        sources: vec![source.cast()?],
        first: "BlurAmount",
        properties: vec![
            PropertyValue::CreateSingle(0.0)?.cast()?,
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
        first: "Saturation",
        properties: vec![PropertyValue::CreateSingle(1.0)?.cast()?],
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
        first: "",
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
    /// What the first property is called, the only one that can be changed later.
    first: &'static str,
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
        name: &PCWSTR,
        index: *mut u32,
        mapping: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> Result<()> {
        if unsafe { name.to_string() }? != self.first {
            return Err(E_INVALIDARG.into());
        }
        unsafe {
            index.write(0);
            mapping.write(GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT);
        }
        Ok(())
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
