//! Draws frosted glass with the compositor of Windows, which blurs by any amount.
//!
//! Everything here has to run on the thread of the window that shows it.

use std::cell::RefCell;
use std::collections::HashMap;

use windows::Foundation::PropertyValue;
use windows::Graphics::Effects::{
    IGraphicsEffect, IGraphicsEffect_Impl, IGraphicsEffectSource, IGraphicsEffectSource_Impl,
};
use windows::System::DispatcherQueueController;
use windows::UI::Color;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{
    CompositionColorBrush, CompositionEffectBrush, CompositionEffectSourceParameter, Compositor, SpriteVisual, Visual,
};
use windows::Win32::Foundation::{E_FAIL, E_INVALIDARG, HWND};
use windows::Win32::Graphics::Direct2D::CLSID_D2D1GaussianBlur;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::Graphics::Direct2D::{
    GRAPHICS_EFFECT_PROPERTY_MAPPING, GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT, IGraphicsEffectD2D1Interop,
    IGraphicsEffectD2D1Interop_Impl,
};
use windows::core::{GUID, HRESULT, HSTRING, Interface, PCWSTR, Result, implement};
use windows_numerics::Vector2;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};

use crate::win::wide;

/// The names of the effect, of its amount and of what it blurs.
const BLUR: &str = "blur";
const AMOUNT: &str = "BlurAmount";
const BEHIND: &str = "behind";

struct Glass {
    /// What it shows goes away with this.
    _target: DesktopWindowTarget,
    blur: CompositionEffectBrush,
    filling: SpriteVisual,
    color: CompositionColorBrush,
}

/// Needed by all glass on a thread.
struct Studio {
    compositor: Compositor,
    /// The compositor works only while its thread has one of these.
    _queue: DispatcherQueueController,
}

thread_local! {
    // Glass goes away before the compositor
    static GLASSES: RefCell<HashMap<isize, Glass>> = RefCell::default();
    static STUDIO: RefCell<Option<Studio>> = const { RefCell::new(None) };
}

/// Makes a window show what is behind it. Returns whether that worked.
pub fn start(window: isize) -> bool {
    let glass = STUDIO.with_borrow_mut(|studio| {
        if studio.is_none() {
            *studio = Some(Studio::new()?);
        }
        let studio = studio.as_ref().ok_or(E_FAIL)?;
        Glass::new(&studio.compositor, window)
    });
    glass.map(|g| GLASSES.with_borrow_mut(|all| all.insert(window, g))).is_ok()
}

/// Blurs by this many pixels, and fills the glass with a color up to an opacity from 0 to 1.
pub fn set(window: isize, blur: f32, [r, g, b]: [u8; 3], density: f32) {
    GLASSES.with_borrow(|all| {
        let Some(glass) = all.get(&window) else { return };
        // The compositor doesn't refuse these while it runs. If its device is lost, it draws all of it again itself.
        let _ = glass.set_blur(blur);
        let _ = glass.color.SetColor(Color { A: 255, R: r, G: g, B: b });
        let _ = glass.filling.SetOpacity(density);
    });
}

pub fn stop(window: isize) {
    GLASSES.with_borrow_mut(|all| all.remove(&window));
}

impl Studio {
    fn new() -> Result<Self> {
        let queue = make_queue()?;
        Ok(Self { compositor: Compositor::new()?, _queue: queue })
    }
}

/// Looked up instead of linked, or LoopWin wouldn't start where Windows doesn't have this.
fn make_queue() -> Result<DispatcherQueueController> {
    #[repr(C)]
    struct Options {
        size: u32,
        thread: u32,
        apartment: u32,
    }
    type Create = unsafe extern "system" fn(Options, *mut *mut std::ffi::c_void) -> HRESULT;
    const THREAD_CURRENT: u32 = 2;
    // SAFETY: the function has this form since it came with Windows 10, and gives an object that is ours to release
    unsafe {
        let name = wide("CoreMessaging.dll");
        let library = LoadLibraryExW(name.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        let create = GetProcAddress(library, c"CreateDispatcherQueueController".as_ptr().cast()).ok_or(E_FAIL)?;
        let create = std::mem::transmute::<unsafe extern "system" fn() -> isize, Create>(create);
        let mut queue = std::ptr::null_mut();
        let options = Options { size: size_of::<Options>() as u32, thread: THREAD_CURRENT, apartment: 0 };
        create(options, &mut queue).ok()?;
        if queue.is_null() { Err(E_FAIL.into()) } else { Ok(DispatcherQueueController::from_raw(queue)) }
    }
}

impl Glass {
    fn new(compositor: &Compositor, window: isize) -> Result<Self> {
        let interop: ICompositorDesktopInterop = compositor.cast()?;
        // SAFETY: the window belongs to this thread
        let target = unsafe { interop.CreateDesktopWindowTarget(HWND(window as *mut _), true)? };
        let root = compositor.CreateContainerVisual()?;
        fill(&root.cast()?)?;

        let source = CompositionEffectSourceParameter::Create(&HSTRING::from(BEHIND))?;
        let effect: IGraphicsEffect = Blur { source: Some(source.cast()?) }.into();
        let changing = windows_collections::IIterable::from(vec![HSTRING::from(format!("{BLUR}.{AMOUNT}"))]);
        let blur = compositor.CreateEffectFactoryWithProperties(&effect, &changing)?.CreateBrush()?;
        // Not the "host" one, which is blurred a lot already
        blur.SetSourceParameter(&HSTRING::from(BEHIND), &compositor.CreateBackdropBrush()?)?;
        let blurred = compositor.CreateSpriteVisual()?;
        fill(&blurred.cast()?)?;
        blurred.SetBrush(&blur)?;

        let color = compositor.CreateColorBrush()?;
        let filling = compositor.CreateSpriteVisual()?;
        fill(&filling.cast()?)?;
        filling.SetBrush(&color)?;
        filling.SetOpacity(0.0)?;

        let parts = root.Children()?;
        parts.InsertAtBottom(&blurred)?;
        parts.InsertAtTop(&filling)?;
        target.SetRoot(&root)?;
        let glass = Self { _target: target, blur, filling, color };
        glass.set_blur(0.0)?;
        Ok(glass)
    }

    fn set_blur(&self, pixels: f32) -> Result<()> {
        self.blur.Properties()?.InsertScalar(&HSTRING::from(format!("{BLUR}.{AMOUNT}")), pixels)
    }
}

/// Always as large as what it is in, also while that changes its size.
fn fill(visual: &Visual) -> Result<()> {
    visual.SetRelativeSizeAdjustment(Vector2 { X: 1.0, Y: 1.0 })
}

/// Tells the compositor about an effect of Direct2D, which it then runs itself.
#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct Blur {
    source: Option<IGraphicsEffectSource>,
}

