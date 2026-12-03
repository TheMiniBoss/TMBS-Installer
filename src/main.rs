#![windows_subsystem = "windows"]

mod packages;
mod packs;
mod server;
mod vendors;

fn main() {
    if let Err(error) = server::run() {
        eprintln!("{error}");
        if cfg!(target_os = "windows") {
            let _ = packages::power(
                "Add-Type -AssemblyName System.Windows.Forms; [void][Windows.Forms.MessageBox]::Show($env:TMBS_ERROR, 'TMBS Installer')",
                &[("TMBS_ERROR", &error)],
            );
        }
    }
}
