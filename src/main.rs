/// Written to the given path when it does not exist, by file name.
const MANIFESTS: [(&str, &str); 6] = [
    (
        "local-v6-auto.toml",
        include_str!("../models/local-v6-auto.toml"),
    ),
    (
        "local-v6-accurate.toml",
        include_str!("../models/local-v6-accurate.toml"),
    ),
    (
        "local-detect.toml",
        include_str!("../models/local-detect.toml"),
    ),
    ("local.toml", include_str!("../models/local.toml")),
    ("local-v6.toml", include_str!("../models/local-v6.toml")),
    (
        "local-handwriting.toml",
        include_str!("../models/local-handwriting.toml"),
    ),
];

fn main() -> std::process::ExitCode {
    mojifolia_cli::main(&MANIFESTS)
}
