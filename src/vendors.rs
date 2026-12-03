use crate::packages::{self, Item, Result, Source, Status};
use std::path::{Path, PathBuf};

pub fn supports_download(vendor: Vendor) -> bool {
    matches!(vendor.name, "OTT" | "SPAN")
}

struct Release {
    version: String,
    url: String,
}

fn hrefs(html: &str) -> impl Iterator<Item = &str> {
    html.split("href=").skip(1).filter_map(|field| {
        let quote = field.chars().next()?;
        if !matches!(quote, '\'' | '"') {
            return None;
        }
        field[1..].split(quote).next()
    })
}

fn compact_version(digits: &str) -> Option<String> {
    if digits.len() < 3 || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let (major, minor) = digits.split_at(1);
    // Vendors conventionally publish 3.24 for SPAN and 1.37 for OTT.
    Some(format!("{major}.{minor}"))
}

fn release_from_page(vendor: Vendor, html: &str, mac: bool) -> Option<Release> {
    if vendor.name == "SPAN" {
        let suffix = if mac {
            "_Mac_AU_AAX_VST_setup.dmg"
        } else {
            "_Win32_64_VST_VST3_AAX_setup.exe"
        };
        hrefs(html).find_map(|href| {
            let path = href.strip_prefix("https://www.voxengo.com").unwrap_or(href);
            let digits = path
                .strip_prefix("/files/VoxengoSPAN_")?
                .strip_suffix(suffix)?;
            Some(Release {
                version: compact_version(digits)?,
                url: format!("https://www.voxengo.com{path}"),
            })
        })
    } else {
        let extension = if mac { ".dmg" } else { ".exe" };
        html.split("</tr>").find_map(|row| {
            let (_, filename) = row.split_once("Install_Xfer_OTT_")?;
            let digits = filename.split_once(extension)?.0;
            let path = hrefs(row).find_map(|href| {
                let path = href.strip_prefix("https://xferrecords.com").unwrap_or(href);
                let id = path
                    .strip_prefix("/product_downloads/")?
                    .strip_suffix("/freeware")?;
                (!id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit())).then_some(path)
            })?;
            Some(Release {
                version: compact_version(digits)?,
                url: format!("https://xferrecords.com{path}"),
            })
        })
    }
}

fn release(vendor: Vendor) -> Result<Release> {
    let source = if vendor.name == "OTT" {
        "https://xferrecords.com/freeware/index.html"
    } else {
        vendor.url
    };
    let html = crate::packs::download(source, "4194304", "15", None)?;
    release_from_page(vendor, &html, cfg!(target_os = "macos")).ok_or_else(|| {
        format!(
            "Le téléchargement officiel de {} n’a pas pu être identifié.",
            vendor.name
        )
    })
}

fn installed_version(plugin: &Path) -> Option<String> {
    let contents = plugin.join("Contents");
    let raw = if cfg!(target_os = "macos") {
        let mut command = std::process::Command::new("/usr/libexec/PlistBuddy");
        command
            .args(["-c", "Print :CFBundleShortVersionString"])
            .arg(contents.join("Info.plist"));
        packages::output(command).ok()
    } else {
        let binary = if plugin.is_dir() {
            contents.join("x86_64-win").join(plugin.file_name()?)
        } else {
            plugin.to_path_buf()
        };
        packages::power(
            "$v = (Get-Item -LiteralPath $env:TMBS_BINARY).VersionInfo; $v.ProductVersion; $v.FileVersion",
            &[("TMBS_BINARY", binary.to_str()?)],
        ).ok()
    };
    raw.as_deref()
        .and_then(|value| {
            value.lines().find_map(|line| {
                let version = line.trim();
                crate::packs::numeric_version(version).map(|_| version.to_owned())
            })
        })
        .or_else(|| {
            let file = std::fs::read(contents.join("Resources/moduleinfo.json")).ok()?;
            let info: serde_json::Value = serde_json::from_slice(&file).ok()?;
            let version = info["Version"].as_str()?;
            crate::packs::numeric_version(version).map(|_| version.to_owned())
        })
}

