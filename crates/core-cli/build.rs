#![forbid(unsafe_code)]

fn main() {
    println!("cargo:rerun-if-changed=../../assets/branding/numera-core.rc");
    println!("cargo:rerun-if-changed=../../assets/branding/numera-core.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let result =
            embed_resource::compile("../../assets/branding/numera-core.rc", embed_resource::NONE);
        if let embed_resource::CompilationResult::Failed(err) = result {
            println!("cargo:warning=Windows icon resource compilation failed: {err}");
            std::process::exit(1);
        }
    }
}
