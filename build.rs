fn main() {
    #[cfg(windows)]
    {
        let mut res = winres::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        res.set("ProductName", "HL-MirrorDeck");
        res.set("FileDescription", "HL-MirrorDeck - Rust Scrcpy & ADB Controller");
        res.set("CompanyName", "Hansraj Labs");
        res.set("LegalCopyright", "GPL-3.0-only");
        if let Err(err) = res.compile() {
            println!("cargo:warning=Failed to compile Windows resource icon: {err}");
        }
    }
}
