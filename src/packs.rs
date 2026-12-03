use crate::packages::{self, Action, Item, Result, Source, Status};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Pack {
    pub id: String,
    pub name: String,
    pub version: String,
    pub url: Option<String>,
    pub sha256: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Catalog {
    source: Option<String>,
    packs: Vec<Pack>,
    plugins: Vec<Plugin>,
}

#[derive(Clone, Deserialize)]
struct Plugin {
    name: String,
    winget: Option<String>,
    brew: Option<String>,
}

pub fn root() -> Result<PathBuf> {
    let path = if cfg!(target_os = "macos") {
        PathBuf::from(std::env::var_os("HOME").ok_or("Dossier personnel introuvable.")?)
            .join("Library/Application Support")
    } else {
        PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA introuvable.")?)
    };
    let path = path.join("TMBS Installer");
    fs::create_dir_all(path.join("Sample Packs")).map_err(display)?;
    Ok(path)
}

pub fn display(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn stable(pack: &Pack) -> Result<PathBuf> {
    if !valid_id(&pack.id) {
        return Err("Identifiant de pack invalide.".into());
    }
    Ok(root()?.join("Sample Packs").join(&pack.id))
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 80
        && id.starts_with(|c: char| c.is_ascii_lowercase())
        && id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        && !matches!(
            id,
            "con"
                | "prn"
                | "aux"
                | "nul"
                | "com1"
                | "com2"
                | "com3"
                | "com4"
                | "com5"
                | "com6"
                | "com7"
                | "com8"
                | "com9"
                | "lpt1"
                | "lpt2"
                | "lpt3"
                | "lpt4"
                | "lpt5"
                | "lpt6"
                | "lpt7"
                | "lpt8"
                | "lpt9"
        )
}

pub fn download(url: &str, max: &str, seconds: &str, path: Option<&Path>) -> Result<String> {
    if !url.starts_with("https://") {
        return Err("Une URL HTTPS est nécessaire.".into());
    }
    let exe = if cfg!(target_os = "macos") {
        PathBuf::from("/usr/bin/curl")
    } else {
        PathBuf::from(std::env::var_os("SystemRoot").ok_or("SystemRoot introuvable.")?)
            .join(r"System32\curl.exe")
    };
    let mut command = Command::new(exe);
    command.args([
        "-q",
        "--fail",
        "--silent",
        "--show-error",
        "--location",
        "--max-redirs",
        "5",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--connect-timeout",
        "10",
        "--max-filesize",
        max,
        "--max-time",
        seconds,
    ]);
    if let Some(path) = path {
        command.arg("--output").arg(path);
    }
    command.arg("--").arg(url);
    packages::output(command)
}

// A directory owns the temporary files it contains.
pub struct Stage(pub PathBuf);

impl Stage {
    pub fn new() -> Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let parent = root()?.join("Temporary");
        fs::create_dir_all(&parent).map_err(display)?;
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(display)?
            .as_nanos();
        let name = format!(
            "{time}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let path = parent.join(name);
        fs::create_dir(&path).map_err(display)?;
        Ok(Self(path))
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn read_pack(path: &Path) -> Result<Pack> {
    let dir = fs::symlink_metadata(path).map_err(display)?;
    if !dir.file_type().is_dir() || reparse(&dir) {
        return Err("Le dossier de pack est invalide.".into());
    }
    let data = fs::read(path.join(".tmbs-pack.json")).map_err(display)?;
    let pack: Pack = serde_json::from_slice(&data).map_err(display)?;
    if path.file_name().and_then(|name| name.to_str()) != Some(pack.id.as_str()) {
        return Err("Le dossier ne correspond pas au pack.".into());
    }
    Ok(pack)
}

fn reparse(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    metadata.file_type().is_symlink()
}

pub fn initialize_catalog() -> Result<PathBuf> {
    let path = root()?.join("catalog.json");
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
    {
        Ok(mut file) => {
            use io::Write;
            file.write_all(b"{\n  \"source\": null,\n  \"packs\": [],\n  \"plugins\": []\n}\n")
                .map_err(display)?;
        }
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(display(error)),
    }
    Ok(path)
}

fn parse_catalog(data: &[u8]) -> Result<Catalog> {
    serde_json::from_slice(data.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(data)).map_err(display)
}

pub fn catalog() -> Result<(Vec<Item>, Option<String>)> {
    let mut all = BTreeMap::new();
    for entry in fs::read_dir(root()?.join("Sample Packs")).map_err(display)? {
        let entry = entry.map_err(display)?;
        if let Ok(pack) = read_pack(&entry.path()) {
            all.insert(pack.id.clone(), pack);
        }
    }
    let mut plugins = Vec::new();
    let mut notice = None;
    let config = (|| {
        let path = initialize_catalog()?;
        parse_catalog(&fs::read(path).map_err(display)?)
    })();
    match config {
        Ok(local) => {
            if let Some(source) = local.source {
                match download(&source, "1048576", "20", None)
                    .and_then(|data| parse_catalog(data.as_bytes()))
                {
                    Ok(remote) => {
                        for pack in remote.packs {
                            all.insert(pack.id.clone(), pack);
                        }
                        plugins.extend(remote.plugins);
                    }
                    Err(error) => notice = Some(format!("Catalogue distant : {error}")),
                }
            }
            for pack in local.packs {
                all.insert(pack.id.clone(), pack);
            }
            plugins.extend(local.plugins);
        }
        Err(error) => notice = Some(format!("Catalogue : {error}")),
    }
    let mut items: Vec<_> = all
        .into_values()
        .map(|pack| Item {
            name: pack.name.clone(),
            category: "Sample pack",
            source: Source::Pack(pack),
            status: Err("Vérification en cours".into()),
        })
        .collect();
    let mut seen = std::collections::BTreeSet::new();
    for plugin in plugins {
        let source = if cfg!(target_os = "macos") {
            plugin.brew.map(Source::Brew)
        } else {
            plugin.winget.map(Source::WinGet)
        };
        if let Some(source) = source {
            let id = match &source {
                Source::Brew(id) | Source::WinGet(id) => id,
                _ => unreachable!(),
            };
            if !id.starts_with(|c: char| c.is_ascii_alphanumeric())
                || !id.bytes().all(|c| {
                    c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'_' | b'@' | b'+')
                })
                || !seen.insert(id.to_ascii_lowercase())
            {
                continue;
            }
            items.push(Item {
                name: plugin.name,
                category: "VST",
                source,
                status: Err("Vérification en cours".into()),
            });
        }
    }
    Ok((items, notice))
}

pub fn numeric_version(version: &str) -> Option<Vec<u64>> {
    let mut parts = version
        .split('.')
        .map(str::parse)
        .collect::<std::result::Result<Vec<u64>, _>>()
        .ok()?;
    while parts.len() > 1 && parts.last() == Some(&0) {
        parts.pop();
    }
    Some(parts)
}

pub fn status(pack: &Pack) -> Result<Status> {
    let path = stable(pack)?;
    let installed = match fs::symlink_metadata(&path) {
        Ok(_) => Some(read_pack(&path)?.version),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(display(error)),
    };
    let available = if pack.url.is_some() {
        validate_remote(pack)?;
        Some(pack.version.clone())
    } else {
        None
    };
    let update = installed
        .as_deref()
        .zip(available.as_deref())
        .is_some_and(|(current, latest)| numeric_version(latest) > numeric_version(current));
    Ok(Status {
        installed,
        available,
        update,
    })
}

fn validate_remote(pack: &Pack) -> Result<()> {
    if !pack
        .url
        .as_deref()
        .is_some_and(|url| url.starts_with("https://"))
        || !pack
            .sha256
            .as_deref()
            .is_some_and(|hash| hash.len() == 64 && hash.bytes().all(|c| c.is_ascii_hexdigit()))
        || numeric_version(&pack.version).is_none()
    {
        return Err(
            "Le pack en ligne nécessite une URL HTTPS, un SHA-256 et une version numérique.".into(),
        );
    }
    Ok(())
}

pub fn execute(pack: &Pack, action: Action) -> Result<()> {
    let path = stable(pack)?;
    if action == Action::Remove {
        read_pack(&path)?;
        archive(&path, &pack.id)?;
        return Ok(());
    }
    validate_remote(pack)?;
    let state = status(pack)?;
    if (action == Action::Update && !state.update)
        || (action == Action::Install && state.installed.is_some())
    {
        return Err("L’état du pack a changé. Actualisez le catalogue.".into());
    }
    let stage = Stage::new()?;
    let zip = stage.0.join("download.zip");
    let url = pack.url.as_deref().ok_or("URL manquante.")?;
    download(url, "4294967296", "3600", Some(&zip))?;
    verify_hash(&zip, pack.sha256.as_deref().ok_or("SHA-256 manquant.")?)?;
    import(pack, &zip, action == Action::Update)
}

fn verify_hash(path: &Path, expected: &str) -> Result<()> {
    let output = if cfg!(target_os = "macos") {
        let mut command = Command::new("/usr/bin/shasum");
        command.args(["-a", "256"]).arg(path);
        packages::output(command)?
    } else {
        packages::power(
            "(Get-FileHash -LiteralPath $env:TMBS_ZIP -Algorithm SHA256).Hash",
            &[("TMBS_ZIP", path.to_str().ok_or("Chemin invalide.")?)],
        )?
    };
    if !output
        .split_whitespace()
        .next()
        .is_some_and(|hash| hash.eq_ignore_ascii_case(expected))
    {
        return Err("La somme SHA-256 du ZIP ne correspond pas au catalogue.".into());
    }
    Ok(())
}

fn archive(path: &Path, id: &str) -> Result<PathBuf> {
    let retired = root()?.join("Packs archivés");
    fs::create_dir_all(&retired).map_err(display)?;
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(display)?
        .as_nanos();
    let backup = retired.join(format!("{id}-{time}"));
    fs::rename(path, &backup).map_err(display)?;
    Ok(backup)
}

fn validate_tree(directory: &Path, bytes: &mut u64, files: &mut usize) -> Result<()> {
    for entry in fs::read_dir(directory).map_err(display)? {
        let entry = entry.map_err(display)?;
        let metadata = fs::symlink_metadata(entry.path()).map_err(display)?;
        if reparse(&metadata) {
            return Err("Le ZIP contient un lien ou une jonction.".into());
        }
        if metadata.is_dir() {
            validate_tree(&entry.path(), bytes, files)?;
            continue;
        }
        let path = entry.path();
        let ext = path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if !metadata.is_file()
            || !matches!(
                ext.as_str(),
                "wav"
                    | "aif"
                    | "aiff"
                    | "flac"
                    | "mp3"
                    | "ogg"
                    | "m4a"
                    | "rex"
                    | "rx2"
                    | "mid"
                    | "midi"
                    | "sfz"
                    | "txt"
                    | "md"
                    | "pdf"
                    | "png"
                    | "jpg"
                    | "jpeg"
                    | "nfo"
                    | "ds_store"
            ) && entry.file_name() != ".DS_Store"
        {
            return Err(format!(
                "Format de sample pack non pris en charge : {}",
                path.display()
            ));
        }
        if !matches!(
            ext.as_str(),
            "txt" | "md" | "pdf" | "png" | "jpg" | "jpeg" | "nfo" | "ds_store"
        ) && entry.file_name() != ".DS_Store"
        {
            *files += 1;
        }
        *bytes = bytes.saturating_add(metadata.len());
        if *bytes > 16 * 1024 * 1024 * 1024 {
            return Err("Le contenu décompressé dépasse 16 Gio.".into());
        }
    }
    Ok(())
}

pub fn import(pack: &Pack, zip: &Path, replace: bool) -> Result<()> {
    let mut signature = [0; 4];
    fs::File::open(zip)
        .and_then(|mut file| file.read_exact(&mut signature))
        .map_err(display)?;
    if &signature != b"PK\x03\x04" {
        return Err("Le fichier doit être une archive ZIP non vide.".into());
    }
    let path = stable(pack)?;
    let stage = Stage::new()?;
    let extracted = stage.0.join("content");
    fs::create_dir(&extracted).map_err(display)?;
    let tar = if cfg!(target_os = "macos") {
        PathBuf::from("/usr/bin/tar")
    } else {
        PathBuf::from(std::env::var_os("SystemRoot").ok_or("SystemRoot introuvable.")?)
            .join(r"System32\tar.exe")
    };
    let mut list = Command::new(&tar);
    list.args(["-t", "-f"]).arg(zip);
    let entries = packages::output(list)?;
    if entries.lines().any(|entry| {
        entry.starts_with('/')
            || entry.contains(['\\', ':'])
            || entry.split('/').any(|part| part == "..")
    }) {
        return Err("Le ZIP contient un chemin qui sort du dossier du pack.".into());
    }
    let mut extract = Command::new(tar);
    extract
        .args(["-x", "--no-same-owner", "--no-same-permissions", "-f"])
        .arg(zip)
        .arg("-C")
        .arg(&extracted);
    packages::output(extract)?;
    let mut bytes = 0;
    let mut files = 0;
    validate_tree(&extracted, &mut bytes, &mut files)?;
    if files == 0 {
        return Err("Le ZIP ne contient aucun sample ou fichier MIDI compatible.".into());
    }
    let data = serde_json::to_vec(pack).map_err(display)?;
    fs::write(extracted.join(".tmbs-pack.json"), data).map_err(display)?;
    let previous = match fs::symlink_metadata(&path) {
        Ok(_) if replace => {
            read_pack(&path)?;
            Some(archive(&path, &pack.id)?)
        }
        Ok(_) => return Err("Ce pack existe déjà.".into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound && !replace => None,
        Err(error) => return Err(display(error)),
    };
    if let Err(error) = fs::rename(extracted, &path) {
        if let Some(previous) = previous {
            fs::rename(&previous, &path).map_err(|restore| {
                format!(
                    "{error} — copie précédente : {} ({restore})",
                    previous.display()
                )
            })?;
        }
        return Err(display(error));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_ids_and_version_order() {
        assert!(!valid_id("../outside"));
        assert!(!valid_id("con"));
        assert!(valid_id("drum-pack"));
        assert!(numeric_version("1.11") > numeric_version("1.2.9"));
        assert_eq!(numeric_version("2"), numeric_version("2.0.0"));
    }
}
