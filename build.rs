fn main() {
    println!("cargo:rerun-if-changed=nativo");
    cc::Build::new().file("nativo/rb_whisper.c").include("nativo/include").compile("rb_whisper");
}
