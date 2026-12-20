fn main() {
    // include_dir! alone does not notice a rebuilt UI.
    println!("cargo:rerun-if-changed=ui/dist");
}
