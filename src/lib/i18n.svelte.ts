const en = {
  all: "All downloads", active: "Active", completed: "Completed", failed: "Failed", unfinished: "Unfinished",
  library: "Library", types: "File types", queues: "Queues",
  video: "Video", audio: "Music", image: "Images", document: "Documents", archive: "Archives", program: "Programs", other: "Other",
  mainQueue: "Main queue", newQueue: "New queue", editQueue: "Edit queue", startQueue: "Start queue", stopQueue: "Stop queue",
  add: "Add download", settings: "Settings", search: "Search", idle: "Idle", limit: "Speed limit", limitOn: "Limited to {0}", limitOff: "Unlimited",
  queued: "Waiting", paused: "Paused", connecting: "Connecting", done: "Done",
  nActive: "{0} active", left: "{0} left", connections: "Connections", nConnections: "{0} connections",
  emptyTitle: "Nothing here yet", emptyBody: "Paste a link with Ctrl+V, drop one into the window, or add it yourself.",
  emptyFilter: "No downloads match this view.",
  pause: "Pause", resume: "Resume", open: "Open file", reveal: "Show in folder", restart: "Start over", remove: "Remove",
  copyUrl: "Copy address", changeUrl: "Change address", moveTo: "Move to {0}", prioritize: "Move to front", details: "Details",
  pauseAll: "Pause all", resumeAll: "Resume all", clearDone: "Clear completed", nSelected: "{0} selected",
  removeTitle: "Remove {0}?", removeMany: "{0} downloads", removeBody: "Data of unfinished downloads is deleted.",
  deleteFiles: "Also move finished files to the recycle bin", cancel: "Cancel", save: "Save", close: "Close",
  address: "Address", addresses: "Addresses", addressHint: "One or more links. Ranges such as file[01-20].zip are expanded.",
  nLinks: "{0} links", checking: "Checking the link", fileName: "File name", folder: "Folder", folderAuto: "By file type",
  browse: "Browse", queue: "Queue", more: "More options", referer: "Referer", username: "User name", password: "Password",
  checksum: "Checksum (MD5 or SHA-256)", speedLimitItem: "Speed limit (KB/s, 0 = none)", start: "Download", later: "Add paused",
  duplicate: "This address is already in the list.", noResume: "The server does not support resuming.", unknownSize: "Unknown size", stream: "Video stream",
  size: "Size", progress: "Progress", speed: "Speed", added: "Added", finishedAt: "Finished", segments: "Segments", status: "Status",
  resumable: "Resumable", yes: "Yes", no: "No", source: "Source", defaultValue: "Default",
  general: "General", transfers: "Transfers", network: "Network", browser: "Browser", look: "Appearance",
  downloadDir: "Download folder", categoryDirs: "Sort files into folders by type", maxActive: "Simultaneous downloads",
  connectionsPer: "Connections per download", retries: "Retries after an error", limitValue: "Limit in MB/s",
  userAgent: "User agent", proxy: "Proxy", proxySystem: "System settings", proxyNone: "No proxy", proxyManual: "Manual", proxyUrl: "Proxy address",
  clipboard: "Offer copied download links", notifications: "Notify when a download ends", tray: "Keep running in the tray when closed", autostart: "Start with Windows",
  theme: "Theme", system: "System", light: "Light", dark: "Dark", accent: "Accent", accentCurrent: "Follows speed", language: "Language",
  integration: "Accept downloads from the browser extension", port: "Port", token: "Pairing code", tokenHint: "Enter port and pairing code in the extension's options.",
  copy: "Copy", copied: "Copied", renew: "New code", confirmBrowser: "Ask before starting downloads from the browser", 
  name: "Name", parallel: "Simultaneous downloads", schedule: "Run on a schedule", from: "From", until: "Until", days: "Days", whenDone: "When finished",
  actNone: "Do nothing", actExit: "Quit Downdraft", actSleep: "Sleep", actShutdown: "Shut down the PC", deleteQueue: "Delete queue",
  countdown: "“{0}” is finished", countdownBody: "{0} in {1} seconds.", now: "Do it now",
  tAdded: "{0} added", tDone: "{0} is complete", tFailed: "{0} failed", tClipboard: "Link copied: {0}", tClipboardMany: "{0} links copied", tBridge: "The browser connection could not be started. Is the port in use?",
  minimize: "Minimize", maximize: "Maximize",
  e_auth: "The server requires a user name and password.", e_expired: "The link has expired or does not exist. Change the address to continue.", e_status: "The server reported an error.",
  e_network: "The server cannot be reached.", e_incomplete: "The connection was interrupted.", e_changed: "The file on the server has changed. Start over to get the new version.",
  e_diskFull: "The disk is full.", e_io: "The file could not be written.", e_checksum: "The checksum does not match, the file is damaged.",
  e_invalidUrl: "That is not a valid web address.", e_unsupported: "This kind of stream is not supported.", e_notFound: "The file is no longer there.", e_invalid: "That is not possible right now.",
};

