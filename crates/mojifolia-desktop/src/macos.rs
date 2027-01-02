//! macOS: `AXUIElement` for elements, ScreenCaptureKit (macOS 14+) for pictures.
//!
//! Needs the Accessibility and the Screen Recording permission for the program
//! that runs this. Rectangles are points. Only type checked, not yet run on a
//! Mac.

use std::collections::VecDeque;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::AllocAnyThread;
use objc2_application_services::{AXError, AXIsProcessTrusted, AXUIElement, AXValue, AXValueType};
use objc2_core_foundation::{
    CFArray, CFBoolean, CFDictionary, CFNumber, CFNumberType, CFRetained, CFString, CFType,
    CGPoint, CGRect, CGSize,
};
use objc2_core_graphics::{
    kCGNullWindowID, kCGWindowBounds, kCGWindowLayer, kCGWindowName, kCGWindowNumber,
    kCGWindowOwnerName, kCGWindowOwnerPID, CGBitmapContextCreate, CGColorSpace, CGContext, CGImage,
    CGImageAlphaInfo, CGImageByteOrderInfo, CGPreflightScreenCaptureAccess,
    CGRectMakeWithDictionaryRepresentation, CGWindowListCopyWindowInfo, CGWindowListOption,
};
use objc2_foundation::NSError;
use objc2_screen_capture_kit::{
    SCContentFilter, SCScreenshotManager, SCShareableContent, SCStreamConfiguration,
};

use crate::{Backend, Element, Error, Frame, Rect, Window, WindowInfo};

const MAX_NODES: usize = 5000;
const SECRETS_WAIT: Duration = Duration::from_secs(2);
const CAPTURE_WAIT: Duration = Duration::from_secs(2);

fn ax_denied() -> Error {
    Error::AccessDenied("allow this program under Privacy & Security > Accessibility".into())
}

struct OnScreen {
    id: u64,
    pid: u32,
    layer: i64,
    rect: Rect,
    title: String,
}

fn value<'a>(info: &'a CFDictionary, key: &CFString) -> Option<&'a CFType> {
    // SAFETY: the keys and values of a window description are CF objects.
    let found = unsafe { info.value((key as *const CFString).cast()) };
    // SAFETY: the dictionary keeps the value alive.
    unsafe { found.cast::<CFType>().as_ref() }
}

fn number(info: &CFDictionary, key: &CFString) -> Option<i64> {
    let number = value(info, key)?.downcast_ref::<CFNumber>()?;
    let mut out = 0_i64;
    // SAFETY: `out` has the asked type.
    unsafe { number.value(CFNumberType::SInt64Type, (&raw mut out).cast()) }.then_some(out)
}

fn text(info: &CFDictionary, key: &CFString) -> String {
    value(info, key)
        .and_then(|v| v.downcast_ref::<CFString>())
        .map(ToString::to_string)
        .unwrap_or_default()
}

/// The windows on screen, front to back.
fn on_screen() -> Vec<OnScreen> {
    let options =
        CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements;
    let Some(list) = CGWindowListCopyWindowInfo(options, kCGNullWindowID) else {
        return Vec::new();
    };
    let list: &CFArray = &list;
    (0..list.count())
        .filter_map(|i| {
            // SAFETY: the list holds dictionaries.
            let info = unsafe { list.value_at_index(i).cast::<CFDictionary>().as_ref() }?;
            // SAFETY: constant keys of the window server.
            let (id, pid, layer, bounds, owner, name) = unsafe {
                (
                    kCGWindowNumber,
                    kCGWindowOwnerPID,
                    kCGWindowLayer,
                    kCGWindowBounds,
                    kCGWindowOwnerName,
                    kCGWindowName,
                )
            };
            let bounds = value(info, bounds)?.downcast_ref::<CFDictionary>()?;
            let mut frame = CGRect::default();
            // SAFETY: `frame` outlives the call.
            if !unsafe { CGRectMakeWithDictionaryRepresentation(Some(bounds), &mut frame) } {
                return None;
            }
            let (owner, name) = (text(info, owner), text(info, name));
            Some(OnScreen {
                id: u64::try_from(number(info, id)?).ok()?,
                pid: u32::try_from(number(info, pid)?).ok()?,
                layer: number(info, layer)?,
                rect: rect(frame.origin, frame.size),
                title: if name.is_empty() {
                    owner
                } else {
                    format!("{owner}: {name}")
                },
            })
        })
        .collect()
}

