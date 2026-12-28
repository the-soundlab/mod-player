//! Übersetzungen für `update.rs` und `ui/updates.rs`: Hinweis auf neue Versionen

pub const PAIRS: &[(&str, &str)] = &[
    // Menü Hilfe (T V S B / K V S A)
    ("Nach neuer &Version suchen …", "Check for New &Version …"),
    ("Fragt GitHub nach der neuesten Version; heruntergeladen wird nichts", "Asks GitHub for the latest version; nothing is downloaded"),
    ("Beim &Start nach neuer Version suchen", "Check for New Version at &Startup"),
    ("Neue Version", "New Version"),
    ("Suche nach neuer Version …", "Checking for a new version …"),
    ("Suche nach neuer Version beim Start an", "Check for new version at startup on"),
    ("Suche nach neuer Version beim Start aus", "Check for new version at startup off"),
    ("Neue Version {} verfügbar. Mehr dazu im Menü Hilfe.", "New version {} available. See the Help menu for more."),
    (
        "Version {} ist verfügbar, installiert ist Version {}.\n\nDie Download-Seite auf GitHub im Browser öffnen?",
        "Version {} is available, version {} is installed.\n\nOpen the download page on GitHub in the browser?",
    ),
    ("Version {} ist aktuell. Es gibt keine neuere.", "Version {} is up to date. There is no newer one."),
    ("Der Browser ließ sich nicht öffnen. Die Adresse:\n{}", "The browser could not be opened. The address:\n{}"),
    ("GitHub ist nicht erreichbar. Besteht eine Internetverbindung?", "GitHub cannot be reached. Is there an internet connection?"),
    ("Die Antwort von GitHub war nicht lesbar.", "The reply from GitHub could not be read."),
    ("GitHub nimmt gerade keine weiteren Anfragen an. Bitte später erneut versuchen.", "GitHub is not accepting more requests right now. Please try again later."),
    ("Auf GitHub ist keine Veröffentlichung zu finden.", "No release was found on GitHub."),
    ("GitHub hat mit einem Fehler geantwortet. Bitte später erneut versuchen.", "GitHub replied with an error. Please try again later."),
];