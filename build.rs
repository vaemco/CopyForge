fn main() {
    println!("cargo:rerun-if-changed=assets/app.ico");
    #[cfg(target_os = "windows")]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon_with_id("assets/app.ico", "1");
        res.set("ProductName", "CopyForge");
        res.set(
            "FileDescription",
            "CopyForge - Visual File Copy Runner and PowerShell Script Generator for Windows",
        );
        res.set("LegalCopyright", "MIT License");
        res.compile()
            .expect("Failed to compile Windows icon resource");
    }
}
