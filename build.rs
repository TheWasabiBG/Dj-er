fn main() {
    println!("cargo::rerun-if-changed=assets/icon.ico");
    winresource::WindowsResource::new()
        .set_icon("assets/icon.ico")
        .set("ProductName", "Djer")
        .set("FileDescription", "Djer")
        .compile()
        .expect("could not embed the icon");
}
