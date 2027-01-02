//! Windows: UI Automation for elements, `PrintWindow` for pictures.
//!
//! UI Automation runs on a thread of its own, in the multithreaded apartment,
//! so that a provider that hangs cannot hold the caller past the deadline.
//! Rectangles are physical pixels: a thread that asks for one is per-monitor
//! DPI aware for the call, and the setting of the host program is left alone.
//! Only the client area of the window is searched.

use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, FILETIME, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC,
    GetDIBits, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS,
};
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationElement, IUIAutomationValuePattern,
    TreeScope_Subtree, UIA_BoundingRectanglePropertyId, UIA_ControlTypePropertyId,
    UIA_IsOffscreenPropertyId, UIA_IsPasswordPropertyId, UIA_NamePropertyId, UIA_ValuePatternId,
    UIA_ValueValuePropertyId,
};
use windows::Win32::UI::HiDpi::{
    SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClientRect, GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId,
    IsIconic, IsWindow, IsWindowVisible,
};

use crate::{Backend, Element, Error, Frame, Rect, Window, WindowInfo};

const MAX_NODES: i32 = 5000;
/// How long password fields may take to be found.
const SECRETS_WAIT: Duration = Duration::from_secs(2);
/// For how long one walk of the window answers both questions.
const FRESH: Duration = Duration::from_millis(200);

/// Per-monitor DPI awareness of this thread, until dropped.
struct PhysicalPixels(DPI_AWARENESS_CONTEXT);

impl PhysicalPixels {
    fn new() -> Self {
        // SAFETY: changes only the calling thread.
        Self(unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) })
    }
}

impl Drop for PhysicalPixels {
    fn drop(&mut self) {
        if !self.0 .0.is_null() {
            // SAFETY: restores what this thread had.
            unsafe { SetThreadDpiAwarenessContext(self.0) };
        }
    }
}

fn handle(id: u64) -> HWND {
    HWND(id as usize as *mut core::ffi::c_void)
}

fn owner(hwnd: HWND) -> u32 {
    let mut pid = 0;
    // SAFETY: `pid` outlives the call.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    pid
}

/// When the process started, so that a reused id is not taken for it.
fn started(pid: u32) -> Option<u64> {
    // SAFETY: the handle is closed below, and the times outlive the call.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut times = [FILETIME::default(); 4];
        let [created, exit, kernel, user] = &mut times;
        let read = GetProcessTimes(process, created, exit, kernel, user);
        let _ = CloseHandle(process);
        read.ok()?;
        Some(u64::from(times[0].dwHighDateTime) << 32 | u64::from(times[0].dwLowDateTime))
    }
}

/// What one walk of a window found.
#[derive(Default)]
struct Tree {
    elements: Vec<Element>,
    passwords: Vec<Rect>,
}

struct Uia {
    requests: Sender<u64>,
    answers: Receiver<Result<Tree, String>>,
    /// A request whose answer has not arrived.
    pending: bool,
    last: Option<(Instant, Tree)>,
}

impl Uia {
    fn start() -> Self {
        let (requests, work) = channel::<u64>();
        let (answer, answers) = channel();
        std::thread::spawn(move || {
            // SAFETY: this thread is ours.
            let automation: Result<IUIAutomation, _> = unsafe {
                SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
            };
            for id in work {
                let tree = match &automation {
                    Ok(automation) => walk(automation, handle(id)),
                    Err(e) => Err(e.clone()),
                };
                if answer.send(tree.map_err(|e| e.to_string())).is_err() {
                    break;
                }
            }
        });
        Self {
            requests,
            answers,
            pending: false,
            last: None,
        }
    }

    fn receive(&mut self, deadline: Instant) -> Result<Option<Result<Tree, String>>, Error> {
        match self
            .answers
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        {
            Ok(answer) => {
                self.pending = false;
                Ok(Some(answer))
            }
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(RecvTimeoutError::Disconnected) => {
                Err(Error::Unavailable("UI Automation stopped".into()))
            }
        }
    }

