#![forbid(unsafe_code)]

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let rc = "../../assets/branding/numera-core.rc";
    println!("cargo:rerun-if-changed={rc}");
    println!("cargo:rerun-if-changed=../../assets/branding/numera-core.ico");
    if let Err(err) = embed_resource::compile(rc, embed_resource::NONE).manifest_required() {
        eprintln!("Could not embed the uninstaller icon: {err}");
        std::process::exit(1);
    }
}
