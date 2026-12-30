/// The web interface is built into the program from this folder. Making sure
/// it exists lets the server compile before the web interface has been built.
fn main() {
    println!("cargo::rerun-if-changed=web/dist");
    std::fs::create_dir_all("web/dist").expect("web/dist could not be created");
}
