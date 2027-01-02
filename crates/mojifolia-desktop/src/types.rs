use serde::Serialize;

/// A rectangle on the screen, in the units the input functions of the system
/// take: points on macOS, physical pixels on Windows. The origin is the top left
/// of the main screen, so coordinates can be negative.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn center(&self) -> (f64, f64) {
        (self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    pub fn intersect(&self, other: &Rect) -> Option<Rect> {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let right = (self.x + self.width).min(other.x + other.width);
        let bottom = (self.y + self.height).min(other.y + other.height);
        (right > x && bottom > y).then(|| Rect::new(x, y, right - x, bottom - y))
    }

    pub fn holds(&self, (x, y): (f64, f64)) -> bool {
        (self.x..=self.x + self.width).contains(&x) && (self.y..=self.y + self.height).contains(&y)
    }

    /// Whole `(x, y, width, height)` around the rectangle.
    pub fn whole(&self) -> (i64, i64, i64, i64) {
        let (x, y) = (self.x.floor(), self.y.floor());
        let right = (self.x + self.width).ceil();
        let bottom = (self.y + self.height).ceil();
        (x as i64, y as i64, (right - x) as i64, (bottom - y) as i64)
    }
}

/// A visible element as the accessibility interface reports it.
#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    pub text: String,
    /// The frame of the whole element.
    pub rect: Rect,
}

/// A picture of a window: RGB pixels, row major without padding.
#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
    /// Where the pixels are on the screen.
    pub rect: Rect,
}

/// A window that can be searched.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WindowInfo {
    pub id: u64,
    pub pid: u32,
    pub title: String,
}

/// What the rectangle of a hit surrounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A line of text as the detector boxes it.
    Line,
    /// A whole element, such as a button with its margins.
    Element,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Ax,
    Ocr,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Hit {
    pub text: String,
    pub rect: Rect,
    pub kind: Kind,
    pub source: Source,
    /// `None` for the accessibility interface.
    pub confidence: Option<f32>,
    pub window_id: u64,
    /// Seconds since the finder was made.
    pub captured_at: f64,
    /// Changes whenever the picture of the window changes.
    pub generation: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Ok,
    #[default]
    NotFound,
    /// Some hits, but not everything was searched.
    Partial,
    Timeout,
    AccessDenied,
    TargetGone,
    Minimized,
    CaptureFailed,
    BackendUnavailable,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct SearchResult {
    pub hits: Vec<Hit>,
    pub status: Status,
    pub reason: String,
    pub elapsed_ms: f64,
    /// The area of the screen that was searched.
    pub area: Option<Rect>,
    /// The ways that were completed.
    pub completed: Vec<Source>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    AccessDenied(String),
    TargetGone(String),
    Minimized(String),
    CaptureFailed(String),
    Unavailable(String),
    /// The request itself is wrong.
    Invalid(String),
}

impl Error {
    pub fn status(&self) -> Status {
        match self {
            Self::AccessDenied(_) => Status::AccessDenied,
            Self::TargetGone(_) => Status::TargetGone,
            Self::Minimized(_) => Status::Minimized,
            Self::CaptureFailed(_) => Status::CaptureFailed,
            Self::Unavailable(_) | Self::Invalid(_) => Status::BackendUnavailable,
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (Self::AccessDenied(m)
        | Self::TargetGone(m)
        | Self::Minimized(m)
        | Self::CaptureFailed(m)
        | Self::Unavailable(m)
        | Self::Invalid(m)) = self;
        f.write_str(m)
    }
}

impl std::error::Error for Error {}
