//! `cargo run -p core-android --features bindgen --bin uniffi-bindgen -- generate --library <lib.so> --language kotlin --out-dir <dir>`
fn main() {
    uniffi::uniffi_bindgen_main()
}
