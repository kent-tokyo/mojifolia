//! macOS: `AXUIElement` for elements, ScreenCaptureKit (macOS 14+) for pictures.
//!
//! Needs the Accessibility and the Screen Recording permission for the program
//! that runs this. Rectangles are points. Run on an Apple M4 with its built-in
//! display.

use std::collections::VecDeque;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::AllocAnyThread;
use objc2_application_services::{
    AXCopyMultipleAttributeOptions, AXError, AXIsProcessTrusted, AXUIElement, AXValue, AXValueType,
};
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
/// Elements asked ahead, half of them on a second thread. More threads gain
/// nothing.
const CHUNK: usize = 48;
/// Fewer are not worth a thread.
const THREADED: usize = 16;
/// Bands of a picture converted at the same time, if it has this many rows.
const BANDS: usize = 4;
const BANDED: usize = 256;

/// Width, height and RGB bytes.
type Picture = (u32, u32, Vec<u8>);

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

/// A CF object that may cross threads.
struct Shared<T>(T);

// SAFETY: accessibility elements may be used from any thread, their answers, the
// array of names and images are not changed, and retain and release are thread
// safe.
unsafe impl<T> Send for Shared<T> {}
// SAFETY: as above.
unsafe impl<T> Sync for Shared<T> {}

type Ui = Shared<CFRetained<AXUIElement>>;
type Value = Option<CFRetained<CFType>>;

fn attribute(element: &AXUIElement, name: &'static str) -> Result<Value, Error> {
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

fn string_of(value: &Value) -> String {
    value
        .as_ref()
        .and_then(|v| v.downcast_ref::<CFString>().map(ToString::to_string))
        .unwrap_or_default()
}

fn string(element: &AXUIElement, name: &'static str) -> Result<String, Error> {
    Ok(string_of(&attribute(element, name)?))
}

/// An item of an array of CF objects.
fn item(list: &CFArray, i: isize) -> Option<&CFType> {
    // SAFETY: an item of these arrays is a CF object that the array keeps.
    unsafe { list.value_at_index(i).cast::<CFType>().as_ref() }
}

fn elements_in(value: &Value) -> Vec<Ui> {
    let Some(list) = value.as_ref().and_then(|v| v.downcast_ref::<CFArray>()) else {
        return Vec::new();
    };
    (0..list.count())
        .filter_map(|i| {
            let element = item(list, i)?.downcast_ref::<AXUIElement>()?;
            // SAFETY: retained here, so it outlives the array.
            Some(Shared(unsafe {
                CFRetained::retain(NonNull::from(element))
            }))
        })
        .collect()
}

/// Attributes asked in one round trip.
struct Names {
    list: &'static [&'static str],
    array: Shared<CFRetained<CFArray<CFString>>>,
}

impl Names {
    fn new(list: &'static [&'static str]) -> Self {
        let names: Vec<_> = list.iter().map(|n| CFString::from_static_str(n)).collect();
        Self {
            list,
            array: Shared(CFArray::from_retained_objects(&names)),
        }
    }

    /// One value for each name. Asked one by one if they cannot be had at once,
    /// so that one slow attribute does not lose the element.
    fn of<const N: usize>(&self, element: &AXUIElement) -> Result<[Value; N], Error> {
        let mut out: *const CFArray = std::ptr::null();
        // SAFETY: an array of strings, and `out` outlives the call.
        let error = unsafe {
            element.copy_multiple_attribute_values(
                self.array.0.as_opaque(),
                AXCopyMultipleAttributeOptions(0),
                NonNull::from(&mut out),
            )
        };
        if error == AXError::APIDisabled {
            return Err(ax_denied());
        }
        let list = NonNull::new(out.cast_mut())
            .filter(|_| error == AXError::Success)
            // SAFETY: a copied array is ours to release.
            .map(|list| unsafe { CFRetained::from_raw(list) })
            .filter(|list| list.count() == N as isize);
        let mut values: [Value; N] = std::array::from_fn(|_| None);
        for (i, value) in values.iter_mut().enumerate() {
            let Some(list) = &list else {
                *value = attribute(element, self.list[i])?;
                continue;
            };
            let Some(found) = item(list, i as isize) else {
                continue;
            };
            // A missing attribute is an error in its place.
            match found.downcast_ref::<AXValue>().and_then(error_in) {
                Some(AXError::APIDisabled) => return Err(ax_denied()),
                Some(_) => {}
                // SAFETY: retained here, so it outlives the array.
                None => *value = Some(unsafe { CFRetained::retain(NonNull::from(found)) }),
            }
        }
        Ok(values)
    }
}

