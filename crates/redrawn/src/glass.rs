//! What a program window lets through: all that lies below it on the stage, or only the wallpaper,
//! blurred and with its colours made stronger. The wallpaper is blurred once for all windows. And
//! what is in the window itself, for both are seen through masks of the same shape.
use crate::dress::{Dresser, Mask, grey};
use crate::files::Sheet;
use crate::look::{Form, State};
use crate::overlay::size;
use crate::patch::{Round, Taken};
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
/// The masks of so many looks and sizes are kept. A look that leaves gaps in the corners takes two.
const MOST: usize = 128;
/// The surface of a window grows by so many pixels at a time.
const ROOM: u32 = 128;

pub struct Glass {
    compositor: Compositor,
    device: ID3D11Device,
    /// The effect without a mask and with one. Making it takes long.
    effects: [Option<CompositionEffectFactory>; 2],
    /// What masks are drawn with.
    drawing: Option<CompositionGraphicsDevice>,
    /// By the form of a window, by those of its sides that have no room for whole corners, and by how DWM has cut it if that
    /// is to be filled.
    corners: HashMap<Key, Rc<Corners>>,
    shared: Vec<Weak<Shared>>,
}

type Key = (Form, [i32; 2], Option<Round>);

struct Corners {
    /// Opaque where the contents of a window are.
    mask: CompositionBrush,
    /// How wide that is.
    from: i32,
    /// What has been taken out of it, and the mask of each patch.
    taken: Option<(Taken, Vec<CompositionSurfaceBrush>)>,
}

/// The blur, in pixels, and the saturation.
type Kind = [f32; 2];

/// The wallpaper as all windows see it that let nothing else through.
struct Shared {
    kind: Kind,
    /// How much of the wallpaper is in it, from the upper left corner of the stage.
    screen: (i32, i32),
    /// Still sharp. The same for each blur, for DWM may have nothing to show of another one at first.
    sharp: CompositionVisualSurface,
    surface: CompositionVisualSurface,
}

/// The glass of one window. On its way from one sort to the other it has both.
#[derive(Default)]
pub struct Pane {
    behind: Option<Side>,
    /// Lies over that one, and hides so much of it.
    wallpaper: Option<Side>,
    /// Where it is seen, if a file has drawn that.
    drawn: Option<CompositionBrush>,
}

struct Side {
    visual: SpriteVisual,
    shows: Shows,
    /// Where it is in the box.
    at: (i32, i32),
    /// What says where it is seen, once it has a brush.
    mask: Option<Option<CompositionBrush>>,
    /// The frame, the part of it on the screen, and the form that it was made for.
    fitted: Option<(RECT, RECT, Form)>,
}

enum Shows {
    /// What was drawn before it: neither the window itself nor its shadow, as long as it is the lowest in its box.
    Behind(Kind, Option<CompositionEffectBrush>),
    Wallpaper(Rc<Shared>, CompositionSurfaceBrush),
}

/// What is in one window. DWM draws that only when something in it changes, and then shows it as one picture: all else that
/// cuts a window out or lets something shine through it costs a surface of its size in every frame.
pub struct Front {
    /// Above the border and the shadow, which are made to lie below the picture. Holds that and the patches.
    all: ContainerVisual,
    visual: SpriteVisual,
    holds: ContainerVisual,
    surface: CompositionVisualSurface,
    brush: CompositionMaskBrush,
    /// Where DWM has cut off something that is to be seen, other places of the same surface. No pixel is drawn by two of them,
    /// or it would be too opaque.
    patches: Vec<Piece>,
    fitted: Option<(RECT, Form, Round)>,
}

struct Piece {
    visual: SpriteVisual,
    shows: CompositionSurfaceBrush,
    brush: CompositionMaskBrush,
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

