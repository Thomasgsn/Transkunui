fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=packaging/transkun.ico");
        winresource::WindowsResource::new()
            .set_icon("packaging/transkun.ico")
            .set("ProductName", "Transkun UI")
            .set("FileDescription", "Transkun UI - Piano to MIDI")
            .compile()
            .expect("Windows resource compiler");
    }
    println!("cargo:rerun-if-env-changed=LIBTORCH");
    if let Some(root) = std::env::var_os("LIBTORCH") {
        let cuda = std::path::Path::new(&root).join("lib/torch_cuda.dll");
        if cuda.exists() {
            // Keep the CUDA backend registered even when all calls go through torch_cpu.
            println!("cargo:rustc-link-arg=/INCLUDE:?warp_size@cuda@at@@YAHXZ");
        }
    }
}
