//! Prints a tab file's first track (or the track given) as a PDF and an
//! SVG of each page: `cargo run -p tabby-core --example print -- song.gp5 out [track]`.

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let (Some(src), Some(out)) = (args.get(1), args.get(2)) else {
        anyhow::bail!("usage: print <tab file> <output stem> [track]");
    };
    let track: usize = args.get(3).and_then(|t| t.parse().ok()).unwrap_or(0);
    let path = std::path::Path::new(src);
    let doc = match tabby_core::files::kind(path) {
        tabby_core::files::Kind::Import => tabby_core::files::import(path, None)?,
        _ => tabby_core::files::open(path)?,
    };
    let sheets = tabby_core::print::sheets(&doc, track, tabby_core::layout::Page::A4, true, true);
    std::fs::write(
        format!("{out}.pdf"),
        tabby_core::print::pdf(&sheets, &doc.info.title),
    )?;
    for (i, s) in sheets.iter().enumerate() {
        std::fs::write(format!("{out}-{}.svg", i + 1), tabby_core::print::svg(s))?;
    }
    println!("{} pages", sheets.len());
    Ok(())
}
