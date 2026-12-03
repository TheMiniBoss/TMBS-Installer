use crate::{
    packages::{self, Action, Item, Result, Source},
    packs::{self, Pack, Stage, display},
};
use serde::Serialize;
use std::{
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

const INDEX: &str = include_str!("web/index.html");
const CSS: &str = include_str!("web/style.css");
const JS: &str = include_str!("web/app.js");

struct State {
    items: Vec<Item>,
    revision: usize,
    busy: Option<String>,
    installer_picker_open: bool,
    message: String,
    notice: Option<String>,
}

type Shared = Arc<Mutex<State>>;

#[derive(Serialize)]
struct Card<'a> {
    name: &'a str,
    category: &'a str,
    installed: Option<&'a str>,
    available: Option<&'a str>,
    update: bool,
    error: Option<&'a str>,
    actions: Vec<&'static str>,
    local_pack: bool,
    vendor: Option<&'a str>,
    vendor_note: Option<&'a str>,
}

impl<'a> From<&'a Item> for Card<'a> {
    fn from(item: &'a Item) -> Self {
        let local_pack = matches!(&item.source, Source::Pack(pack) if pack.url.is_none());
        let vendor = match item.source {
            Source::Vendor(vendor) => Some(vendor),
            _ => None,
        };
        let mut actions = Vec::new();
        if let Some(vendor) = vendor {
            if let Ok(status) = &item.status {
                if status.update {
                    actions.push("update");
                } else if status.available.is_some()
                    && (status.installed.is_none()
                        || status
                            .installed
                            .as_deref()
                            .is_some_and(|v| packs::numeric_version(v).is_none()))
                    && crate::vendors::supports_download(vendor)
                {
                    actions.push("download");
                }
            }
            if vendor.local_installer {
                actions.push("install");
            }
        } else if let Ok(status) = &item.status {
            if status.installed.is_some() {
                if status.update {
                    actions.push("update");
                }
                actions.push("remove");
            } else if !local_pack {
                actions.push("install");
            }
        }
        let status = item.status.as_ref().ok();
        Self {
            name: &item.name,
            category: item.category,
            installed: status.and_then(|status| status.installed.as_deref()),
            available: status.and_then(|status| status.available.as_deref()),
            update: status.is_some_and(|status| status.update),
            error: item.status.as_ref().err().map(String::as_str),
            actions,
            local_pack,
            vendor: vendor.map(|vendor| vendor.url),
            vendor_note: vendor.map(|vendor| vendor.note),
        }
    }
}

fn refresh(shared: &Shared, message: String) {
    let mut items = packages::builtins();
    let notice = match packs::catalog() {
        Ok((extra, notice)) => {
            items.extend(extra);
            notice
        }
        Err(error) => Some(error),
    };
    thread::scope(|scope| {
        // Limit concurrent package-manager calls while keeping a slow provider
        // from blocking checks for the other providers.
        for group in items.chunks_mut(4) {
            let jobs: Vec<_> = group
                .iter_mut()
                .map(|item| {
                    scope.spawn(|| {
                        item.status = packages::status(&item.source);
                    })
                })
                .collect();
            for job in jobs {
                let _ = job.join();
            }
        }
    });
    let mut state = shared.lock().unwrap();
    state.items = items;
    state.revision += 1;
    state.notice = notice;
    state.message = message;
    state.busy = None;
}