type Key = keyof typeof en;

const de: Record<Key, string> = {
  all: "Alle Downloads", active: "Aktiv", completed: "Fertig", failed: "Fehlgeschlagen", unfinished: "Unfertig",
  library: "Übersicht", types: "Dateitypen", queues: "Warteschlangen",
  video: "Videos", audio: "Musik", image: "Bilder", document: "Dokumente", archive: "Archive", program: "Programme", other: "Sonstiges",
  mainQueue: "Hauptschlange", newQueue: "Neue Warteschlange", editQueue: "Warteschlange bearbeiten", startQueue: "Warteschlange starten", stopQueue: "Warteschlange anhalten",
  add: "Download hinzufügen", settings: "Einstellungen", search: "Suchen", idle: "Ruhe", limit: "Tempolimit", limitOn: "Begrenzt auf {0}", limitOff: "Unbegrenzt",
  queued: "Wartet", paused: "Angehalten", connecting: "Verbinde", done: "Fertig",
  nActive: "{0} aktiv", left: "noch {0}", connections: "Verbindungen", nConnections: "{0} Verbindungen",
  emptyTitle: "Noch nichts hier", emptyBody: "Füge einen Link mit Strg+V ein, zieh ihn ins Fenster oder leg ihn selbst an.",
  emptyFilter: "Keine Downloads in dieser Ansicht.",
  pause: "Anhalten", resume: "Fortsetzen", open: "Datei öffnen", reveal: "Im Ordner zeigen", restart: "Neu beginnen", remove: "Entfernen",
  copyUrl: "Adresse kopieren", changeUrl: "Adresse ändern", moveTo: "Verschieben nach {0}", prioritize: "Nach vorne stellen", details: "Details",
  pauseAll: "Alle anhalten", resumeAll: "Alle fortsetzen", clearDone: "Fertige ausblenden", nSelected: "{0} ausgewählt",
  removeTitle: "{0} entfernen?", removeMany: "{0} Downloads", removeBody: "Daten unfertiger Downloads werden gelöscht.",
  deleteFiles: "Fertige Dateien auch in den Papierkorb verschieben", cancel: "Abbrechen", save: "Speichern", close: "Schließen",
  address: "Adresse", addresses: "Adressen", addressHint: "Ein oder mehrere Links. Bereiche wie datei[01-20].zip werden aufgelöst.",
  nLinks: "{0} Links", checking: "Link wird geprüft", fileName: "Dateiname", folder: "Ordner", folderAuto: "Nach Dateityp",
  browse: "Auswählen", queue: "Warteschlange", more: "Weitere Optionen", referer: "Referer", username: "Benutzername", password: "Passwort",
  checksum: "Prüfsumme (MD5 oder SHA-256)", speedLimitItem: "Tempolimit (KB/s, 0 = keins)", start: "Herunterladen", later: "Angehalten hinzufügen",
  duplicate: "Diese Adresse steht schon in der Liste.", noResume: "Der Server unterstützt kein Fortsetzen.", unknownSize: "Größe unbekannt", stream: "Videostream",
  size: "Größe", progress: "Fortschritt", speed: "Tempo", added: "Hinzugefügt", finishedAt: "Abgeschlossen", segments: "Segmente", status: "Status",
  resumable: "Fortsetzbar", yes: "Ja", no: "Nein", source: "Quelle", defaultValue: "Standard",
  general: "Allgemein", transfers: "Übertragung", network: "Netzwerk", browser: "Browser", look: "Darstellung",
  downloadDir: "Download-Ordner", categoryDirs: "Dateien nach Typ in Ordner sortieren", maxActive: "Gleichzeitige Downloads",
  connectionsPer: "Verbindungen pro Download", retries: "Wiederholungen bei Fehlern", limitValue: "Limit in MB/s",
  userAgent: "User-Agent", proxy: "Proxy", proxySystem: "Systemeinstellung", proxyNone: "Kein Proxy", proxyManual: "Manuell", proxyUrl: "Proxy-Adresse",
  clipboard: "Kopierte Download-Links anbieten", notifications: "Benachrichtigen, wenn ein Download endet", tray: "Beim Schließen im Infobereich weiterlaufen", autostart: "Mit Windows starten",
  theme: "Design", system: "System", light: "Hell", dark: "Dunkel", accent: "Akzentfarbe", accentCurrent: "Folgt dem Tempo", language: "Sprache",
  integration: "Downloads von der Browser-Erweiterung annehmen", port: "Port", token: "Kopplungscode", tokenHint: "Trage Port und Kopplungscode in den Optionen der Erweiterung ein.",
  copy: "Kopieren", copied: "Kopiert", renew: "Neuer Code", confirmBrowser: "Vor Downloads aus dem Browser nachfragen",
  name: "Name", parallel: "Gleichzeitige Downloads", schedule: "Nach Zeitplan ausführen", from: "Von", until: "Bis", days: "Tage", whenDone: "Wenn alles fertig ist",
  actNone: "Nichts tun", actExit: "Downdraft beenden", actSleep: "Energie sparen", actShutdown: "PC herunterfahren", deleteQueue: "Warteschlange löschen",
  countdown: "„{0}“ ist fertig", countdownBody: "{0} in {1} Sekunden.", now: "Sofort ausführen",
  tAdded: "{0} hinzugefügt", tDone: "{0} ist fertig", tFailed: "{0} ist fehlgeschlagen", tClipboard: "Link kopiert: {0}", tClipboardMany: "{0} Links kopiert", tBridge: "Die Browser-Verbindung konnte nicht gestartet werden. Ist der Port belegt?",
  minimize: "Minimieren", maximize: "Maximieren",
  e_auth: "Der Server verlangt Benutzername und Passwort.", e_expired: "Der Link ist abgelaufen oder existiert nicht. Ändere die Adresse, um fortzufahren.", e_status: "Der Server hat einen Fehler gemeldet.",
  e_network: "Der Server ist nicht erreichbar.", e_incomplete: "Die Verbindung wurde unterbrochen.", e_changed: "Die Datei auf dem Server hat sich geändert. Beginne neu, um die aktuelle Version zu laden.",
  e_diskFull: "Der Datenträger ist voll.", e_io: "Die Datei konnte nicht geschrieben werden.", e_checksum: "Die Prüfsumme stimmt nicht, die Datei ist beschädigt.",
  e_invalidUrl: "Das ist keine gültige Webadresse.", e_unsupported: "Diese Art von Stream wird nicht unterstützt.", e_notFound: "Die Datei ist nicht mehr da.", e_invalid: "Das ist gerade nicht möglich.",
};

export const locale = $state({ lang: "en" as "en" | "de" });

export function t(key: Key, ...args: (string | number)[]): string {
  return (locale.lang === "de" ? de : en)[key].replace(/\{(\d)\}/g, (_, i) => String(args[+i]));
}

export function errorText(e: unknown): string {
  const code = `e_${(e as { code?: string } | null)?.code}`;
  return code in en ? t(code as Key) : String((e as Error)?.message ?? e);
}

export type { Key };