impl IGraphicsEffect_Impl for Blur_Impl {
    fn Name(&self) -> Result<HSTRING> {
        Ok(BLUR.into())
    }

    fn SetName(&self, _: &HSTRING) -> Result<()> {
        Ok(())
    }
}

impl IGraphicsEffectSource_Impl for Blur_Impl {}

impl IGraphicsEffectD2D1Interop_Impl for Blur_Impl {
    fn GetEffectId(&self) -> Result<GUID> {
        Ok(CLSID_D2D1GaussianBlur)
    }

    fn GetNamedPropertyMapping(
        &self,
        name: &PCWSTR,
        index: *mut u32,
        mapping: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> Result<()> {
        // SAFETY: the compositor gives a valid name and valid places for the answers
        unsafe {
            if name.to_string().ok().as_deref() != Some(AMOUNT) {
                return Err(E_INVALIDARG.into());
            }
            *index = 0;
            *mapping = GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT;
        }
        Ok(())
    }

    fn GetPropertyCount(&self) -> Result<u32> {
        Ok(3)
    }

    fn GetProperty(&self, index: u32) -> Result<windows::Foundation::IPropertyValue> {
        match index {
            // The deviation, which changes later
            0 => PropertyValue::CreateSingle(0.0)?.cast(),
            // Balanced between speed and quality
            1 => PropertyValue::CreateUInt32(1)?.cast(),
            // The edges don't fade
            2 => PropertyValue::CreateUInt32(1)?.cast(),
            _ => Err(E_INVALIDARG.into()),
        }
    }

    fn GetSource(&self, index: u32) -> Result<IGraphicsEffectSource> {
        self.source.clone().filter(|_| index == 0).ok_or(E_INVALIDARG.into())
    }

    fn GetSourceCount(&self) -> Result<u32> {
        Ok(1)
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::Graphics::Direct2D::Common::D2D1_BORDER_MODE_HARD;
    use windows::Win32::Graphics::Direct2D::{
        D2D1_GAUSSIANBLUR_OPTIMIZATION_BALANCED, D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION,
    };
    use windows::core::w;

    use super::*;

    /// Calls it as the compositor does, which is the only one to notice a mistake.
    #[test]
    fn describes_the_blur() {
        let nothing: IGraphicsEffect = Blur { source: None }.into();
        let effect: IGraphicsEffect = Blur { source: Some(nothing.cast().unwrap()) }.into();
        assert_eq!(effect.Name().unwrap(), BLUR);
        let interop: IGraphicsEffectD2D1Interop = effect.cast().unwrap();
        // SAFETY: the pointers outlive the calls
        unsafe {
            assert_eq!(interop.GetEffectId().unwrap(), CLSID_D2D1GaussianBlur);
            let (mut index, mut mapping) = (9, GRAPHICS_EFFECT_PROPERTY_MAPPING::default());
            interop.GetNamedPropertyMapping(w!("BlurAmount"), &mut index, &mut mapping).unwrap();
            assert_eq!(index as i32, D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0);
            assert!(interop.GetNamedPropertyMapping(w!("Other"), &mut index, &mut mapping).is_err());
            assert_eq!(interop.GetPropertyCount().unwrap(), 3);
            assert_eq!(interop.GetSourceCount().unwrap(), 1);
            assert_eq!(interop.GetSource(0).unwrap(), nothing.cast().unwrap());
            assert!(interop.GetSource(1).is_err());
            if PropertyValue::CreateSingle(0.0).is_err() {
                // Only Windows itself has these, but Wine doesn't
                return;
            }
            assert_eq!(interop.GetProperty(0).unwrap().GetSingle().unwrap(), 0.0);
            let number = |index| interop.GetProperty(index).unwrap().GetUInt32().unwrap() as i32;
            assert_eq!((number(1), number(2)), (D2D1_GAUSSIANBLUR_OPTIMIZATION_BALANCED.0, D2D1_BORDER_MODE_HARD.0));
        }
    }
}