fn token() -> Result<String> {
    let mut bytes = [0u8; 24];
    #[cfg(windows)]
    {
        #[link(name = "bcrypt")]
        unsafe extern "system" {
            fn BCryptGenRandom(algorithm: usize, buffer: *mut u8, size: u32, flags: u32) -> i32;
        }
        // BCRYPT_USE_SYSTEM_PREFERRED_RNG does not require an algorithm handle.
        if unsafe { BCryptGenRandom(0, bytes.as_mut_ptr(), bytes.len() as u32, 2) } != 0 {
            return Err("Impossible d’initialiser la session locale.".into());
        }
    }
    #[cfg(not(windows))]
    fs::File::open("/dev/urandom")
        .and_then(|mut file| file.read_exact(&mut bytes))
        .map_err(display)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

pub fn run() -> Result<()> {
    if !cfg!(any(target_os = "windows", target_os = "macos")) {
        return Err("TMBS Installer est prévu pour Windows et macOS.".into());
    }
    let root = packs::root()?;
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join("session.lock"))
        .map_err(display)?;
    let address_file = root.join("session-url");
    if lock.try_lock().is_err() {
        let url = fs::read_to_string(&address_file).map_err(|_| "TMBS Installer démarre déjà.")?;
        if url.starts_with("http://127.0.0.1:") {
            return packages::open(url.trim()).map_err(display);
        }
        return Err("Une session TMBS Installer est déjà active.".into());
    }
    let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(display)?;
    let host = listener.local_addr().map_err(display)?.to_string();
    let origin = format!("http://{host}");
    let prefix = format!("/{}/", token()?);
    let url = format!("{origin}{prefix}");
    let shared = Arc::new(Mutex::new(State {
        items: packages::builtins(),
        revision: 0,
        busy: Some("Recherche des versions…".into()),
        installer_picker_open: false,
        message: String::new(),
        notice: None,
    }));
    fs::write(&address_file, &url).map_err(display)?;
    if std::env::args_os().any(|arg| arg == "--no-browser") {
        println!("{url}");
    } else {
        packages::open(&url).map_err(display)?;
    }
    let scan = shared.clone();
    thread::spawn(move || refresh(&scan, String::new()));
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let (shared, host, origin, prefix) =
            (shared.clone(), host.clone(), origin.clone(), prefix.clone());
        thread::spawn(move || {
            let _ = handle(stream, &shared, &host, &origin, &prefix);
        });
    }
    Ok(())
}

#[derive(Default)]
struct Headers {
    host: String,
    origin: String,
    length: u64,
    name: String,
}

fn head(reader: &mut BufReader<TcpStream>) -> Result<(String, Headers)> {
    let mut request = String::new();
    let mut reader = reader.take(8192);
    reader.read_line(&mut request).map_err(display)?;
    let mut headers = Headers::default();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).map_err(display)? == 0 {
            return Err("Requête incomplète.".into());
        }
        if line == "\r\n" {
            break;
        }
        if let Some((key, value)) = line.split_once(':') {
            let value = value.trim();
            match key.to_ascii_lowercase().as_str() {
                "host" => headers.host = value.into(),
                "origin" => headers.origin = value.into(),
                "content-length" => headers.length = value.parse().map_err(display)?,
                "x-pack-name" => headers.name = value.into(),
                "transfer-encoding" => return Err("Encodage HTTP non pris en charge.".into()),
                _ => {}
            }
        }
    }
    Ok((request, headers))
}

fn reply(stream: &mut TcpStream, status: &str, content_type: &str, body: &str) -> io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}; charset=utf-8\r\n\
        Content-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\
        X-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\n\
        Content-Security-Policy: default-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'\r\n\r\n",
        body.len()
    )?;
    stream.write_all(body.as_bytes())
}