pub fn download_installer(vendor: Vendor) -> Result<()> {
    let release = release(vendor)?;
    let stage = crate::packs::Stage::new()?;
    let suffix = if cfg!(target_os = "macos") {
        "dmg"
    } else {
        "exe"
    };
    let name = format!("{}-{}.{}", vendor.name, release.version, suffix);
    let partial = stage.0.join(&name);
    crate::packs::download(&release.url, "268435456", "180", Some(&partial))?;
    let folder = crate::packs::root()?.join("Installateurs");
    std::fs::create_dir_all(&folder).map_err(crate::packs::display)?;
    let file = folder.join(name);
    std::fs::rename(partial, &file).map_err(crate::packs::display)?;
    let path = file.to_str().ok_or("Chemin de l’installateur invalide.")?;
    if cfg!(target_os = "macos") {
        let mut quarantine = std::process::Command::new("/usr/bin/xattr");
        quarantine
            .args([
                "-w",
                "com.apple.quarantine",
                "0081;00000000;TMBS Installer;",
            ])
            .arg(&file);
        packages::output(quarantine)?;
        let mut open = std::process::Command::new("/usr/bin/open");
        open.arg(&file);
        packages::output(open)?;
    } else {
        packages::power(
            r#"
$file = $env:TMBS_INSTALLER
Set-Content -LiteralPath $file -Stream Zone.Identifier -Value "[ZoneTransfer]`r`nZoneId=3"
$p = Start-Process -FilePath $file -Wait -PassThru
if ($p.ExitCode -notin 0,3010,1641) { throw "Installateur : code $($p.ExitCode)." }
"#,
            &[("TMBS_INSTALLER", path)],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_only_platform_specific_official_assets() {
        let ott = *PLUGINS.iter().find(|vendor| vendor.name == "OTT").unwrap();
        let html = r#"<tr><td>Install_Xfer_OTT_137.dmg</td><a href="/product_downloads/24/freeware">Download</a></tr>
                     <tr><td>Install_Xfer_OTT_138.exe</td><a href="https://elsewhere.test/product_downloads/99/freeware">Other</a><a href="/product_downloads/25/freeware">Download</a></tr>"#;
        assert_eq!(release_from_page(ott, html, true).unwrap().version, "1.37");
        assert_eq!(
            release_from_page(ott, html, false).unwrap().url,
            "https://xferrecords.com/product_downloads/25/freeware"
        );
        let span = *PLUGINS.iter().find(|vendor| vendor.name == "SPAN").unwrap();
        let html =
            r#"<a href="/files/VoxengoSPAN_324_Win32_64_VST_VST3_AAX_setup.exe">Download</a>"#;
        assert_eq!(
            release_from_page(span, html, false).unwrap().version,
            "3.24"
        );
        assert!(release_from_page(span, html, true).is_none());
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Vendor {
    pub name: &'static str,
    pub url: &'static str,
    pub note: &'static str,
    pub binaries: &'static [&'static str],
    pub local_installer: bool,
}

const PLUGINS: &[Vendor] = &[
    Vendor {
        name: "DJM Filter",
        url: "https://xferrecords.com/freeware",
        note: "Vérifie le format et la compatibilité dans les téléchargements Xfer.",
        binaries: &["DJMFilter", "DJMFilter_x64"],
        local_installer: true,
    },
    Vendor {
        name: "Fresh Air",
        url: "https://slatedigital.com/fresh-air/",
        note: "Téléchargements et mises à jour chez Slate Digital.",
        binaries: &["Fresh Air"],
        local_installer: true,
    },
    Vendor {
        name: "GClip",
        url: "https://gvst.uk/Downloads",
        note: "Télécharge l’archive GVST pour ton système et suis les instructions de GVST.",
        binaries: &["GClip", "GClip64"],
        local_installer: false,
    },
    Vendor {
        name: "Heatwave",
        url: "https://slatedigital.com/heatwave/",
        note: "Téléchargements et mises à jour chez Slate Digital.",
        binaries: &["Heatwave"],
        local_installer: true,
    },
    Vendor {
        name: "Kickstart 2",
        url: "https://www.kickstart-plugin.com/",
        note: "La version complète se télécharge depuis ton compte Cableguys.",
        binaries: &["Kickstart 2", "Kickstart 2-64bit"],
        local_installer: true,
    },
    Vendor {
        name: "Kilohearts",
        url: "https://kilohearts.com/download",
        note: "Kilohearts Installer gère les plugins et leurs mises à jour.",
        binaries: &[],
        local_installer: true,
    },
    Vendor {
        name: "LABS",
        url: "https://support.spitfireaudio.com/en/articles/12034689-how-to-install-labs",
        note: "Installeur LABS historique de Spitfire Audio.",
        binaries: &["LABS", "LABS (64 Bit)"],
        local_installer: true,
    },
    Vendor {
        name: "OTT",
        url: "https://xferrecords.com/freeware",
        note: "Xfer signale un changement d’identifiant VST3 après les versions 1.33 et 1.34 qui peut affecter les anciens projets.",
        binaries: &["OTT", "OTT_x64"],
        local_installer: true,
    },
    Vendor {
        name: "Serum",
        url: "https://support.xferrecords.com/article/25-installing-serum",
        note: "Utilise ton compte Xfer ou Splice selon ta licence.",
        binaries: &["Serum", "Serum_x64"],
        local_installer: true,
    },
    Vendor {
        name: "Serum 2",
        url: "https://xferrecords.com/web-manual/serum-2/downloading-serum",
        note: "Télécharge l’installateur depuis ton compte Xfer, ou utilise Splice pour une licence Splice.",
        binaries: &["Serum 2", "Serum2"],
        local_installer: true,
    },
    Vendor {
        name: "Serum FX",
        url: "https://support.splice.com/en/articles/8652828-how-do-i-install-serum-fx",
        note: "Téléchargement depuis ton compte Xfer ou la page Plugins de Splice.",
        binaries: &["Serum FX", "SerumFX", "SerumFX_x64"],
        local_installer: true,
    },
    Vendor {
        name: "ShaperBox 3",
        url: "https://www.cableguys.com/shaperbox",
        note: "La version complète se télécharge depuis ton compte Cableguys.",
        binaries: &["ShaperBox 3", "ShaperBox 3-64bit"],
        local_installer: true,
    },
    Vendor {
        name: "SPAN",
        url: "https://www.voxengo.com/product/span/",
        note: "Téléchargements et mises à jour chez Voxengo.",
        binaries: &["SPAN", "Voxengo SPAN"],
        local_installer: true,
    },
    Vendor {
        name: "Splice Bridge",
        url: "https://support.splice.com/en/articles/8652856-how-do-i-install-splice-bridge",
        note: "Dans Splice Desktop, ouvre Apps & Plug-ins et installe Bridge.",
        binaries: &["Splice Bridge", "SpliceBridge"],
        local_installer: false,
    },
    Vendor {
        name: "STFU",
        url: "https://www.kvraudio.com/product/stfu-by-zeek/downloads",
        note: "Téléchargements de ZEEK sur la fiche KVR.",
        binaries: &["STFU"],
        local_installer: true,
    },
    Vendor {
        name: "Vital",
        url: "https://vital.audio/",
        note: "Connecte-toi à ton compte Vital pour les téléchargements.",
        binaries: &["Vital"],
        local_installer: true,
    },
    Vendor {
        name: "Youlean Loudness Meter 2 Free",
        url: "https://youlean.co/download-youlean-loudness-meter/",
        note: "Télécharge la version gratuite pour ton système sur le site Youlean.",
        binaries: &["Youlean Loudness Meter 2", "Youlean Loudness Meter 2 Free"],
        local_installer: true,
    },
];

pub fn items() -> impl Iterator<Item = Item> {
    PLUGINS.iter().map(|vendor| Item {
        name: vendor.name.into(),
        category: "VST",
        source: if cfg!(target_os = "macos") && vendor.name == "Youlean Loudness Meter 2 Free" {
            Source::Brew("youlean-loudness-meter".into())
        } else {
            Source::Vendor(*vendor)
        },
        status: Ok(Status::default()),
    })
}

pub fn status(vendor: Vendor) -> Status {
    let installed = (!vendor.binaries.is_empty())
        .then(|| {
            folders()
                .iter()
                .find_map(|folder| find_plugin(folder, vendor.binaries, 2))
        })
        .flatten()
        .map(|plugin| installed_version(&plugin).unwrap_or_else(|| "Version non vérifiée".into()));
    let available = supports_download(vendor)
        .then(|| release(vendor).ok().map(|release| release.version))
        .flatten();
    let update = installed
        .as_deref()
        .zip(available.as_deref())
        .is_some_and(|(installed, available)| packages::newer(available, installed));
    Status {
        installed,
        available,
        update,
    }
}

fn folders() -> Vec<PathBuf> {
    let mut folders = Vec::new();
    if cfg!(target_os = "macos") {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        for format in ["VST3", "VST", "Components"] {
            folders.push(Path::new("/Library/Audio/Plug-Ins").join(format));
            if let Some(home) = &home {
                folders.push(home.join("Library/Audio/Plug-Ins").join(format));
            }
        }
    } else {
        for (variable, directory) in [
            ("CommonProgramFiles", r"VST3"),
            ("LOCALAPPDATA", r"Programs\Common\VST3"),
            ("ProgramFiles", r"VstPlugins"),
            ("ProgramFiles", r"Steinberg\VstPlugins"),
        ] {
            if let Some(root) = std::env::var_os(variable) {
                folders.push(PathBuf::from(root).join(directory));
            }
        }
    }
    folders
}

fn find_plugin(folder: &Path, names: &[&str], depth: usize) -> Option<PathBuf> {
    std::fs::read_dir(folder).ok()?.flatten().find_map(|entry| {
        let path = entry.path();
        let kind = path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or_default();
        if ["vst3", "vst", "component", "dll"]
            .iter()
            .any(|ext| ext.eq_ignore_ascii_case(kind))
        {
            let matched = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .is_some_and(|stem| names.iter().any(|name| name.eq_ignore_ascii_case(stem)));
            return matched.then_some(path);
        }
        if depth > 0 && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            return find_plugin(&path, names, depth - 1);
        }
        None
    })
}

pub fn open_installer(vendor: Vendor) -> Result<()> {
    if !vendor.local_installer {
        return Err("Utilise les instructions de l’éditeur pour ce plugin.".into());
    }
    if cfg!(target_os = "macos") {
        let mut picker = std::process::Command::new("/usr/bin/osascript");
        picker.args(["-e", r#"on run argv
    activate
    try
        return POSIX path of (choose file with prompt ("Sélectionne l’installateur officiel de " & item 1 of argv))
    on error number -128
        return ""
    end try
end run"#, vendor.name]);
        let file = packages::output(picker)?;
        if file.is_empty() {
            return Ok(());
        }
        if !Path::new(&file)
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                ["pkg", "mpkg", "dmg"]
                    .iter()
                    .any(|allowed| allowed.eq_ignore_ascii_case(ext))
            })
        {
            return Err("Choisis un installateur .pkg, .mpkg ou .dmg.".into());
        }
        packages::open(&file).map_err(crate::packs::display)?;
    } else {
        packages::power(
            r#"
Add-Type -AssemblyName System.Windows.Forms
$picker = New-Object Windows.Forms.OpenFileDialog
$picker.Title = "Sélectionne l’installateur officiel de $env:TMBS_VENDOR"
$picker.Filter = 'Installateurs Windows (*.exe;*.msi)|*.exe;*.msi'
$picker.CheckFileExists = $true
$owner = New-Object Windows.Forms.Form
$owner.TopMost = $true
$owner.ShowInTaskbar = $false
$owner.Opacity = 0
$owner.StartPosition = 'CenterScreen'
try {
    $owner.Show()
    $owner.Activate()
    $picker.InitialDirectory = [Environment]::GetFolderPath('UserProfile') + '\Downloads'
    if ($picker.ShowDialog($owner) -ne 'OK') { return }
    $file = $picker.FileName
    if ([IO.Path]::GetExtension($file) -notin '.exe','.msi') { throw 'Choisis un installateur EXE ou MSI.' }
    $answer = [Windows.Forms.MessageBox]::Show($owner, "Ouvrir cet installateur ? $file", 'TMBS Installer', 'YesNo')
    if ($answer -ne 'Yes') { return }
    Start-Process -FilePath $file
} finally {
    $picker.Dispose()
    $owner.Dispose()
}
"#,
            &[("TMBS_VENDOR", vendor.name)],
        )?;
    }
    Ok(())
}