fn error_in(value: &AXValue) -> Option<AXError> {
    let mut out = AXError::Success;
    // SAFETY: the out value has the asked type.
    let ok = unsafe {
        value.value(
            AXValueType::AXError,
            NonNull::from(&mut out).cast::<c_void>(),
        )
    };
    ok.then_some(out)
}

/// What an element says, its frame aside.
struct Node {
    texts: Vec<String>,
    children: Vec<Ui>,
}

const NODE: &[&str] = &[
    "AXHidden",
    "AXSubrole",
    "AXRole",
    "AXTitle",
    "AXVisibleChildren",
    "AXChildren",
];

fn node(element: &AXUIElement, names: &Names) -> Result<Node, Error> {
    let [hidden, subrole, role, title, visible, all] = names.of(element)?;
    let mut texts = Vec::new();
    if hidden.and_then(|v| v.downcast_ref::<CFBoolean>().map(CFBoolean::as_bool)) == Some(true) {
        return Ok(Node {
            texts,
            children: Vec::new(),
        });
    }
    // The value of a password field is never asked for.
    if string_of(&subrole) != "AXSecureTextField" {
        texts.push(string_of(&title));
        // Buttons drawn as a symbol, as in Calculator, are named here.
        if texts[0].trim().is_empty() {
            texts.push(string(element, "AXDescription")?);
        }
        if [
            "AXStaticText",
            "AXTextField",
            "AXTextArea",
            "AXComboBox",
            "AXCell",
        ]
        .contains(&string_of(&role).as_str())
        {
            texts.push(string(element, "AXValue")?);
        }
        texts.dedup();
        texts.retain(|t| !t.trim().is_empty());
    }
    let mut children = elements_in(&visible);
    if children.is_empty() {
        children = elements_in(&all);
    }
    Ok(Node { texts, children })
}

/// [`node`] of each element, in order, on two threads. `None` from the deadline
/// on.
fn ask(chunk: &[Ui], names: &Names, deadline: Instant) -> Vec<Option<Result<Node, Error>>> {
    let half = |part: &[Ui]| -> Vec<_> {
        part.iter()
            .map(|element| (Instant::now() < deadline).then(|| node(&element.0, names)))
            .collect()
    };
    if chunk.len() < THREADED {
        return half(chunk);
    }
    let (front, back) = chunk.split_at(chunk.len() / 2);
    std::thread::scope(|scope| {
        let back = scope.spawn(|| half(back));
        let mut found = half(front);
        found.extend(back.join().unwrap_or_else(|e| std::panic::resume_unwind(e)));
        found
    })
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
    /// The filter of the last picture and the window it was made for.
    filter: Option<(Rect, Retained<SCContentFilter>)>,
}

