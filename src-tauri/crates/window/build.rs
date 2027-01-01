//! `tonarius_test` for the test build (TONARIUS_FLAVOR=test, as the app's own build
//! script reads it): the driver a smoke run types through (src/drive.rs) is
//! compiled into it alone, never into a release.

fn main() {
    println!("cargo:rustc-check-cfg=cfg(tonarius_test)");
    println!("cargo:rerun-if-env-changed=TONARIUS_FLAVOR");
    if std::env::var("TONARIUS_FLAVOR").is_ok_and(|f| f.trim() == "test") {
        println!("cargo:rustc-cfg=tonarius_test");
    }
}