    /// The tree of the window as it is now, or `None` past the deadline.
    fn tree(&mut self, id: u64, deadline: Instant) -> Result<Option<&Tree>, Error> {
        // An answer to an earlier request is out of date: drop it.
        if self.pending && self.receive(deadline)?.is_none() {
            return Ok(None);
        }
        self.requests
            .send(id)
            .map_err(|_| Error::Unavailable("UI Automation stopped".into()))?;
        self.pending = true;
        match self.receive(deadline)? {
            None => Ok(None),
            Some(Err(e)) => Err(Error::Unavailable(format!("UI Automation failed: {e}"))),
            Some(Ok(tree)) => Ok(Some(&self.last.insert((Instant::now(), tree)).1)),
        }
    }
}

fn rect(r: RECT) -> Rect {
    Rect::new(
        r.left.into(),
        r.top.into(),
        (r.right - r.left).into(),
        (r.bottom - r.top).into(),
    )
}

/// Every element of the window with its properties in one call.
fn walk(automation: &IUIAutomation, hwnd: HWND) -> windows::core::Result<Tree> {
    let mut tree = Tree::default();
    // SAFETY: COM calls on objects of this thread's apartment.
    unsafe {
        let cache = automation.CreateCacheRequest()?;
        for property in [
            UIA_NamePropertyId,
            UIA_BoundingRectanglePropertyId,
            UIA_IsOffscreenPropertyId,
            UIA_IsPasswordPropertyId,
            UIA_ControlTypePropertyId,
            UIA_ValueValuePropertyId,
        ] {
            cache.AddProperty(property)?;
        }
        cache.AddPattern(UIA_ValuePatternId)?;
        let root = automation.ElementFromHandle(hwnd)?;
        let found = root.FindAllBuildCache(
            TreeScope_Subtree,
            &automation.ControlViewCondition()?,
            &cache,
        )?;
        for i in 0..found.Length()?.min(MAX_NODES) {
            let element: IUIAutomationElement = found.GetElement(i)?;
            let frame = rect(element.CachedBoundingRectangle()?);
            if element.CachedIsPassword()?.as_bool() {
                tree.passwords.push(frame);
                continue; // its value is never asked for
            }
            if element.CachedIsOffscreen()?.as_bool() || frame.width <= 0.0 || frame.height <= 0.0 {
                continue;
            }
            let name = String::from_utf16_lossy(&element.CachedName()?);
            let value = element
                .GetCachedPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                .and_then(|p| p.CachedValue())
                .map(|v| String::from_utf16_lossy(&v))
                .unwrap_or_default();
            let mut texts = vec![name];
            if !texts.contains(&value) {
                texts.push(value);
            }
            for text in texts {
                if !text.trim().is_empty() {
                    tree.elements.push(Element { text, rect: frame });
                }
            }
        }
    }
    Ok(tree)
}

struct Target {
    id: u64,
    pid: u32,
    started: Option<u64>,
    uia: Uia,
}

impl Target {
    fn new(id: u64, pid: Option<u32>) -> Result<Self, Error> {
        // SAFETY: any value may be asked about.
        if !unsafe { IsWindow(Some(handle(id))) }.as_bool() {
            return Err(Error::TargetGone("no such window".into()));
        }
        let owner = owner(handle(id));
        if pid.is_some_and(|pid| pid != owner) {
            return Err(Error::TargetGone(
                "the window belongs to another process".into(),
            ));
        }
        Ok(Self {
            id,
            pid: owner,
            started: started(owner),
            uia: Uia::start(),
        })
    }

    fn client_area(&mut self) -> Result<Rect, Error> {
        let hwnd = handle(self.id);
        // SAFETY: the out parameters outlive the calls.
        unsafe {
            if !IsWindow(Some(hwnd)).as_bool()
                || owner(hwnd) != self.pid
                || started(self.pid) != self.started
            {
                return Err(Error::TargetGone(
                    "the window is closed or belongs to another process now".into(),
                ));
            }
            if IsIconic(hwnd).as_bool() {
                return Err(Error::Minimized("the window is minimized".into()));
            }
            let _pixels = PhysicalPixels::new();
            let (mut client, mut origin) = (RECT::default(), POINT::default());
            GetClientRect(hwnd, &mut client)
                .map_err(|e| Error::TargetGone(format!("the window has no client area: {e}")))?;
            if !ClientToScreen(hwnd, &mut origin).as_bool() {
                return Err(Error::TargetGone("the window has no place".into()));
            }
            Ok(Rect::new(
                origin.x.into(),
                origin.y.into(),
                client.right.into(),
                client.bottom.into(),
            ))
        }
    }
}