fn rect(origin: CGPoint, size: CGSize) -> Rect {
    Rect::new(origin.x, origin.y, size.width, size.height)
}

fn attribute(
    element: &AXUIElement,
    name: &'static str,
) -> Result<Option<CFRetained<CFType>>, Error> {
    let name = CFString::from_static_str(name);
    let mut out: *const CFType = std::ptr::null();
    // SAFETY: `out` outlives the call.
    let error = unsafe { element.copy_attribute_value(&name, NonNull::from(&mut out)) };
    if error == AXError::APIDisabled {
        return Err(ax_denied());
    }
    Ok(NonNull::new(out.cast_mut())
        .filter(|_| error == AXError::Success)
        // SAFETY: a copied value is ours to release.
        .map(|value| unsafe { CFRetained::from_raw(value) }))
}

fn string(element: &AXUIElement, name: &'static str) -> Result<String, Error> {
    Ok(attribute(element, name)?
        .and_then(|v| v.downcast_ref::<CFString>().map(ToString::to_string))
        .unwrap_or_default())
}

fn elements_of(
    element: &AXUIElement,
    name: &'static str,
) -> Result<Vec<CFRetained<AXUIElement>>, Error> {
    let Some(value) = attribute(element, name)? else {
        return Ok(Vec::new());
    };
    let Some(list) = value.downcast_ref::<CFArray>() else {
        return Ok(Vec::new());
    };
    Ok((0..list.count())
        .filter_map(|i| {
            // SAFETY: an item of an array is a CF object that the array keeps.
            let item = unsafe { list.value_at_index(i).cast::<CFType>().as_ref() }?;
            let item = item.downcast_ref::<AXUIElement>()?;
            // SAFETY: retained here, so it outlives the array.
            Some(unsafe { CFRetained::retain(NonNull::from(item)) })
        })
        .collect())
}

fn frame_of(element: &AXUIElement) -> Result<Option<Rect>, Error> {
    let (Some(position), Some(size)) = (
        attribute(element, "AXPosition")?,
        attribute(element, "AXSize")?,
    ) else {
        return Ok(None);
    };
    let (Some(position), Some(size)) = (
        position.downcast_ref::<AXValue>(),
        size.downcast_ref::<AXValue>(),
    ) else {
        return Ok(None);
    };
    let (mut point, mut extent) = (CGPoint::default(), CGSize::default());
    // SAFETY: the out values have the asked types.
    let ok = unsafe {
        position.value(
            AXValueType::CGPoint,
            NonNull::from(&mut point).cast::<c_void>(),
        ) && size.value(
            AXValueType::CGSize,
            NonNull::from(&mut extent).cast::<c_void>(),
        )
    };
    Ok(ok.then(|| rect(point, extent)))
}

struct Target {
    id: u64,
    pid: u32,
    app: CFRetained<AXUIElement>,
}

// SAFETY: accessibility elements may be used from any thread, and a finder is
// used by one thread at a time.
unsafe impl Send for Target {}

impl Target {
    fn new(id: u64, pid: u32) -> Result<Self, Error> {
        // SAFETY: no arguments.
        if !unsafe { AXIsProcessTrusted() } {
            return Err(ax_denied());
        }
        // SAFETY: any process id may be given.
        let app = unsafe { AXUIElement::new_application(pid as libc::pid_t) };
        // SAFETY: a number of seconds.
        unsafe { app.set_messaging_timeout(0.1) };
        Ok(Self { id, pid, app })
    }

    fn frame(&self) -> Result<Rect, Error> {
        on_screen()
            .into_iter()
            .find(|w| w.id == self.id && w.pid == self.pid)
            .map(|w| w.rect)
            .ok_or_else(|| {
                Error::TargetGone("the window is closed, minimized or on another space".into())
            })
    }

