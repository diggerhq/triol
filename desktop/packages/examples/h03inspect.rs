//! Host tool: open each DMG with tirol-packages and print one line per image,
//! `<file> OK <bundle cnid> <fat index|thin> <slice offset> <slice len>` or
//! `<file> ERR <code> <detail>`. `--extract OUT` writes the selected slice of the last image.
use std::env;
use std::fs;

fn main() {
    let mut args: Vec<String> = env::args().skip(1).collect();
    let mut extract = None;
    if let Some(i) = args.iter().position(|a| a == "--extract") {
        extract = Some(args.remove(i + 1));
        args.remove(i);
    }
    let mut xml = vec![0u8; tirol_packages::udif::MAX_XML];
    let mut info = vec![0u8; tirol_packages::bundle::MAX_INFO];
    let mut exe = vec![0u8; 8 << 20];
    for path in &args {
        let img = fs::read(path).expect("read image");
        match tirol_packages::open_image(&img, &mut xml, &mut info, &mut exe) {
            Ok(app) => {
                let idx = app.slice.fat_index.map_or("thin".into(), |i| i.to_string());
                println!(
                    "{path} OK {} {idx} {} {}",
                    app.bundle.cnid,
                    app.slice.range.start,
                    app.slice.range.len()
                );
                if let Some(out) = &extract {
                    fs::write(out, app.payload()).expect("write slice");
                }
            }
            Err(e) => println!("{path} ERR {} {}", e.code(), e.detail()),
        }
    }
}