impl Backend for Target {
    fn window(&mut self) -> Result<Window, Error> {
        Ok(Window {
            id: self.id,
            rect: self.client_area()?,
        })
    }

    fn elements(
        &mut self,
        deadline: Instant,
        visit: &mut dyn FnMut(Element) -> bool,
    ) -> Result<bool, Error> {
        let Some(tree) = self.uia.tree(self.id, deadline)? else {
            return Ok(false);
        };
        for element in &tree.elements {
            if !visit(element.clone()) {
                break;
            }
        }
        Ok(true)
    }

    fn secrets(&mut self) -> Result<Vec<Rect>, Error> {
        if let Some((at, tree)) = &self.uia.last {
            if at.elapsed() < FRESH {
                return Ok(tree.passwords.clone());
            }
        }
        match self.uia.tree(self.id, Instant::now() + SECRETS_WAIT)? {
            Some(tree) => Ok(tree.passwords.clone()),
            None => Err(Error::CaptureFailed(
                "password fields could not be ruled out in time".into(),
            )),
        }
    }

    fn capture(&mut self) -> Result<Frame, Error> {
        let area = self.client_area()?;
        let (width, height) = (area.width as i32, area.height as i32);
        if width <= 0 || height <= 0 {
            return Err(Error::CaptureFailed("the window has no client area".into()));
        }
        let hwnd = handle(self.id);
        let _pixels = PhysicalPixels::new();
        let mut bgra = vec![0_u8; width as usize * height as usize * 4];
        // SAFETY: every object made here is released here, and the buffer holds
        // `height` rows of 32 bit pixels.
        let copied = unsafe {
            let screen = GetDC(Some(hwnd));
            let memory = CreateCompatibleDC(Some(screen));
            let bitmap = CreateCompatibleBitmap(screen, width, height);
            let old = SelectObject(memory, bitmap.into());
            // The client area only (1), also what the GPU composes (2).
            let printed = PrintWindow(hwnd, memory, PRINT_WINDOW_FLAGS(1 | 2)).as_bool();
            SelectObject(memory, old);
            let mut info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height, // top row first
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let rows = GetDIBits(
                memory,
                bitmap,
                0,
                height as u32,
                Some(bgra.as_mut_ptr().cast()),
                &mut info,
                DIB_RGB_COLORS,
            );
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(memory);
            ReleaseDC(Some(hwnd), screen);
            printed && rows == height
        };
        if !copied {
            return Err(Error::CaptureFailed(
                "the window could not be captured".into(),
            ));
        }
        Ok(Frame {
            width: width as u32,
            height: height as u32,
            rgb: bgra
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[2], p[1], p[0]])
                .collect(),
            rect: area,
        })
    }
}

pub fn frontmost() -> Result<Box<dyn Backend>, Error> {
    // SAFETY: no arguments.
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.0.is_null() {
        return Err(Error::TargetGone("no window is in front".into()));
    }
    open(hwnd.0 as usize as u64, None)
}

pub fn open(id: u64, pid: Option<u32>) -> Result<Box<dyn Backend>, Error> {
    Ok(Box::new(Target::new(id, pid)?))
}

unsafe extern "system" fn list(hwnd: HWND, out: LPARAM) -> windows::core::BOOL {
    // SAFETY: `out` is the vector given to `EnumWindows` below.
    let out = unsafe { &mut *(out.0 as *mut Vec<WindowInfo>) };
    let mut title = [0_u16; 512];
    // SAFETY: the buffer outlives the call.
    unsafe {
        if IsWindowVisible(hwnd).as_bool() {
            let length = GetWindowTextW(hwnd, &mut title).max(0) as usize;
            if length > 0 {
                out.push(WindowInfo {
                    id: hwnd.0 as usize as u64,
                    pid: owner(hwnd),
                    title: String::from_utf16_lossy(&title[..length]),
                });
            }
        }
    }
    true.into()
}

pub fn windows() -> Result<Vec<WindowInfo>, Error> {
    let mut out: Vec<WindowInfo> = Vec::new();
    // SAFETY: `out` outlives the enumeration.
    unsafe { EnumWindows(Some(list), LPARAM(&raw mut out as isize)) }
        .map_err(|e| Error::Unavailable(format!("windows could not be listed: {e}")))?;
    Ok(out)
}
