fn main() {
    // DirectDrawCreate without the stdcall decoration (_..@12), as the game imports it.
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    println!("cargo:rustc-cdylib-link-arg=/DEF:{dir}\\ddraw.def");
    println!("cargo:rerun-if-changed=ddraw.def");
}