    /// Gives a window the sorts of glass that it is to have now. The wallpaper is in `floor`.
    pub fn furnish(
        &mut self,
        pane: &mut Pane,
        outer: &Outer,
        floor: &Visual,
        screen: (i32, i32),
        state: &State,
    ) -> Result<()> {
        let Outer::Box(outer) = outer else {
            return Err(E_NOTIMPL.into());
        };
        let all = outer.Children()?;
        // Each is there a little before anything is seen of it.
        let (now, later) = (state.numbers.xray, state.choice.numbers.xray);
        if now < 1.0 || later < 1.0 {
            match &mut pane.behind {
                Some(behind) => behind.blur(kind(state))?,
                none => {
                    let new = self.side(Shows::Behind(kind(state), None))?;
                    all.InsertAtBottom(&new.visual)?;
                    *none = Some(new);
                }
            }
        } else if let Some(old) = pane.behind.take() {
            all.Remove(&old.visual)?;
        }
        if now > 0.0 || later > 0.0 {
            let shared = self.share(floor, screen, kind(state))?;
            let side = match &mut pane.wallpaper {
                Some(known) => known,
                none => {
                    let brush = self.surface_brush(&shared.surface)?;
                    let new = self.side(Shows::Wallpaper(shared.clone(), brush))?;
                    match &pane.behind {
                        Some(behind) => all.InsertAbove(&new.visual, &behind.visual)?,
                        None => all.InsertAtBottom(&new.visual)?,
                    }
                    none.insert(new)
                }
            };
            side.show(shared)?;
            side.visual.SetOpacity(now)?;
        } else if let Some(old) = pane.wallpaper.take() {
            all.Remove(&old.visual)?;
        }
        Ok(())
    }

    fn side(&self, shows: Shows) -> Result<Side> {
        let visual = self.compositor.CreateSpriteVisual()?;
        visual.SetBorderMode(CompositionBorderMode::Soft)?;
        Ok(Side {
            visual,
            shows,
            at: (0, 0),
            mask: None,
            fitted: None,
        })
    }

    /// The wallpaper with such a blur, which may be there already.
    fn share(&mut self, floor: &Visual, screen: (i32, i32), kind: Kind) -> Result<Rc<Shared>> {
        self.shared.retain(|shared| shared.strong_count() > 0);
        // In steps that are too small to be seen, so that windows on their way have the same one, too.
        let kind = [(kind[0], 2.0), (kind[1], 32.0)].map(|(v, steps)| (v * steps).round() / steps);
        let all = self.shared.iter().filter_map(Weak::upgrade);
        let all: Vec<_> = all.filter(|shared| shared.screen == screen).collect();
        if let Some(known) = all.iter().find(|shared| shared.kind == kind) {
            return Ok(known.clone());
        }
        let sharp = match all.first() {
            Some(other) => other.sharp.clone(),
            None => self.picture(floor, screen)?,
        };
        let brush = self.brush(false, kind)?;
        brush.SetSourceParameter(&BEHIND.into(), &self.surface_brush(&sharp)?)?;
        let blurred = self.compositor.CreateSpriteVisual()?;
        blurred.SetSize(Vector2::new(screen.0 as f32, screen.1 as f32))?;
        blurred.SetBrush(&brush)?;
        let new = Rc::new(Shared {
            kind,
            screen,
            sharp,
            surface: self.picture(&blurred.cast()?, screen)?,
        });
        self.shared.push(Rc::downgrade(&new));
        Ok(new)
    }

    /// What is in a visual, from its upper left corner on.
    fn picture(&self, of: &Visual, (w, h): (i32, i32)) -> Result<CompositionVisualSurface> {
        let surface = self.compositor.CreateVisualSurface()?;
        surface.SetSourceVisual(of)?;
        surface.SetSourceSize(Vector2::new(w as f32, h as f32))?;
        Ok(surface)
    }

    /// Shows it in its own size, from the upper left corner on.
    fn surface_brush<T>(&self, surface: &T) -> Result<CompositionSurfaceBrush>
    where
        for<'a> &'a T: Param<ICompositionSurface>,
    {
        let brush = self.compositor.CreateSurfaceBrushWithSurface(surface)?;
        brush.SetStretch(CompositionStretch::None)?;
        brush.SetHorizontalAlignmentRatio(0.0)?;
        brush.SetVerticalAlignmentRatio(0.0)?;
        Ok(brush)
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
        let brush = self.compositor.CreateMaskBrush()?;
        // Always read evenly, for so is the mask then.
        brush.SetSource(&self.surface_brush(&surface)?)?;
        let visual = self.compositor.CreateSpriteVisual()?;
        visual.SetBrush(&brush)?;
        let all = self.compositor.CreateContainerVisual()?;
        all.Children()?.InsertAtTop(&visual)?;
        outer.Children()?.InsertAbove(&all, below)?;
        Ok(Front {
            all,
            visual,
            holds,
            surface,
            brush,
            patches: vec![],
            fitted: None,
        })
    }

