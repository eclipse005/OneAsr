use std::io::Write;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let path = args.next().ok_or("用法: break_demo <文稿> [语言] [预设]")?;
    let lang = args.next().unwrap_or_else(|| "zh".into());
    let preset = args.next().unwrap_or_else(|| "standard".into());

    let raw = std::fs::read_to_string(&path)?;
    let broken = oneasr_core::sentence_boundary::break_long_lines(&raw, &lang, &preset);

    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    out.write_all(broken.as_bytes())?;
    out.write_all(b"\n")?;
    Ok(())
}