// SAFETY: accessibility elements may be used from any thread, retain and release
// of the filter are thread safe, and a finder is used by one thread at a time.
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
        Ok(Self {
            id,
            pid,
            app,
            filter: None,
        })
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
    fn ax_windows(&self) -> Result<Vec<Ui>, Error> {
        let frame = self.frame()?;
        let close = |a: f64, b: f64| (a - b).abs() <= 2.0;
        let mut same = Vec::new();
        for candidate in elements_in(&attribute(&self.app, "AXWindows")?) {
            if frame_of(&candidate.0)?.is_some_and(|f| {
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

impl Target {
    /// The walk of [`Backend::matching`].
    fn walk(
        &self,
        deadline: Instant,
        wanted: &dyn Fn(&str) -> bool,
        visit: &mut dyn FnMut(Element) -> bool,
    ) -> Result<bool, Error> {
        let mut windows = self.ax_windows()?;
        if windows.len() > 1 {
            return Err(Error::Unavailable(format!(
                "{} accessibility windows match the window",
                windows.len()
            )));
        }
        let names = Names::new(NODE);
        let mut queue = VecDeque::from([windows.remove(0)]);
        let mut seen = 0;
        while !queue.is_empty() {
            let take = queue.len().min(CHUNK).min(MAX_NODES - seen);
            if take == 0 {
                return Ok(false);
            }
            seen += take;
            let chunk: Vec<Ui> = queue.drain(..take).collect();
            for (element, node) in chunk.iter().zip(ask(&chunk, &names, deadline)) {
                let Some(node) = node else {
                    return Ok(false);
                };
                let Node { texts, children } = node?;
                let mut texts = texts.into_iter().filter(|t| wanted(t)).peekable();
                if texts.peek().is_some() {
                    match frame_of(&element.0)? {
                        Some(rect) => {
                            for text in texts {
                                if !visit(Element { text, rect }) {
                                    return Ok(true);
                                }
                            }
                        }
                        // The application stopped answering.
                        None if Instant::now() >= deadline => return Ok(false),
                        None => {}
                    }
                }
                queue.extend(children);
            }
        }
        Ok(true)
    }

    /// Start a capture through `filter`. The size is that of the window now.
    fn shoot(filter: &SCContentFilter, area: Rect) -> Receiver<Option<Picture>> {
        // SAFETY: plain getters and setters of ScreenCaptureKit.
        let config = unsafe {
            let config = SCStreamConfiguration::new();
            let scale = f64::from(filter.pointPixelScale());
            config.setWidth((area.width * scale) as usize);
            config.setHeight((area.height * scale) as usize);
            config.setShowsCursor(false);
            config.setIgnoreShadowsSingleWindow(true);
            config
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
                filter,
                &config,
                Some(&done),
            );
        }
        receive
    }

    /// List the windows and make a filter for this one.
    fn new_filter(&self) -> Result<Retained<SCContentFilter>, Error> {
        let (send, receive) = channel();
        let done = RcBlock::new(move |content: *mut SCShareableContent, _: *mut NSError| {
            // SAFETY: the pointer is null or a live object.
            let _ = send.send(unsafe { Retained::retain(content) }.map(Sent));
        });
        // SAFETY: the block lives until it was called.
        unsafe {
            SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(
                true, true, &done,
            );
        }
        let content = receive
            .recv_timeout(CAPTURE_WAIT)
            .ok()
            .flatten()
            .ok_or_else(|| Error::CaptureFailed("the windows could not be listed".into()))?;
        // SAFETY: plain getters and an initializer of ScreenCaptureKit.
        unsafe {
            let window = content
                .0
                .windows()
                .iter()
                .find(|w| u64::from(w.windowID()) == self.id)
                .ok_or_else(|| Error::TargetGone("the window cannot be captured".into()))?;
            Ok(SCContentFilter::initWithDesktopIndependentWindow(
                SCContentFilter::alloc(),
                &window,
            ))
        }
    }
}

fn taken(shot: Receiver<Option<Picture>>) -> Option<Picture> {
    shot.recv_timeout(CAPTURE_WAIT).ok().flatten()
}

fn recording_allowed() -> Result<(), Error> {
    if CGPreflightScreenCaptureAccess() {
        return Ok(());
    }
    Err(Error::AccessDenied(
        "allow this program under Privacy & Security > Screen Recording".into(),
    ))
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
        self.walk(deadline, &|_| true, visit)
    }

    fn matching(
        &mut self,
        deadline: Instant,
        wanted: &dyn Fn(&str) -> bool,
        visit: &mut dyn FnMut(Element) -> bool,
    ) -> Result<bool, Error> {
        self.walk(deadline, wanted, visit)
    }

    fn secrets(&mut self) -> Result<Vec<Rect>, Error> {
        let deadline = Instant::now() + SECRETS_WAIT;
        // Every candidate, so that a password field of the captured window is
        // painted over even when the windows cannot be told apart.
        let mut queue = VecDeque::from(self.ax_windows()?);
        let names = Names::new(&["AXSubrole", "AXChildren"]);
        let mut found = Vec::new();
        let mut seen = 0;
        while let Some(element) = queue.pop_front() {
            if seen == MAX_NODES || Instant::now() >= deadline {
                return Err(Error::CaptureFailed(
                    "password fields could not be ruled out in time".into(),
                ));
            }
            seen += 1;
            let [subrole, children] = names.of(&element.0)?;
            if string_of(&subrole) == "AXSecureTextField" {
                found.extend(frame_of(&element.0)?);
            }
            queue.extend(elements_in(&children));
        }
        Ok(found)
    }

    fn capture(&mut self) -> Result<Frame, Error> {
        let area = self.frame().or_else(|e| {
            recording_allowed()?;
            Err(e)
        })?;
        // A filter is kept only while the window stays where it is.
        let kept = self.filter.take().filter(|(rect, _)| *rect == area);
        let mut got = None;
        if let Some((_, filter)) = kept {
            let shot = Self::shoot(&filter, area);
            // The check is slow, so it is made while the picture is taken.
            recording_allowed()?;
            got = taken(shot).map(|picture| (filter, picture));
        }
        if got.is_none() {
            recording_allowed()?;
            let filter = self.new_filter().or_else(|e| {
                recording_allowed()?;
                Err(e)
            })?;
            got = taken(Self::shoot(&filter, area)).map(|picture| (filter, picture));
        }
        let Some((filter, (width, height, rgb))) = got else {
            recording_allowed()?;
            return Err(Error::CaptureFailed(
                "the window could not be captured".into(),
            ));
        };
        self.filter = Some((area, filter));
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
fn pixels(image: &CGImage) -> Option<Picture> {
    let (width, height) = (CGImage::width(Some(image)), CGImage::height(Some(image)));
    let bands = if height < BANDED { 1 } else { BANDS };
    Some((
        u32::try_from(width).ok()?,
        u32::try_from(height).ok()?,
        rgb(image, bands)?,
    ))
}

/// The RGB bytes, drawn in `bands` horizontal bands, each on its own thread.
fn rgb(image: &CGImage, bands: usize) -> Option<Vec<u8>> {
    let (width, height) = (CGImage::width(Some(image)), CGImage::height(Some(image)));
    let mut out = vec![0_u8; width.checked_mul(height)?.checked_mul(3)?];
    if out.is_empty() {
        return None;
    }
    let rows = height.div_ceil(bands);
    let image = Shared(image);
    std::thread::scope(|scope| {
        let threads: Vec<_> = out
            .chunks_mut(rows * width * 3)
            .enumerate()
            .map(|(i, band)| {
                let image = &image;
                scope.spawn(move || draw_band(image.0, i * rows, band))
            })
            .collect();
        threads
            .into_iter()
            .try_for_each(|t| t.join().ok().flatten())
    })?;
    Some(out)
}

/// Draw the rows of `image` from `top` on into `out`, as many as it holds.
fn draw_band(image: &CGImage, top: usize, out: &mut [u8]) -> Option<()> {
    let (width, height) = (CGImage::width(Some(image)), CGImage::height(Some(image)));
    let rows = out.len() / (width * 3);
    let mut data = vec![0_u8; width.checked_mul(rows)?.checked_mul(4)?];
    let space = CGColorSpace::new_device_rgb()?;
    // SAFETY: the buffer holds the rows given here and outlives the context.
    let context = unsafe {
        CGBitmapContextCreate(
            data.as_mut_ptr().cast(),
            width,
            rows,
            8,
            width * 4,
            Some(&space),
            CGImageAlphaInfo::NoneSkipLast.0 | CGImageByteOrderInfo::Order32Big.0,
        )
    }?;
    // The origin is at the bottom left, so the rows below the band stick out
    // under the context.
    let all = CGRect::new(
        CGPoint::new(0.0, -((height - top - rows) as f64)),
        CGSize::new(width as f64, height as f64),
    );
    CGContext::draw_image(Some(&context), all, Some(image));
    drop(context);
    for (to, from) in out
        .as_chunks_mut::<3>()
        .0
        .iter_mut()
        .zip(data.as_chunks::<4>().0)
    {
        to.copy_from_slice(&from[..3]);
    }
    Some(())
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

#[cfg(test)]
mod tests {
    use objc2_core_graphics::{kCGColorSpaceDisplayP3, CGBitmapContextCreateImage};

    use super::*;

    #[test]
    fn bands_give_the_values_of_a_single_draw() {
        let (width, height) = (333, 1001);
        let mut seed = 1_u32;
        let mut data: Vec<u8> = (0..width * height * 4)
            .map(|_| {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                (seed >> 16) as u8
            })
            .collect();
        // SAFETY: a constant name.
        let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceDisplayP3 })).unwrap();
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
        }
        .unwrap();
        let image = CGBitmapContextCreateImage(Some(&context)).unwrap();
        let single = rgb(&image, 1).unwrap();
        // The colours are converted, so the draw is not a plain copy.
        assert!(single
            .chunks(3)
            .zip(data.chunks(4))
            .any(|(a, b)| a != &b[..3]));
        for bands in [2, 3, BANDS] {
            assert!(rgb(&image, bands).unwrap() == single, "{bands} bands");
        }
        assert_eq!(pixels(&image), Some((333, 1001, single)));
    }
}