fn handle(
    stream: TcpStream,
    shared: &Shared,
    host: &str,
    origin: &str,
    prefix: &str,
) -> Result<()> {
    stream
        .set_read_timeout(Some(Duration::from_secs(8)))
        .map_err(display)?;
    stream
        .set_write_timeout(Some(Duration::from_secs(8)))
        .map_err(display)?;
    let mut reader = BufReader::new(stream);
    let (request, headers) = head(&mut reader)?;
    let mut fields = request.split_whitespace();
    let method = fields.next().unwrap_or_default();
    let route = fields.next().unwrap_or_default().strip_prefix(prefix);
    if headers.host != host || route.is_none() || (method == "POST" && headers.origin != origin) {
        return reply(
            reader.get_mut(),
            "403 Forbidden",
            "text/plain",
            "Session non autorisée.",
        )
        .map_err(display);
    }
    let route = route.unwrap_or_default();
    if method == "GET" {
        let (kind, body) = match route {
            "" => ("text/html", INDEX.into()),
            "style.css" => ("text/css", CSS.into()),
            "app.js" => ("text/javascript", JS.into()),
            "api/state" => {
                let state = shared.lock().unwrap();
                let cards: Vec<_> = state.items.iter().map(Card::from).collect();
                ("application/json", serde_json::json!({
                    "items": cards, "revision": state.revision, "busy": state.busy, "message": state.message,
                    "notice": state.notice, "platform": if cfg!(target_os = "macos") { "macOS" } else { "Windows" }
                }).to_string())
            }
            _ => {
                return reply(
                    reader.get_mut(),
                    "404 Not Found",
                    "text/plain",
                    "Introuvable.",
                )
                .map_err(display);
            }
        };
        return reply(reader.get_mut(), "200 OK", kind, &body).map_err(display);
    }
    if method != "POST" {
        return reply(
            reader.get_mut(),
            "405 Method Not Allowed",
            "text/plain",
            "Méthode refusée.",
        )
        .map_err(display);
    }

    let result = post(route, &headers, &mut reader, shared);
    let quit = route == "api/quit" && result.is_ok();
    match result {
        Ok(()) => reply(reader.get_mut(), "200 OK", "application/json", "{}").map_err(display)?,
        Err(error) => {
            reply(reader.get_mut(), "400 Bad Request", "text/plain", &error).map_err(display)?
        }
    }
    if quit {
        let _ = fs::remove_file(packs::root()?.join("session-url"));
        std::process::exit(0);
    }
    Ok(())
}

fn post(
    route: &str,
    headers: &Headers,
    reader: &mut BufReader<TcpStream>,
    shared: &Shared,
) -> Result<()> {
    if route == "api/packs-folder" || route == "api/catalog-folder" {
        packs::initialize_catalog()?;
        let root = packs::root()?;
        let folder = if route == "api/packs-folder" {
            root.join("Sample Packs")
        } else {
            root
        };
        return packages::open(folder.to_str().ok_or("Chemin invalide.")?).map_err(display);
    }
    let mut state = shared.lock().unwrap();
    if state.busy.is_some() {
        return Err("Une opération est déjà en cours.".into());
    }
    if route == "api/quit" {
        state.busy = Some("Fermeture".into());
        return Ok(());
    }
    if route == "api/refresh" {
        state.busy = Some("Recherche des versions…".into());
        let shared = shared.clone();
        thread::spawn(move || refresh(&shared, "Catalogue actualisé.".into()));
        return Ok(());
    }
    if route == "api/import" || route.starts_with("api/import/") {
        let replacing = route
            .strip_prefix("api/import/")
            .map(|key| index(key, state.revision))
            .transpose()?;
        let pack = if let Some(index) = replacing {
            match state.items.get(index).map(|item| &item.source) {
                Some(Source::Pack(pack)) if pack.url.is_none() => {
                    let mut pack = pack.clone();
                    let revision = pack.version.parse::<u64>().unwrap_or(1).saturating_add(1);
                    pack.version = revision.to_string();
                    pack
                }
                _ => return Err("Ce pack ne peut pas être remplacé par un ZIP local.".into()),
            }
        } else {
            let name = decode_name(&headers.name)?;
            Pack {
                id: format!("local-{}", &token()?[..16]),
                name,
                version: "1".into(),
                url: None,
                sha256: None,
            }
        };
        if headers.length == 0 || headers.length > 4 * 1024 * 1024 * 1024 {
            return Err("Le ZIP doit peser entre 1 octet et 4 Gio.".into());
        }
        state.busy = Some(format!("Import de {}…", pack.name));
        drop(state);
        let result = upload(reader, headers.length, &pack, replacing.is_some());
        let shared = shared.clone();
        let message = result
            .as_ref()
            .map(|_| format!("{} · import terminé.", pack.name))
            .unwrap_or_else(|error| error.clone());
        thread::spawn(move || refresh(&shared, message));
        return result;
    }

    let (action, index_value) = route
        .strip_prefix("api/action/")
        .and_then(|route| route.split_once('/'))
        .ok_or("Action inconnue.")?;
    let action_value = match action {
        "install" | "download" => Action::Install,
        "update" => Action::Update,
        "remove" => Action::Remove,
        _ => return Err("Action inconnue.".into()),
    };
    let item = state
        .items
        .get(index(index_value, state.revision)?)
        .ok_or("Paquet introuvable.")?
        .clone();
    if !Card::from(&item).actions.contains(&action) {
        return Err("Cette action ne correspond plus à l’état du paquet.".into());
    }
    if let Source::Vendor(vendor) = item.source
        && action == "install"
    {
        if state.installer_picker_open {
            return Err("Le sélecteur d’installateur est déjà ouvert.".into());
        }
        state.installer_picker_open = true;
        state.message = format!("Sélecteur d’installateur · {}", item.name);
        let shared = shared.clone();
        thread::spawn(move || {
            let result = crate::vendors::open_installer(vendor);
            let mut state = shared.lock().unwrap();
            state.installer_picker_open = false;
            state.message = match result {
                Ok(()) => "Sélecteur fermé. Après installation, actualise le catalogue.".into(),
                Err(error) => format!("{} · {error}", item.name),
            };
        });
        return Ok(());
    }
    state.busy = Some(format!("{} · {}…", item.name, action_value.label()));
    let shared = shared.clone();
    thread::spawn(move || {
        let result = match item.source {
            Source::Vendor(vendor) => crate::vendors::download_installer(vendor),
            _ => packages::execute(&item.source, action_value),
        };
        let message = match result {
            Ok(()) if cfg!(target_os = "macos") && matches!(item.source, Source::Vendor(_)) => {
                format!(
                    "{} · ouvre le paquet dans l’image disque, puis actualise le catalogue après installation.",
                    item.name
                )
            }
            Ok(()) => format!("{} · opération terminée.", item.name),
            Err(error) => format!("{} · {error}", item.name),
        };
        refresh(&shared, message);
    });
    Ok(())
}

