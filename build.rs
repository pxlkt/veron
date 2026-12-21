/// Compiles the shaders in src. A compute kernel `name.comp` becomes
/// `name.spv`; the other stages keep their kind, as `name.vert.spv`.
fn main() {
    println!("cargo:rerun-if-changed=src");
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    for file in std::fs::read_dir("src").unwrap() {
        let path = file.unwrap().path();
        let kind = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        let name = path.file_stem().unwrap().to_str().unwrap();
        let spv = match kind {
            "comp" => format!("{name}.spv"),
            "vert" | "frag" => format!("{name}.{kind}.spv"),
            _ => continue,
        };
        println!("cargo:rerun-if-changed={}", path.display());
        assert!(
            std::process::Command::new("glslc")
                .arg(&path)
                .arg("-o")
                .arg(out.join(spv))
                .status()
                .expect("install glslc")
                .success()
        );
    }
}