    /// The accessibility windows with the same frame, at least one. Windows of
    /// one application that lie exactly on each other cannot be told apart.
    fn ax_windows(&self) -> Result<Vec<CFRetained<AXUIElement>>, Error> {
        let frame = self.frame()?;
        let close = |a: f64, b: f64| (a - b).abs() <= 2.0;
        let mut same = Vec::new();
        for candidate in elements_of(&self.app, "AXWindows")? {
            if frame_of(&candidate)?.is_some_and(|f| {
                close(f.x, frame.x)
                    && close(f.y, frame.y)
                    && close(f.width, frame.width)
                    && close(f.height, frame.height)
            }) {
                same.push(candidate);
            }
        }
        if same.is_empty() {
            return Err(Error::Unavailable(
                "no accessibility window matches the window".into(),
            ));
        }
        Ok(same)
    }
}

impl Backend for Target {
    fn window(&mut self) -> Result<Window, Error> {
        Ok(Window {
            id: self.id,
            rect: self.frame()?,
        })
    }

    fn elements(
        &mut self,
        deadline: Instant,
        visit: &mut dyn FnMut(Element) -> bool,
    ) -> Result<bool, Error> {
        let mut windows = self.ax_windows()?;
        if windows.len() > 1 {
            return Err(Error::Unavailable(format!(
                "{} accessibility windows match the window",
                windows.len()
            )));
        }
        let mut queue = VecDeque::from([windows.remove(0)]);
        let mut seen = 0;
        while let Some(element) = queue.pop_front() {
            if seen == MAX_NODES || Instant::now() >= deadline {
                return Ok(false);
            }
            seen += 1;
            let hidden = attribute(&element, "AXHidden")?
                .and_then(|v| v.downcast_ref::<CFBoolean>().map(CFBoolean::as_bool));
            if hidden == Some(true) {
                continue;
            }
            // The value of a password field is never asked for.
            if string(&element, "AXSubrole")? != "AXSecureTextField" {
                let mut texts = vec![string(&element, "AXTitle")?];
                // Buttons drawn as a symbol, as in Calculator, are named here.
                if texts[0].trim().is_empty() {
                    texts.push(string(&element, "AXDescription")?);
                }
                let role = string(&element, "AXRole")?;
                if [
                    "AXStaticText",
                    "AXTextField",
                    "AXTextArea",
                    "AXComboBox",
                    "AXCell",
                ]
                .contains(&role.as_str())
                {
                    texts.push(string(&element, "AXValue")?);
                }
                texts.dedup();
                if let Some(rect) = frame_of(&element)? {
                    for text in texts.into_iter().filter(|t| !t.trim().is_empty()) {
                        if !visit(Element { text, rect }) {
                            return Ok(true);
                        }
                    }
                }
            }
            let mut children = elements_of(&element, "AXVisibleChildren")?;
            if children.is_empty() {
                children = elements_of(&element, "AXChildren")?;
            }
            queue.extend(children);
        }
        Ok(true)
    }

    fn secrets(&mut self) -> Result<Vec<Rect>, Error> {
        let deadline = Instant::now() + SECRETS_WAIT;
        // Every candidate, so that a password field of the captured window is
        // painted over even when the windows cannot be told apart.
        let mut queue = VecDeque::from(self.ax_windows()?);
        let mut found = Vec::new();
        let mut seen = 0;
        while let Some(element) = queue.pop_front() {
            if seen == MAX_NODES || Instant::now() >= deadline {
                return Err(Error::CaptureFailed(
                    "password fields could not be ruled out in time".into(),
                ));
            }
            seen += 1;
            if string(&element, "AXSubrole")? == "AXSecureTextField" {
                found.extend(frame_of(&element)?);
            }
            queue.extend(elements_of(&element, "AXChildren")?);
        }
        Ok(found)
    }

