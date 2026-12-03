"use strict";

const byId = (id) => document.getElementById(id);
const zip = byId("zip");
const cards = byId("items");
const filters = [...document.querySelectorAll(".filter")];
const labels = { install: "Installer", update: "Mettre à jour", remove: "Désinstaller", download: "Télécharger et ouvrir" };
let current;
let previous = "";
let filter = "all";
let replacement = null;
let localBusy = false;
let closed = false;
let lastError = "";
let reading = false;

function node(tag, value, className = "") {
  const element = document.createElement(tag);
  element.textContent = value;
  element.className = className;
  return element;
}

function control(label, callback, className = "") {
  const button = node("button", label, className);
  button.type = "button";
  button.disabled = Boolean(current?.busy || localBusy);
  button.addEventListener("click", callback);
  return button;
}

function render() {
  if (!current) return;
  const { items, busy, message, notice, platform, revision } = current;
  byId("platform").textContent = platform;
  byId("count").textContent = items.filter(item => item.update).length || "";
  byId("status").textContent = lastError || busy || message || "";
  byId("notice").hidden = !notice;
  byId("notice").textContent = notice || "";
  for (const id of ["refresh", "import", "quit"]) byId(id).disabled = Boolean(busy || localBusy);
  const search = byId("search").value.trim().toLocaleLowerCase("fr");
  const visible = [];
  items.forEach((item, index) => {
    const matches = filter === "all" || filter === item.category
      || (filter === "apps" && ["DAW", "Application"].includes(item.category))
      || (filter === "updates" && item.update);
    if (!matches || !item.name.toLocaleLowerCase("fr").includes(search)) return;
    const card = node("article", "", "card");
    card.append(
      node("span", item.update ? item.category + " · Mise à jour disponible" : item.category, item.update ? "kind update" : "kind"),
      node("h2", item.name),
      node("p", item.vendor
        ? (item.installed ? "Installé · " + item.installed + ". " : "")
          + (item.available ? "Version éditeur · " + item.available + ". " : "")
          + item.vendor_note
        : item.error || (item.installed
        ? "Installé · " + item.installed + (item.update ? " → " + item.available : !item.available && item.category === "DAW" && platform === "Windows" ? " · Version en ligne indisponible" : "")
        : "Disponible" + (item.available ? " · " + item.available : "")))
    );
    const actions = node("div", "", "actions");
    if (item.vendor) {
      const link = node("a", "Page de téléchargement", "vendor-link");
      link.href = item.vendor;
      link.target = "_blank";
      link.rel = "noopener noreferrer";
      actions.append(link);
    }
    const key = revision + "/" + index;
    for (const action of item.actions) {
      actions.append(control(item.vendor && action === "install" ? "Ouvrir un installateur" : labels[action], () => {
        if (action === "remove") {
          const note = item.category === "Sample pack" ? " Les fichiers seront déplacés dans Packs archivés." : "";
          if (!window.confirm("Désinstaller " + item.name + " ?" + note)) return;
        }
        run("action/" + action + "/" + key);
      }, action === "remove" ? "" : "primary"));
    }
    if (item.local_pack && item.installed) {
      actions.append(control("Remplacer le ZIP", () => selectZip(key)));
    }
    card.append(actions);
    visible.push(card);
  });
  const focused = document.activeElement;
  const focusIndex = [...cards.querySelectorAll("button")].indexOf(focused);
  cards.replaceChildren(...visible);
  if (!visible.length && !busy) cards.append(node("p", "Aucun élément."));
  if (focusIndex >= 0) cards.querySelectorAll("button")[focusIndex]?.focus();
}

async function readState() {
  if (closed || reading) return;
  reading = true;
  try {
    const response = await fetch("api/state", { cache: "no-store" });
    if (!response.ok) throw Error();
    const raw = await response.text();
    if (raw !== previous) {
      current = JSON.parse(raw);
      previous = raw;
      render();
    }
  } catch {
    byId("status").textContent = "Connexion à TMBS Installer indisponible.";
  } finally {
    reading = false;
  }
}

async function run(path, options = {}) {
  if (localBusy || closed) return;
  localBusy = true;
  lastError = "";
  render();
  try {
    const response = await fetch("api/" + path, { method: "POST", ...options });
    if (!response.ok) throw Error(await response.text());
    if (path === "quit") {
      closed = true;
      byId("status").textContent = "TMBS Installer est fermé. Vous pouvez fermer cet onglet.";
      return;
    }
  } catch (error) {
    lastError = error.message || "Opération impossible.";
  } finally {
    localBusy = false;
    if (!closed) {
      await readState();
      render();
    }
  }
}

function selectZip(key) {
  replacement = key;
  zip.value = "";
  zip.click();
}
zip.addEventListener("change", () => {
  const file = zip.files[0];
  if (!file) return;
  if (!file.name.toLowerCase().endsWith(".zip")) {
    lastError = "Sélectionnez une archive ZIP.";
    render();
    return;
  }
  run(replacement === null ? "import" : "import/" + replacement, {
    body: file, headers: { "X-Pack-Name": encodeURIComponent(file.name.slice(0, -4)) }
  });
});
for (const button of filters) button.addEventListener("click", () => {
  filter = button.dataset.filter;
  for (const candidate of filters) {
    const active = candidate === button;
    candidate.classList.toggle("selected", active);
    candidate.setAttribute("aria-pressed", active ? "true" : "false");
  }
  render();
});
byId("search").addEventListener("input", render);
byId("refresh").addEventListener("click", () => run("refresh"));
byId("import").addEventListener("click", () => selectZip(null));
byId("quit").addEventListener("click", () => run("quit"));
for (const id of ["packs-folder", "catalog-folder"]) {
  byId(id).addEventListener("click", () => run(id));
}
setInterval(readState, 1200);
setInterval(() => { if (!current?.busy && !document.hidden) run("refresh"); }, 30 * 60 * 1000);
readState();