fn upload(
    reader: &mut BufReader<TcpStream>,
    length: u64,
    pack: &Pack,
    replace: bool,
) -> Result<()> {
    let stage = Stage::new()?;
    let path = stage.0.join("upload.zip");
    let mut file = fs::File::create(&path).map_err(display)?;
    let start = Instant::now();
    let mut body = reader.take(length);
    let mut buffer = vec![0u8; 128 * 1024];
    loop {
        if start.elapsed() > Duration::from_secs(3600) {
            return Err("Transfert du ZIP interrompu : délai dépassé.".into());
        }
        let size = body.read(&mut buffer).map_err(display)?;
        if size == 0 {
            break;
        }
        file.write_all(&buffer[..size]).map_err(display)?;
    }
    if body.limit() != 0 {
        return Err("Le ZIP n’a pas été reçu intégralement.".into());
    }
    drop(file);
    packs::import(pack, &path, replace)
}

fn index(value: &str, current_revision: usize) -> Result<usize> {
    let (revision, index) = value.split_once('/').ok_or("Sélection invalide.")?;
    if revision.parse::<usize>().ok() != Some(current_revision) {
        return Err("Le catalogue a changé. Sélectionnez de nouveau le paquet.".into());
    }
    index.parse().map_err(|_| "Sélection invalide.".into())
}

fn decode_name(value: &str) -> Result<String> {
    let mut input = value.as_bytes();
    let mut output = Vec::new();
    while let Some((&first, rest)) = input.split_first() {
        if first == b'%' {
            let hex = rest.get(..2).ok_or("Nom de pack invalide.")?;
            let hex = std::str::from_utf8(hex).map_err(display)?;
            output.push(u8::from_str_radix(hex, 16).map_err(display)?);
            input = &rest[2..];
        } else {
            output.push(first);
            input = rest;
        }
    }
    let name = String::from_utf8(output).map_err(display)?;
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 100 || name.chars().any(|c| c.is_control()) {
        return Err("Le nom du pack doit comporter entre 1 et 100 caractères.".into());
    }
    Ok(name.into())
}
