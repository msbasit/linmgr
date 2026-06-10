fn main() {
    // Embed elevation manifest so Windows UAC prompts for admin rights
    // (needed for raw PhysicalDrive access)
    #[cfg(target_os = "windows")]
    {
        let mut res = winres::WindowsResource::new();
        res.set_manifest_file("main.manifest");
        if let Err(e) = res.compile() {
            eprintln!("winres failed (non-fatal): {e}");
        }
    }
    tauri_build::build();
}
