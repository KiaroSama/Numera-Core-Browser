#![forbid(unsafe_code)]

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=../../assets/branding/numera-core.rc");
        println!("cargo:rerun-if-changed=../../assets/branding/numera-core.ico");
        let result =
            embed_resource::compile("../../assets/branding/numera-core.rc", embed_resource::NONE);
        if let embed_resource::CompilationResult::Failed(error) = result {
            eprintln!("Windows icon resource compilation failed: {error}");
            std::process::exit(1);
        }
    }
}
