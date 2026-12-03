use crate::packages::{self, Item, Result, Source, Status};
use std::path::{Path, PathBuf};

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
        note: "Installeurs Windows et Mac sur la page freeware de Xfer.",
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
        source: Source::Vendor(*vendor),
        status: Ok(Status::default()),
    })
}

pub fn status(vendor: Vendor) -> Status {
    let found = !vendor.binaries.is_empty()
        && folders()
            .iter()
            .any(|folder| contains_plugin(folder, vendor.binaries, 2));
    Status {
        installed: found.then(|| "Version non vérifiée".into()),
        ..Status::default()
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

fn contains_plugin(folder: &Path, names: &[&str], depth: usize) -> bool {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let path = entry.path();
        let kind = path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or_default();
        if ["vst3", "vst", "component", "dll"]
            .iter()
            .any(|ext| ext.eq_ignore_ascii_case(kind))
        {
            return path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .is_some_and(|stem| names.iter().any(|name| name.eq_ignore_ascii_case(stem)));
        }
        depth > 0
            && entry.file_type().is_ok_and(|kind| kind.is_dir())
            && contains_plugin(&path, names, depth - 1)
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
