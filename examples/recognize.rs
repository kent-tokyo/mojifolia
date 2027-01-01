use mojifolia::{Engine, Language, Options};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let engine = Engine::from_manifest("models/local-v6.toml")?;
    let options = Options::default().with_language(Language::Ja);
    let page = engine.recognize_bytes(&std::fs::read("page.png")?, &options)?;
    println!("{}", page.plain_text());
    Ok(())
}
