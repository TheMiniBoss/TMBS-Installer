use serde::Deserialize;
use std::{io, path::Path, process::Command};

fn brew_path() -> Result<&'static str> {
    ["/opt/homebrew/bin/brew", "/usr/local/bin/brew"]
        .into_iter()
        .find(|path| Path::new(path).is_file())
        .ok_or_else(|| {
            "Homebrew est nécessaire sur macOS. Installez-le depuis https://brew.sh/.".into()
        })
}

fn brew_info(id: &str) -> Result<(Option<String>, String)> {
    let mut command = Command::new(brew_path()?);
    command
        .args(["info", "--cask", "--json=v2", id])
        .env("HOMEBREW_NO_ANALYTICS", "1");
    let raw = output(command)?;
    let value: serde_json::Value = serde_json::from_str(&raw).map_err(|error| error.to_string())?;
    let cask = value["casks"]
        .as_array()
        .and_then(|casks| casks.first())
        .ok_or("Cask Homebrew introuvable.")?;
    let available = cask["version"]
        .as_str()
        .ok_or("Version Homebrew introuvable.")?;
    Ok((
        cask["installed"].as_str().map(str::to_owned),
        available.to_owned(),
    ))
}

fn mac_installed(id: &str) -> Option<String> {
    let paths = match id {
        "fl-studio" => [
            "/Applications/FL Studio.app",
            "/Applications/FL Studio 2025.app",
        ],
        "splice" => ["/Applications/Splice.app", "/Applications/Splice.app"],
        "surge-xt" => [
            "/Library/Audio/Plug-Ins/VST3/Surge XT.vst3",
            "/Library/Audio/Plug-Ins/Components/Surge XT.component",
        ],
        _ => return None,
    };
    paths.into_iter().find_map(|path| {
        let path = Path::new(path).join("Contents/Info.plist");
        if !path.is_file() {
            return None;
        }
        let mut command = Command::new("/usr/libexec/PlistBuddy");
        command
            .args(["-c", "Print :CFBundleShortVersionString"])
            .arg(&path);
        output(command).ok().filter(|value| !value.is_empty())
    })
}

fn brew_status(id: &str) -> Result<Status> {
    let (managed, available) = brew_info(id)?;
    let installed = mac_installed(id)
        .filter(|actual| {
            managed
                .as_deref()
                .is_none_or(|recorded| newer(actual, recorded))
        })
        .or(managed);
    let update = installed
        .as_deref()
        .is_some_and(|version| newer(&available, version));
    Ok(Status {
        installed,
        available: Some(available),
        update,
    })
}

fn newer(latest: &str, installed: &str) -> bool {
    let a = crate::packs::numeric_version(latest.split(',').next().unwrap_or(latest));
    let b = crate::packs::numeric_version(installed.split(',').next().unwrap_or(installed));
    matches!((a, b), (Some(a), Some(b)) if a > b)
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\"'\"'"))
}

fn brew_execute(id: &str, action: Action) -> Result<()> {
    let brew = brew_path()?;
    let (managed, _) = brew_info(id)?;
    let command = match (action, managed.is_some()) {
        (Action::Remove, false) => return Err(
            "Cette installation a été effectuée hors Homebrew. Utilisez la procédure de désinstallation de l’éditeur.".into()
        ),
        (Action::Remove, true) => "uninstall --cask",
        (Action::Update, true) => "upgrade --cask --greedy",
        (Action::Install | Action::Update, false) if id == "splice" && mac_installed(id).is_some() =>
            "install --cask --force",
        (Action::Install | Action::Update, false) => "install --cask",
        (Action::Install, true) => return Err("Ce paquet est déjà installé.".into()),
    };
    let stage = crate::packs::Stage::new()?;
    let script_path = stage.0.join("operation.sh");
    let result_path = stage.0.join("exit-code");
    let result_file = result_path.to_str().ok_or("Chemin macOS invalide.")?;
    let marker = shell_quote(result_file);
    let staged_marker = shell_quote(&format!("{result_file}.tmp"));
    let script = format!(
        "export HOMEBREW_NO_ANALYTICS=1\n{} {command} {}\ncode=$?\nprintf '%s\\n' \"$code\" > {staged_marker}\n/bin/mv -f {staged_marker} {marker}\nexit \"$code\"\n",
        shell_quote(brew),
        shell_quote(id)
    );
    std::fs::write(&script_path, script).map_err(crate::packs::display)?;
    let invocation = format!(
        "/bin/sh {}",
        shell_quote(script_path.to_str().ok_or("Chemin macOS invalide.")?)
    );
    let mut terminal = Command::new("/usr/bin/osascript");
    terminal.args([
        "-e",
        "on run argv",
        "-e",
        "tell application \"Terminal\"",
        "-e",
        "activate",
        "-e",
        "do script (item 1 of argv)",
        "-e",
        "end tell",
        "-e",
        "end run",
        &invocation,
    ]);
    output(terminal)?;
    for _ in 0..3600 {
        match std::fs::read_to_string(&result_path) {
            Ok(code) if code.trim() == "0" => return Ok(()),
            Ok(code) => {
                return Err(format!(
                    "Homebrew a renvoyé le code {}. Les détails sont dans Terminal.",
                    code.trim()
                ));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.to_string()),
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    Err("Terminal n’a pas signalé la fin de l’opération dans le délai prévu.".into())
}

pub type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Debug)]
pub enum Source {
    FlStudio,
    WinGet(String),
    Brew(String),
    Vendor(crate::vendors::Vendor),
    Pack(crate::packs::Pack),
}

