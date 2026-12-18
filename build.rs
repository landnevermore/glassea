fn main() {
    #[cfg(windows)]
    {
        let mut res = winres::WindowsResource::new();
        res.set_icon("assets/glassea.ico");
        res.compile().expect("Icon-Ressource kompilieren");
    }
}