    /// One more for a `Front`.
    fn piece(&self, front: &Front) -> Result<Piece> {
        let shows = self.surface_brush(&front.surface)?;
        let brush = self.compositor.CreateMaskBrush()?;
        brush.SetSource(&shows)?;
        let visual = self.compositor.CreateSpriteVisual()?;
        visual.SetBrush(&brush)?;
        visual.SetOpacity(front.visual.Opacity()?)?;
        front.all.Children()?.InsertAtTop(&visual)?;
        Ok(Piece {
            visual,
            shows,
            brush,
        })
    }

    /// Fills the corners of a window of this size.
    fn fill(&self, front: &mut Front, corners: &Corners, all: (i32, i32)) -> Result<()> {
        let count = corners.taken.as_ref().map_or(0, |(_, masks)| masks.len());
        while front.patches.len() > count {
            if let Some(piece) = front.patches.pop() {
                front.all.Children()?.Remove(&piece.visual)?;
            }
        }
        while front.patches.len() < count {
            front.patches.push(self.piece(front)?);
        }
        let Some((taken, masks)) = &corners.taken else {
            return Ok(());
        };
        let patches = taken.patches.iter().zip(masks);
        for (piece, (patch, mask)) in front.patches.iter().zip(patches) {
            let ((x, y), (across, down)) = (taken.place(patch, all), patch.size);
            piece.brush.SetMask(mask)?;
            let size = Vector2::new(across as f32, down as f32);
            piece.visual.SetSize(size)?;
            let offset = Vector3::new(x as f32, y as f32, 0.0);
            piece.visual.SetOffset(offset)?;
            let (x, y) = (x + patch.from.0, y + patch.from.1);
            piece.shows.SetOffset(Vector2::new(-x as f32, -y as f32))?;
        }
        Ok(())
    }

    /// `frame` is as in `fit`, and where the contents have their origin.
    pub fn fit_front(
        &mut self,
        front: &mut Front,
        dresser: &mut Dresser,
        frame: RECT,
        state: &State,
    ) -> Result<()> {
        let wanted = Some((frame, state.form(), Round::of(state)));
        if front.fitted == wanted {
            return Ok(());
        }
        // Not half of it after a failure.
        front.fitted = None;
        let (w, h) = size(&frame);
        let gaps = dresser.gaps(state, (w, h));
        let corners = self.corners(dresser, state, (w, h), gaps)?;
        front.brush.SetMask(&corners.mask)?;
        self.fill(front, &corners, (w, h))?;
        // With a new surface for each size, DWM leaves out frames when many windows change theirs.
        let [room_w, room_h] =
            [w, h].map(|side| (side.max(0) as u32).next_multiple_of(ROOM) as f32);
        front.surface.SetSourceSize(Vector2::new(room_w, room_h))?;
        let all = Vector2::new(w.max(0) as f32, h.max(0) as f32);
        front.visual.SetSize(all)?;
        let offset = Vector3::new(frame.left as f32, frame.top as f32, 0.0);
        front.all.SetOffset(offset)?;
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
        state: &State,
    ) -> Result<()> {
        // Beyond the screen there is nothing to be seen, which would show in the blur. And it
        // may not be larger than the window in order to see more: DWM does not draw it again
        // when only something beside the window changes. The wallpaper is blurred already.
        for (side, seen) in [(&mut pane.behind, seen), (&mut pane.wallpaper, frame)] {
            if let Some(side) = side {
                self.fit_side(side, dresser, frame, seen, state)?;
            }
        }
        Ok(())
    }

