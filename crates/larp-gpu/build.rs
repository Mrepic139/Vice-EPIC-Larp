//! Compiles D3D12 Memory Allocator and the layer's two C functions over it (`d3d12ma/`), for
//! `src/texheap.rs`. Only a Windows target has D3D12.
//!
//! And `LARP_SHADER_CACHE_SOURCE`: the digest of `src/shader_cache.rs`'s code without comments,
//! doc comments and tests (`../larp-shader/src_hash.rs`), the part of the shader cache's key that
//! stands for the entries' encoding.

#[path = "../larp-shader/src_hash.rs"]
#[expect(dead_code, reason = "this build keys one file (digest_one); digest_all is larp-shader's")]
mod src_hash;

fn main() {
    println!("cargo:rerun-if-changed=src/shader_cache.rs");
    println!("cargo:rerun-if-changed=../larp-shader/src_hash.rs");
    let cache = std::fs::read_to_string("src/shader_cache.rs").expect("src/shader_cache.rs read");
    let digest: String = src_hash::digest_one(&cache).iter().map(|b| format!("{b:02x}")).collect();
    println!("cargo:rustc-env=LARP_SHADER_CACHE_SOURCE={digest}");
    println!("cargo:rerun-if-changed=d3d12ma");
    // The directory line covers files added or removed; these name the files
    // compiled below and the header both of them include, so an edit of one
    // reruns the build even where a directory timestamp would not.
    println!("cargo:rerun-if-changed=d3d12ma/D3D12MemAlloc.cpp");
    println!("cargo:rerun-if-changed=d3d12ma/D3D12MemAlloc.h");
    println!("cargo:rerun-if-changed=d3d12ma/shim.cpp");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    cc::Build::new()
        .cpp(true)
        .std("c++17")
        .include("d3d12ma")
        .file("d3d12ma/D3D12MemAlloc.cpp")
        .file("d3d12ma/shim.cpp")
        .warnings(false)
        .compile("larp_d3d12ma");
}
