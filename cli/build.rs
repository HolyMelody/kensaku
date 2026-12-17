// The CLI binaries link `kensaku`, whose `tauri-plugin-dialog` dependency enables
// `rfd/common-controls-v6`; the resulting imports (`TaskDialogIndirect`) exist
// only in Common Controls v6. `embed_resource::compile_for_everything` in the
// library crate covers that crate's own binaries and tests, but a resource is
// not carried across a crate boundary, so the CLI executables were left without
// a manifest and died with STATUS_ENTRYPOINT_NOT_FOUND (0xC0000139) before
// `main`. Embed the same manifest here.
fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let rc = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("src-tauri")
        .join("app.manifest.rc");
    println!("cargo:rerun-if-changed={}", rc.display());
    embed_resource::compile_for_everything(&rc, embed_resource::NONE)
        .manifest_required()
        .expect("embed the application manifest");
}