    fn fit_side(
        &mut self,
        side: &mut Side,
        dresser: &mut Dresser,
        frame: RECT,
        seen: RECT,
        state: &State,
    ) -> Result<()> {
        let wanted = Some((frame, seen, state.form()));
        if side.fitted == wanted {
            return Ok(());
        }
        let (left, top) = (seen.left as f32, seen.top as f32);
        let (w, h) = size(&seen);
        let seen_size = Vector2::new(w.max(0) as f32, h.max(0) as f32);
        side.visual.SetOffset(Vector3::new(left, top, 0.0))?;
        side.visual.SetSize(seen_size)?;
        side.at = (seen.left, seen.top);
        // Only below the picture: the border lies on what is really behind the window.
        if seen == frame {
            let corners = self.corners(dresser, state, (w, h), None)?;
            self.paint(side, Some(corners.mask.clone()))?;
            side.visual.SetClip(None)?;
        } else {
            // This costs DWM much more: another picture as large as the window.
            self.paint(side, None)?;
            let (w, h) = size(&frame);
            let edge = state.border();
            let clip = dresser.clip(w as f32, h as f32, state)?;
            clip.SetOffset(Vector2::new(
                frame.left as f32 + edge - left,
                frame.top as f32 + edge - top,
            ))?;
            side.visual.SetClip(&clip)?;
        }
        side.fitted = wanted;
        Ok(())
    }

    /// What a window of such a look and size is seen through. Without what is to be filled if DWM has cut it `round`: that
    /// is in the patches.
    fn corners(
        &mut self,
        dresser: &mut Dresser,
        state: &State,
        (w, h): (i32, i32),
        round: Option<Round>,
    ) -> Result<Rc<Corners>> {
        const LARGE: i32 = 10_000;
        let form = state.form();
        let any = self.mask_of(dresser, state, (form.clone(), [LARGE; 2], round))?;
        let sides = [w, h].map(|side| if side < any.from { side } else { LARGE });
        if sides == [LARGE; 2] {
            return Ok(any);
        }
        self.mask_of(dresser, state, (form, sides, round))
    }

    fn mask_of(&mut self, dresser: &mut Dresser, state: &State, key: Key) -> Result<Rc<Corners>> {
        if let Some(known) = self.corners.get(&key) {
            return Ok(known.clone());
        }
        let Mask {
            size,
            insets: [x, y],
            pixels,
            taken,
        } = dresser.mask(state, key.1, key.2);
        let surface = self.drawn(size, &pixels)?;
        let taken = taken.map(|taken| {
            // All of them see their part of the same one.
            let surface = self.drawn((taken.side, taken.side), &grey(&taken.pixels))?;
            let masks = taken.patches.iter().map(|patch| {
                let (mask, (x, y)) = (self.surface_brush(&surface)?, patch.at);
                mask.SetOffset(Vector2::new(-x as f32, -y as f32))?;
                Ok(mask)
            });
            let masks = masks.collect::<Result<_>>()?;
            Ok::<_, Error>((taken, masks))
        });
        let taken = taken.transpose()?;
        let whole = self.compositor.CreateSurfaceBrushWithSurface(&surface)?;
        whole.SetStretch(CompositionStretch::Fill)?;
        let corners = self.compositor.CreateNineGridBrush()?;
        corners.SetSource(&whole)?;
        let [x, y] = [x, y].map(|inset| inset as f32);
        corners.SetInsetsWithValues(x, y, x, y)?;
        if self.corners.len() >= MOST {
            self.corners.clear(); // Those that are on the stage stay there.
        }
        let new = Rc::new(Corners {
            mask: corners.cast()?,
            from: size.0,
            taken,
        });
        self.corners.insert(key, new.clone());
        Ok(new)
    }

    /// Something of this size with these pixels.
    fn drawn(&mut self, size: (i32, i32), pixels: &[u8]) -> Result<CompositionDrawingSurface> {
        let surface = self.surface(size)?;
        let sheet = Sheet::of(&self.device, size, pixels)?;
        let context = unsafe { self.device.GetImmediateContext()? };
        sheet.show_in_brush(&context, &surface)?;
        Ok(surface)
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
    ) -> Result<()> {
        let drawn = match &pane.drawn {
            Some(drawn) => drawn.clone(),
            None => pane.drawn.insert(self.surface_brush(mask)?.cast()?).clone(),
        };
        for side in pane.sides_mut() {
            self.paint(side, Some(drawn.clone()))?;
            let offset = Vector3::new(at.0 as f32, at.1 as f32, 0.0);
            side.visual.SetOffset(offset)?;
            side.visual.SetSize(Vector2::new(w as f32, h as f32))?;
            side.visual.SetClip(None)?;
            (side.at, side.fitted) = (at, None);
        }
        pane.seen_from(-at.0, -at.1)
    }