    fn capture(&mut self) -> Result<Frame, Error> {
        if !CGPreflightScreenCaptureAccess() {
            return Err(Error::AccessDenied(
                "allow this program under Privacy & Security > Screen Recording".into(),
            ));
        }
        let area = self.frame()?;
        let (send, receive) = channel();
        let done = RcBlock::new(move |content: *mut SCShareableContent, _: *mut NSError| {
            // SAFETY: the pointer is null or a live object.
            let _ = send.send(unsafe { Retained::retain(content) }.map(Sent));
        });
        // SAFETY: the block lives until it was called.
        unsafe { SCShareableContent::getShareableContentWithCompletionHandler(&done) };
        let content = receive
            .recv_timeout(CAPTURE_WAIT)
            .ok()
            .flatten()
            .ok_or_else(|| Error::CaptureFailed("the windows could not be listed".into()))?;
        // SAFETY: plain getters and setters of ScreenCaptureKit.
        let (filter, config) = unsafe {
            let window = content
                .0
                .windows()
                .iter()
                .find(|w| u64::from(w.windowID()) == self.id)
                .ok_or_else(|| Error::TargetGone("the window cannot be captured".into()))?;
            let filter = SCContentFilter::initWithDesktopIndependentWindow(
                SCContentFilter::alloc(),
                &window,
            );
            let config = SCStreamConfiguration::new();
            let scale = f64::from(filter.pointPixelScale());
            config.setWidth((area.width * scale) as usize);
            config.setHeight((area.height * scale) as usize);
            config.setShowsCursor(false);
            config.setIgnoreShadowsSingleWindow(true);
            (filter, config)
        };
        let (send, receive) = channel();
        let done = RcBlock::new(move |image: *mut CGImage, _: *mut NSError| {
            let pixels = NonNull::new(image).and_then(|image| {
                // SAFETY: the image is alive during the call.
                pixels(unsafe { image.as_ref() })
            });
            let _ = send.send(pixels);
        });
        // SAFETY: the block lives until it was called.
        unsafe {
            SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(
                &filter,
                &config,
                Some(&done),
            );
        }
        let (width, height, rgb) = receive
            .recv_timeout(CAPTURE_WAIT)
            .ok()
            .flatten()
            .ok_or_else(|| Error::CaptureFailed("the window could not be captured".into()))?;
        Ok(Frame {
            width,
            height,
            rgb,
            rect: area,
        })
    }
}

/// An object handed from the completion queue to the caller, used by one thread
/// at a time.
struct Sent<T: objc2::Message>(Retained<T>);

// SAFETY: retain and release are thread safe, and only one thread uses it.
unsafe impl<T: objc2::Message> Send for Sent<T> {}

/// Width, height and RGB bytes of an image.
fn pixels(image: &CGImage) -> Option<(u32, u32, Vec<u8>)> {
    let (width, height) = (CGImage::width(Some(image)), CGImage::height(Some(image)));
    let mut data = vec![0_u8; width.checked_mul(height)?.checked_mul(4)?];
    let space = CGColorSpace::new_device_rgb()?;
    // SAFETY: the buffer holds the rows given here and outlives the context.
    let context = unsafe {
        CGBitmapContextCreate(
            data.as_mut_ptr().cast(),
            width,
            height,
            8,
            width * 4,
            Some(&space),
            CGImageAlphaInfo::NoneSkipLast.0 | CGImageByteOrderInfo::Order32Big.0,
        )
    }?;
    let all = CGRect::new(
        CGPoint::new(0.0, 0.0),
        CGSize::new(width as f64, height as f64),
    );
    CGContext::draw_image(Some(&context), all, Some(image));
    drop(context);
    Some((
        u32::try_from(width).ok()?,
        u32::try_from(height).ok()?,
        data.as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2]])
            .collect(),
    ))
}

pub fn frontmost() -> Result<Box<dyn Backend>, Error> {
    // Layer 0 holds ordinary application windows.
    let window = on_screen()
        .into_iter()
        .find(|w| w.layer == 0)
        .ok_or_else(|| Error::TargetGone("no application window is on screen".into()))?;
    Ok(Box::new(Target::new(window.id, window.pid)?))
}

pub fn open(id: u64, pid: Option<u32>) -> Result<Box<dyn Backend>, Error> {
    let window = on_screen()
        .into_iter()
        .find(|w| w.id == id && pid.is_none_or(|pid| pid == w.pid))
        .ok_or_else(|| Error::TargetGone("no such window on screen".into()))?;
    Ok(Box::new(Target::new(window.id, window.pid)?))
}

pub fn windows() -> Result<Vec<WindowInfo>, Error> {
    Ok(on_screen()
        .into_iter()
        .filter(|w| w.layer == 0)
        .map(|w| WindowInfo {
            id: w.id,
            pid: w.pid,
            title: w.title,
        })
        .collect())
}