#[derive(Clone, Debug)]
pub struct Item {
    pub name: String,
    pub category: &'static str,
    pub source: Source,
    pub status: Result<Status>,
}

#[derive(Clone, Debug, Default, Deserialize, serde::Serialize)]
pub struct Status {
    pub installed: Option<String>,
    pub available: Option<String>,
    pub update: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Install,
    Update,
    Remove,
}

impl Action {
    pub fn label(self) -> &'static str {
        match self {
            Self::Install => "Installer",
            Self::Update => "Mettre à jour",
            Self::Remove => "Désinstaller",
        }
    }
}

pub fn builtins() -> Vec<Item> {
    let packages = if cfg!(target_os = "macos") {
        [
            ("FL Studio", "DAW", Source::Brew("fl-studio".into())),
            ("Splice", "Application", Source::Brew("splice".into())),
            ("Surge XT", "VST", Source::Brew("surge-xt".into())),
        ]
    } else {
        [
            ("FL Studio", "DAW", Source::FlStudio),
            (
                "Splice",
                "Application",
                Source::WinGet("Splice.DesktopApp".into()),
            ),
            (
                "Surge XT",
                "VST",
                Source::WinGet("SurgeSynth.SurgeXT".into()),
            ),
        ]
    };
    packages
        .into_iter()
        .map(|(name, category, source)| Item {
            name: name.into(),
            category,
            source,
            status: Err("Vérification en cours".into()),
        })
        .chain(crate::vendors::items())
        .collect()
}

pub fn power(script: &str, values: &[(&str, &str)]) -> Result<String> {
    let path = std::env::var_os("SystemRoot").ok_or("SystemRoot introuvable.")?;
    let exe = Path::new(&path).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let script = format!(
        "$ErrorActionPreference='Stop'; $ProgressPreference='SilentlyContinue'; \
         [Console]::OutputEncoding=[Text.UTF8Encoding]::new($false); \
         $OutputEncoding=[Console]::OutputEncoding; \
         try {{ {script} }} catch {{ [Console]::Error.WriteLine($_.Exception.Message); exit 1 }}"
    );
    let mut command = Command::new(exe);
    command.args(["-NoProfile", "-NonInteractive", "-Command", &script]);
    for &(key, value) in values {
        command.env(key, value);
    }
    output(command)
}

pub fn output(mut command: Command) -> Result<String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let result = command.output().map_err(|error| error.to_string())?;
    let stdout = String::from_utf8_lossy(&result.stdout);
    if result.status.success() {
        return Ok(stdout.trim_start_matches('\u{feff}').trim().to_owned());
    }
    let stderr = String::from_utf8_lossy(&result.stderr);
    Err(format!(
        "{} — {}",
        result.status,
        if stderr.trim().is_empty() {
            stdout.trim()
        } else {
            stderr.trim()
        }
    ))
}

fn winget(operation: &str, args: &[&str]) -> Result<String> {
    let path = std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA introuvable.")?;
    let exe = Path::new(&path).join(r"Microsoft\WindowsApps\winget.exe");
    let mut command = Command::new(exe);
    command.args([
        operation,
        "--source",
        "winget",
        "--accept-source-agreements",
        "--disable-interactivity",
    ]);
    command.args(args);
    output(command).map_err(|error| format!("WinGet — {error}"))
}

