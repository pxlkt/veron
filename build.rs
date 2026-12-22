/// Compiles the shaders in src and the libavcodec C shim for lobbies. A compute
/// kernel `name.comp` becomes `name.spv`; the other stages keep their kind, as
/// `name.vert.spv`.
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
    compile_codec(&out);
}

fn compile_codec(out: &std::path::Path) {
    let src = "src/lobby/codec.c";
    println!("cargo:rerun-if-changed={src}");
    let pkg = |flags: &[&str]| {
        let output = std::process::Command::new("pkg-config")
            .args(flags)
            .args(["libavcodec", "libavfilter", "libavutil", "libswscale"])
            .output()
            .expect("install pkg-config and ffmpeg");
        assert!(output.status.success(), "pkg-config {flags:?} failed");
        String::from_utf8(output.stdout).unwrap()
    };
    let cflags = pkg(&["--cflags"]);
    // packaging/portable.sh links its own FFmpeg in, with what that needs.
    println!("cargo:rerun-if-env-changed=VERON_STATIC_FFMPEG");
    let own = std::env::var_os("VERON_STATIC_FFMPEG").is_some();
    let libs = pkg(if own {
        &["--libs", "--static"]
    } else {
        &["--libs"]
    });
    let obj = out.join("codec.o");
    let lib = out.join("libveron_codec.a");
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    assert!(
        std::process::Command::new(cc)
            .args(["-O2", "-fPIC", "-Wall", "-Wextra", "-c", src])
            .arg("-o")
            .arg(&obj)
            .args(cflags.split_whitespace())
            .status()
            .expect("install a C compiler")
            .success()
    );
    assert!(
        std::process::Command::new("ar")
            .arg("rcs")
            .arg(&lib)
            .arg(&obj)
            .status()
            .expect("install ar")
            .success()
    );
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=veron_codec");
    for token in libs.split_whitespace() {
        if let Some(name) = token.strip_prefix("-l") {
            println!("cargo:rustc-link-lib={name}");
        } else if let Some(dir) = token.strip_prefix("-L") {
            println!("cargo:rustc-link-search=native={dir}");
        }
    }
}