    fn paint(&mut self, side: &mut Side, mask: Option<CompositionBrush>) -> Result<()> {
        if side.mask.as_ref() == Some(&mask) {
            return Ok(());
        }
        let brush: CompositionBrush = match (&mut side.shows, &mask) {
            (Shows::Wallpaper(_, wallpaper), None) => wallpaper.cast()?,
            (Shows::Wallpaper(_, wallpaper), Some(mask)) => {
                let brush = self.compositor.CreateMaskBrush()?;
                brush.SetSource(&*wallpaper)?;
                brush.SetMask(mask)?;
                brush.cast()?
            }
            (Shows::Behind(kind, last), mask) => {
                let brush = self.brush(mask.is_some(), *kind)?;
                let behind = self.compositor.CreateBackdropBrush()?;
                brush.SetSourceParameter(&BEHIND.into(), &behind)?;
                if let Some(mask) = mask {
                    brush.SetSourceParameter(&MASK.into(), mask)?;
                }
                last.insert(brush).cast()?
            }
        };
        side.visual.SetBrush(&brush)?;
        side.mask = Some(mask);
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
fn kind(state: &State) -> Kind {
    // Direct2D knows no wider blur.
    let blur = (state.numbers.blur * state.scale()).min(250.0);
    [blur, state.numbers.blur_saturation]
}

fn set(brush: &CompositionEffectBrush, [blur, saturation]: Kind) -> Result<()> {
    let numbers = brush.Properties()?;
    numbers.InsertScalar(&BLUR.into(), blur)?;
    numbers.InsertScalar(&SATURATION.into(), saturation)
}

impl Pane {
    fn sides(&self) -> impl Iterator<Item = &Side> {
        self.behind.iter().chain(&self.wallpaper)
    }

    fn sides_mut(&mut self) -> impl Iterator<Item = &mut Side> {
        self.behind.iter_mut().chain(&mut self.wallpaper)
    }

    pub fn has_wallpaper(&self) -> bool {
        self.wallpaper.is_some()
    }

    /// Puts the wallpaper in it where it belongs, for a box that is at this point of the stage.
    pub fn seen_from(&self, x: i32, y: i32) -> Result<()> {
        for side in self.sides() {
            if let Shows::Wallpaper(_, brush) = &side.shows {
                let (x, y) = ((x + side.at.0) as f32, (y + side.at.1) as f32);
                brush.SetOffset(Vector2::new(-x, -y))?;
            }
        }
        Ok(())
    }

    /// If a file has said where it is seen, that no longer counts, and it is to be fitted again.
    pub fn unmask(&mut self) {
        if self.drawn.take().is_some() {
            for side in self.sides_mut() {
                (side.mask, side.fitted) = (None, None);
            }
        }
    }

    pub fn remove(self, outer: &Outer) -> Result<()> {
        if let Outer::Box(outer) = outer {
            for side in self.sides() {
                outer.Children()?.Remove(&side.visual)?;
            }
        }
        Ok(())
    }
}

impl Side {
    fn blur(&mut self, new: Kind) -> Result<()> {
        match &mut self.shows {
            Shows::Behind(kind, brush) if *kind != new => {
                *kind = new;
                brush.as_ref().map_or(Ok(()), |brush| set(brush, new))
            }
            _ => Ok(()),
        }
    }

    fn show(&mut self, new: Rc<Shared>) -> Result<()> {
        match &mut self.shows {
            Shows::Wallpaper(shared, brush) if !Rc::ptr_eq(shared, &new) => {
                brush.SetSurface(&new.surface)?;
                *shared = new;
                Ok(())
            }
            _ => Ok(()),
        }
    }
}

impl Front {
    /// Of each by itself: what is in them would first have to be drawn as one picture otherwise.
    pub fn set_opacity(&self, opacity: f32) -> Result<()> {
        let patches = self.patches.iter().map(|piece| &piece.visual);
        let mut all = patches.chain([&self.visual]);
        all.try_for_each(|visual| visual.SetOpacity(opacity))
    }

    pub fn show(&self, is_seen: bool) -> Result<()> {
        self.all.SetIsVisible(is_seen)
    }

    pub fn remove(self, outer: &Outer) -> Result<()> {
        // Or the contents could not be put anywhere else.
        self.holds.Children()?.RemoveAll()?;
        match outer {
            Outer::Box(outer) => outer.Children()?.Remove(&self.all),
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
