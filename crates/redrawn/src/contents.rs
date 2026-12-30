//! What is in a window right now, for those who draw the window themselves.
use crate::capture::{self, Picture};
use crate::files::Sheet;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::*;

/// How long to wait for a texture that somebody else has, in milliseconds. He only copies it, so if that takes any longer, his
/// graphics device is stuck.
const PATIENCE: u32 = 50;

/// A picture of the window, or what came out of its shader.
pub enum Contents {
    Picture(Picture),
    Shaded(Arc<Lent>),
}

impl Contents {
    pub fn size(&self) -> (i32, i32) {
        match self {
            Contents::Picture(picture) => picture.size,
            Contents::Shaded(lent) => lent.size,
        }
    }

    /// When they came.
    pub fn at(&self) -> Instant {
        match self {
            Contents::Picture(picture) => picture.at,
            Contents::Shaded(lent) => *lent.at.lock().unwrap(),
        }
    }

    /// For `cut`, see `Picture::copy`.
    pub fn copy(&self, context: &ID3D11DeviceContext, to: &Sheet, cut: (i32, i32)) -> Result<()> {
        match self {
            Contents::Picture(picture) => picture.copy(context, &to.texture, POINT::default(), cut),
            Contents::Shaded(lent) => lent.copy(context, &to.texture, cut),
        }
    }
}

/// What came out of a shader last, for whoever draws with another graphics device.
pub struct Lent {
    texture: ID3D11Texture2D,
    pub size: (i32, i32),
    at: Mutex<Instant>,
    /// The same for the device that asked for it last.
    other: Mutex<Option<(ID3D11Device, ID3D11Texture2D)>>,
}

impl Lent {
    /// As large as `like`.
    pub fn new(device: &ID3D11Device, like: &ID3D11Texture2D) -> Result<Self> {
        let mut texture = D3D11_TEXTURE2D_DESC::default();
        unsafe { like.GetDesc(&mut texture) };
        texture.BindFlags = (D3D11_BIND_SHADER_RESOURCE | D3D11_BIND_RENDER_TARGET).0 as u32;
        texture.MiscFlags = D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX.0 as u32;
        let mut made = None;
        unsafe { device.CreateTexture2D(&texture, None, Some(&mut made))? };
        Ok(Self {
            texture: made.ok_or(Error::empty())?,
            size: (texture.Width as i32, texture.Height as i32),
            at: Mutex::new(Instant::now()),
            other: Mutex::default(),
        })
    }

    /// Something new has come out.
    pub fn put(&self, context: &ID3D11DeviceContext, new: &ID3D11Texture2D) -> Result<()> {
        alone(&self.texture, || unsafe {
            context.CopyResource(&self.texture, new)
        })?;
        *self.at.lock().unwrap() = Instant::now();
        Ok(())
    }

    fn copy(
        &self,
        context: &ID3D11DeviceContext,
        to: &ID3D11Texture2D,
        cut: (i32, i32),
    ) -> Result<()> {
        let device = unsafe { context.GetDevice()? };
        let mut other = self.other.lock().unwrap();
        let from = match other.take().filter(|(known, _)| *known == device) {
            Some((_, texture)) => texture,
            None => unsafe {
                let handle = self.texture.cast::<IDXGIResource>()?.GetSharedHandle()?;
                let mut texture = None;
                device.OpenSharedResource(handle, &mut texture)?;
                texture.ok_or(Error::empty())?
            },
        };
        let done = alone(&from, || {
            capture::copy(context, (&from, self.size), (to, POINT::default()), cut)
        });
        *other = Some((device, from));
        done
    }
}

/// Nobody else has the texture until `then` is done.
fn alone(texture: &ID3D11Texture2D, then: impl FnOnce()) -> Result<()> {
    let key: IDXGIKeyedMutex = texture.cast()?;
    // The method of that name would take it for a success when the time is over.
    let got = unsafe { (key.vtable().AcquireSync)(key.as_raw(), 0, PATIENCE) };
    if got != S_OK {
        return Err(Error::new(E_FAIL, "a graphics device is stuck"));
    }
    then();
    unsafe { key.ReleaseSync(0) }
}