fn winget_status(id: &str) -> Result<Status> {
    // Exact IDs plus a fixed source avoid matching similarly named products.
    let listing = match winget("list", &["--id", id, "--exact"]) {
        Ok(listing) => listing,
        Err(error)
            if error.to_ascii_lowercase().contains("0x8a150014")
                || error.contains("-1978335212") =>
        {
            winget("show", &["--id", id, "--exact"])?;
            return Ok(Status::default());
        }
        Err(error) => return Err(error),
    };
    parse_winget(&listing, id)
}

fn parse_winget(listing: &str, id: &str) -> Result<Status> {
    let mut installed = None;
    let mut available = None;
    for line in listing.lines() {
        let words: Vec<_> = line.split_whitespace().collect();
        let Some(index) = words.iter().position(|word| word.eq_ignore_ascii_case(id)) else {
            continue;
        };
        let fields = &words[index + 1..];
        if installed.is_some() {
            return Err("Plusieurs installations correspondent à ce paquet.".into());
        }
        installed = fields.first().map(|value| value.to_string());
        available = fields
            .get(1)
            .filter(|value| !value.eq_ignore_ascii_case("winget"))
            .map(|value| value.to_string());
    }
    if installed.is_none() {
        return Err("La sortie de WinGet ne contient pas la version attendue.".into());
    }
    Ok(Status {
        installed,
        update: available.is_some(),
        available,
    })
}

pub fn status(item: &Source) -> Result<Status> {
    match item {
        Source::FlStudio => {
            let raw = power(include_str!("flstudio.ps1"), &[("TMBS_ACTION", "status")])?;
            serde_json::from_str(&raw).map_err(|error| error.to_string())
        }
        Source::WinGet(id) => winget_status(id),
        Source::Brew(id) => brew_status(id),
        Source::Vendor(vendor) => Ok(crate::vendors::status(*vendor)),
        Source::Pack(pack) => crate::packs::status(pack),
    }
}

pub fn execute(item: &Source, action: Action) -> Result<()> {
    match item {
        Source::FlStudio => {
            let action = if action == Action::Remove {
                "remove"
            } else {
                "install"
            };
            power(include_str!("flstudio.ps1"), &[("TMBS_ACTION", action)])?;
        }
        Source::WinGet(id) => {
            let mut args = vec!["--id", id, "--exact"];
            let command = match action {
                Action::Install => {
                    args.extend(["--accept-package-agreements", "--no-upgrade"]);
                    "install"
                }
                Action::Update => {
                    args.push("--accept-package-agreements");
                    "upgrade"
                }
                Action::Remove => "uninstall",
            };
            winget(command, &args)?;
        }
        Source::Brew(id) => brew_execute(id, action)?,
        Source::Vendor(vendor) if action == Action::Install => {
            crate::vendors::open_installer(*vendor)?
        }
        Source::Vendor(_) => {
            return Err("Utilise l’outil de l’éditeur pour cette opération.".into());
        }
        Source::Pack(pack) => crate::packs::execute(pack, action)?,
    }
    Ok(())
}

pub fn open(target: &str) -> io::Result<()> {
    if cfg!(target_os = "macos") {
        Command::new("/usr/bin/open").arg(target).spawn()?;
        return Ok(());
    }
    let system = std::env::var_os("SystemRoot").ok_or(io::ErrorKind::NotFound)?;
    Command::new(Path::new(&system).join("explorer.exe"))
        .arg(target)
        .spawn()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn winget_reads_versions_independently_of_headers() {
        let statuses =
            "Nom ID Version Disponible Source\nSplice Desktop Splice.DesktopApp 5.4 5.5 winget";
        let status = parse_winget(statuses, "Splice.DesktopApp").unwrap();
        assert_eq!(status.installed.as_deref(), Some("5.4"));
        assert_eq!(status.available.as_deref(), Some("5.5"));
        assert!(status.update);
        let current = parse_winget(
            "Surge XT SurgeSynth.SurgeXT 1.3.4 winget",
            "SurgeSynth.SurgeXT",
        )
        .unwrap();
        assert!(!current.update);
        assert!(parse_winget("Données incomplètes", "Splice.DesktopApp").is_err());
    }
}
