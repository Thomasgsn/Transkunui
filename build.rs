fn main() {
    println!("cargo:rerun-if-env-changed=LIBTORCH");
    if let Some(root) = std::env::var_os("LIBTORCH") {
        let cuda = std::path::Path::new(&root).join("lib/torch_cuda.dll");
        if cuda.exists() {
            // Keep the CUDA backend registered even when all calls go through torch_cpu.
            println!("cargo:rustc-link-arg=/INCLUDE:?warp_size@cuda@at@@YAHXZ");
        }
    }
}
