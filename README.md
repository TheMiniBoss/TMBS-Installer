# TMBS Installer

Gestionnaire de logiciels de production musicale pour Windows et macOS, écrit en Rust. L’application ouvre son interface dans le navigateur via une session locale. Cliquez sur **Quitter** pour arrêter la session.

## Télécharger et lancer

Les builds de chaque version sont disponibles dans [Releases](https://github.com/TheMiniBoss/TMBS-Installer/releases). Les builds de développement sont dans [Actions](https://github.com/TheMiniBoss/TMBS-Installer/actions), dans les artefacts du dernier build réussi.

| Système | Fichier | Prérequis |
| --- | --- | --- |
| Windows x64 | `TMBS-Installer-Windows-x64.zip` | Windows 10 ou 11 et WinGet via [App Installer](https://learn.microsoft.com/windows/package-manager/winget/) |
| Mac Apple Silicon | `TMBS-Installer-macOS-Apple-Silicon.zip` | macOS 12 ou ultérieur et [Homebrew](https://brew.sh/) pour gérer les applications et VST |
| Mac Intel | `TMBS-Installer-macOS-Intel.zip` | macOS 12 ou ultérieur et [Homebrew](https://brew.sh/) pour gérer les applications et VST |

Décompressez l’archive, puis ouvrez `TMBS Installer.exe` ou `TMBS Installer.app`. Les builds de cette version sont distribués sans signature éditeur Windows ni notarisation Apple. Sur macOS, Homebrew peut ouvrir Terminal pour afficher sa progression et demander le mot de passe administrateur de macOS. Selon la configuration, macOS demandera d’autoriser l’application à ouvrir Terminal.

## Catalogue

| Élément | Windows | macOS |
| --- | --- | --- |
| FL Studio | Installateur officiel signé Image-Line et désinstallateur enregistré dans Windows | Homebrew, cask `fl-studio` |
| Splice | WinGet, `Splice.DesktopApp` | Homebrew, cask `splice` |
| Surge XT | WinGet, `SurgeSynth.SurgeXT` | Homebrew, cask `surge-xt` |
| Autres plugins | Identifiant WinGet dans le catalogue | Identifiant Homebrew Cask dans le catalogue |

Le catalogue affiche les versions installées et signale les mises à jour disponibles au démarrage, à la demande et toutes les 30 minutes pendant que l’onglet est visible. Les versions proposées pour les paquets suivent les sources de WinGet ou de Homebrew. Les licences et connexions sont gérées dans les outils des éditeurs. Pour désinstaller depuis TMBS un logiciel sur macOS, il doit être géré par Homebrew.

Après installation d’un VST, ouvrez **Options → Manage plugins → Find installed plugins** dans FL Studio pour lancer la détection.

## Sample packs

Cliquez sur **Importer un ZIP** pour ajouter un pack local. **Remplacer le ZIP** installe une nouvelle révision au même emplacement. La désinstallation et le remplacement déplacent la version précédente dans **Packs archivés**, accessible via **Dossier du catalogue**. Le bouton **Dossier des samples** ouvre le dossier à ajouter aux dossiers de recherche de FL Studio. Les packs acceptent les formats audio et MIDI courants, ainsi que des fichiers d’accompagnement comme les PDF et les images.

Pour ajouter des VST ou des packs versionnés, cliquez sur **Dossier du catalogue**, puis modifiez `catalog.json`. Le catalogue distant est optionnel. Les URL et le hash du pack ci-dessous sont des exemples à remplacer par vos propres valeurs.

```json
{
  "source": null,
  "plugins": [
    { "name": "Mon plugin", "winget": "Editeur.Plugin", "brew": "mon-plugin" }
  ],
  "packs": [
    {
      "id": "mes-drums",
      "name": "Mes drums",
      "version": "1.0.0",
      "url": "https://example.com/mes-drums-1.0.0.zip",
      "sha256": "<64 caractères hexadécimaux>"
    }
  ]
}
```

Pour suivre des packs publiés, définissez `source` sur l’URL HTTPS de votre catalogue JSON, au même format. Lors d’une publication, conservez l’`id` du pack et augmentez sa version. Le bouton **Mettre à jour** apparaît lorsque la version du catalogue dépasse la version installée. Les entrées locales ont priorité sur les entrées distantes portant le même identifiant. Le SHA-256 est vérifié avant l’extraction. Ajoutez uniquement des catalogues et des packs de sources que vous utilisez et auxquelles vous faites confiance.

## Développement

Rust 1.89 ou plus récent. Le projet est conçu pour Windows et macOS.

```sh
cargo test --locked
cargo run --locked
cargo build --release --locked
```


## Plugins distribués par leurs éditeurs

La liste VST inclut DJM Filter, Fresh Air, GClip, Heatwave, Kickstart 2, Kilohearts, LABS, OTT, Serum, Serum 2, Serum FX, ShaperBox 3, SPAN, Splice Bridge, STFU, Vital et Youlean Loudness Meter 2 Free. **Page de téléchargement** ouvre la source du plugin. Lorsque le format le permet, **Ouvrir un installateur** ouvre un fichier local sur Windows (`.exe`, `.msi`) ou macOS (`.pkg`, `.mpkg`, `.dmg`).

La détection consulte les dossiers de plugins standards. Les versions, les mises à jour et les désinstallations se gèrent avec l’éditeur. Pour Kilohearts, utilise Kilohearts Installer. Pour Splice Bridge, utilise Splice Desktop.
