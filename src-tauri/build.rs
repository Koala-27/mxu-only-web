fn main() {
    println!("cargo:rerun-if-changed=../dist");
    assert!(
        std::path::Path::new("../dist/index.html").is_file(),
        "Build the frontend with pnpm build before compiling MXU Web"
    );
}
