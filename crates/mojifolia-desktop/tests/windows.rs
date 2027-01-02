//! Search a real window. Needs a desktop session and the downloaded models.
#![cfg(windows)]

use std::process::{Child, Command};
use std::time::{Duration, Instant};

use mojifolia_desktop::{
    windows_on_screen, Match, Mode, MojifoliaOcr, Search, Source, Status, TextFinder,
};

struct App(Child);

impl Drop for App {
    fn drop(&mut self) {
        let _ = self.0.kill();
    }
}

#[test]
#[ignore = "opens a window and needs model files"]
fn a_real_window_is_searched() {
    let here = env!("CARGO_MANIFEST_DIR");
    let flag = std::env::temp_dir().join(format!("mojifolia-{}.flag", std::process::id()));
    let _app = App(Command::new("powershell")
        .args(["-NoProfile", "-STA", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(format!("{here}/tests/windows_app.ps1"))
        .arg(&flag)
        .spawn()
        .unwrap());
    let start = Instant::now();
    let id = loop {
        let found = windows_on_screen()
            .unwrap()
            .into_iter()
            .find(|w| w.title == "mojifolia desktop test");
        if let Some(window) = found {
            break window.id;
        }
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "the test window did not open"
        );
        std::thread::sleep(Duration::from_millis(200));
    };
    std::thread::sleep(Duration::from_secs(1));

    let ocr = MojifoliaOcr::new(format!("{here}/../../models/local-v6.toml"));
    let mut finder = TextFinder::for_window(id, None, Some(Box::new(ocr))).unwrap();
    finder.prepare_ocr().unwrap();
    let elements = Search {
        mode: Mode::Ax,
        timeout: Duration::from_secs(5),
        ..Search::default()
    };
    let patient = Search {
        timeout: Duration::from_secs(30),
        ..Search::default()
    };

    let saved = finder.find("保存", &elements).unwrap();
    println!("{saved:?}");
    if saved.hits.is_empty() {
        let all = Search {
            matching: Match::Contains,
            ..elements
        };
        for letter in ["保", "a", "e"] {
            println!(
                "{letter}: {:?}",
                finder.find_all(letter, &all).unwrap().hits
            );
        }
    }
    assert_eq!(saved.status, Status::Ok);
    assert_eq!(saved.completed, [Source::Ax]);
    let area = saved.area.unwrap();
    assert!(area.holds(saved.hits[0].rect.center()));
    assert_eq!(finder.find_all("保存", &elements).unwrap().hits.len(), 1);
    let secret = Search {
        matching: Match::Contains,
        ..elements
    };
    assert!(finder.find("himitsu", &secret).unwrap().hits.is_empty());

    // Drawn at (240, 40) of a 420 x 240 client area, whatever the scale.
    let drawn = finder.find("承認", &patient).unwrap();
    println!("{drawn:?}");
    assert_eq!(drawn.status, Status::Ok);
    assert_eq!(drawn.hits[0].source, Source::Ocr);
    let (x, y) = drawn.hits[0].rect.center();
    let (x, y) = ((x - area.x) / area.width, (y - area.y) / area.height);
    assert!(
        (0.55..0.85).contains(&x) && (0.12..0.38).contains(&y),
        "{x} {y}"
    );

    assert_eq!(finder.find_all("保存", &patient).unwrap().hits.len(), 1);

    // Ask the window to do something and wait until it did.
    let tell = |what: &str| {
        // Renamed into place, so that the window never reads half of it.
        let half = flag.with_extension("tmp");
        std::fs::write(&half, what).unwrap();
        std::fs::rename(&half, &flag).unwrap();
        let start = Instant::now();
        while flag.exists() {
            assert!(start.elapsed() < Duration::from_secs(30), "{what}");
            std::thread::sleep(Duration::from_millis(100));
        }
        std::thread::sleep(Duration::from_secs(1));
    };
    finder.ttl = Duration::ZERO;

    // A window that only moved: the same text, somewhere else.
    let before = finder.find("承認", &patient).unwrap().hits[0].rect;
    tell("move");
    let moved = finder.find("承認", &patient).unwrap().hits[0].rect;
    assert!(moved.x > before.x + 30.0, "{before:?} {moved:?}");
    assert_eq!((moved.width, moved.height), (before.width, before.height));

    // Other text is drawn in a larger window.
    tell("change");
    let changed = finder.find("却下", &patient).unwrap();
    println!("{changed:?}");
    assert_eq!(changed.status, Status::Ok);
    let area = changed.area.unwrap();
    let (x, y) = changed.hits[0].rect.center();
    let (x, y) = ((x - area.x) / area.width, (y - area.y) / area.height);
    assert!(
        (0.48..0.75).contains(&x) && (0.10..0.33).contains(&y),
        "{x} {y}"
    );
    assert_eq!(
        finder.find("承認", &patient).unwrap().status,
        Status::NotFound
    );
    assert_eq!(finder.find_all("保存", &patient).unwrap().hits.len(), 1);
    let hidden = Search {
        matching: Match::Contains,
        ..patient
    };
    assert!(finder.find("himitsu", &hidden).unwrap().hits.is_empty());

    // How long a look takes on this machine.
    for (name, query, search) in [
        ("elements", "保存", &elements),
        ("elements, then the picture", "却下", &patient),
    ] {
        let mut times: Vec<f64> = (0..20)
            .map(|_| finder.find(query, search).unwrap().elapsed_ms)
            .collect();
        times.sort_by(f64::total_cmp);
        println!("{name}: p50 {:.1} ms, max {:.1} ms", times[10], times[19]);
    }
}
