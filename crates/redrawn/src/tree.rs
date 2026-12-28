//! How the windows lie on the stage. Nothing else knows that this takes other visuals with the
//! InteropCompositor than without it.
use windows::UI::Composition::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::core::*;
use windows_numerics::Vector3;

pub struct Tree {
    root: Root,
    /// Below all windows, so that every window has a neighbour to be put above.
    pub floor: IDCompositionVisual2,
    _target: IDCompositionTarget,
}

enum Root {
    /// What the `Compositor` makes, such as a blur of what lies behind, can only be put into
    /// containers that it has made too.
    Compositor(Compositor, VisualCollection),
    Plain(IDCompositionVisual2),
}

/// Holds all that is drawn of one window.
pub enum Outer {
    Box(ContainerVisual),
    /// Nothing around it.
    Plain(IDCompositionVisual3),
}

impl Tree {
    pub fn new(dcomp: &IDCompositionDesktopDevice, target: IDCompositionTarget) -> Result<Self> {
        let floor = unsafe { dcomp.CreateVisual()? };
        // Only the InteropCompositor's device is a `Compositor` as well.
        let root = if let Ok(compositor) = dcomp.cast::<Compositor>() {
            let root = compositor.CreateContainerVisual()?;
            target.cast::<CompositionTarget>()?.SetRoot(&root)?;
            let all = root.Children()?;
            all.InsertAtBottom(&floor.cast::<Visual>()?)?;
            Root::Compositor(compositor, all)
        } else {
            unsafe {
                let root = dcomp.CreateVisual()?;
                target.SetRoot(&root)?;
                root.AddVisual(&floor, true, None)?;
                Root::Plain(root)
            }
        };
        Ok(Self {
            root,
            floor,
            _target: target,
        })
    }

    /// What is to be put on the stage for `visual`.
    pub fn outer(&self, visual: &IDCompositionVisual3) -> Result<Outer> {
        Ok(match &self.root {
            Root::Compositor(compositor, _) => {
                let outer = compositor.CreateContainerVisual()?;
                outer.Children()?.InsertAtTop(&visual.cast::<Visual>()?)?;
                Outer::Box(outer)
            }
            Root::Plain(_) => Outer::Plain(visual.clone()),
        })
    }

    /// Directly above `below`, or below all other windows.
    pub fn insert(&self, new: &Outer, below: Option<&Outer>) -> Result<()> {
        match (&self.root, new) {
            (Root::Compositor(_, all), Outer::Box(new)) => match below {
                Some(Outer::Box(below)) => all.InsertAbove(new, below),
                _ => all.InsertAbove(new, &self.floor.cast::<Visual>()?),
            },
            (Root::Plain(root), Outer::Plain(new)) => {
                let below: IDCompositionVisual = match below {
                    Some(Outer::Plain(below)) => below.cast()?,
                    _ => self.floor.cast()?,
                };
                unsafe { root.AddVisual(new, true, &below) }
            }
            _ => Err(Error::empty()), // It is from another tree.
        }
    }

    pub fn remove(&self, old: &Outer) -> Result<()> {
        match (&self.root, old) {
            (Root::Compositor(_, all), Outer::Box(old)) => all.Remove(old),
            (Root::Plain(root), Outer::Plain(old)) => unsafe { root.RemoveVisual(old) },
            _ => Err(Error::empty()),
        }
    }
}

impl Outer {
    pub fn lay_on_top(&self, visual: &IDCompositionVisual) -> Result<()> {
        match self {
            Self::Box(outer) => outer.Children()?.InsertAtTop(&visual.cast::<Visual>()?),
            Self::Plain(all) => unsafe { all.AddVisual(visual, false, None) },
        }
    }

    pub fn place(&self, x: f32, y: f32, opacity: f32) -> Result<()> {
        match self {
            Self::Box(outer) => {
                outer.SetOffset(Vector3::new(x, y, 0.0))?;
                outer.SetOpacity(opacity)
            }
            Self::Plain(visual) => unsafe {
                visual.SetOffsetX2(x)?;
                visual.SetOffsetY2(y)?;
                visual.SetOpacity2(opacity)
            },
        }
    }
}
