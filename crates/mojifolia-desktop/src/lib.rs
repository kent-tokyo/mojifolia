//! Find a text such as 保存 in the window of a desktop application and return
//! where it is on the screen.
//!
//! The accessibility interface of the system is asked first. If it has no
//! match, a picture of the window is read with mojifolia. Nothing is clicked,
//! typed, saved or sent, and password fields are never read.
//!
//! [`TextFinder::frontmost`] and the other constructors work on Windows and
//! macOS. Elsewhere they return [`Error::Unavailable`].

mod finder;
mod ocr;
mod types;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

pub use finder::{Backend, Match, Mode, Search, TextFinder, TextReader, TextRegion, Window};
pub use ocr::MojifoliaOcr;
pub use types::{Element, Error, Frame, Hit, Kind, Rect, SearchResult, Source, Status, WindowInfo};

#[cfg(target_os = "macos")]
use macos as system;
#[cfg(windows)]
use windows as system;

#[cfg(not(any(windows, target_os = "macos")))]
mod system {
    use crate::{Backend, Error, WindowInfo};

    fn none<T>() -> Result<T, Error> {
        Err(Error::Unavailable(
            "only Windows and macOS windows can be searched".into(),
        ))
    }

    pub fn frontmost() -> Result<Box<dyn Backend>, Error> {
        none()
    }

    pub fn open(_id: u64, _pid: Option<u32>) -> Result<Box<dyn Backend>, Error> {
        none()
    }

    pub fn windows() -> Result<Vec<WindowInfo>, Error> {
        none()
    }
}

/// The application windows on screen.
pub fn windows_on_screen() -> Result<Vec<WindowInfo>, Error> {
    system::windows()
}

impl TextFinder {
    /// The window in front now. The finder stays with it.
    pub fn frontmost(reader: Option<Box<dyn TextReader>>) -> Result<Self, Error> {
        Ok(Self::new(system::frontmost()?, reader))
    }

    /// One window by its id: the window handle on Windows, the window number on
    /// macOS. With `pid`, the window must belong to that process.
    pub fn for_window(
        id: u64,
        pid: Option<u32>,
        reader: Option<Box<dyn TextReader>>,
    ) -> Result<Self, Error> {
        Ok(Self::new(system::open(id, pid)?, reader))
    }
}
