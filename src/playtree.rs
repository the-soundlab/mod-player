//! Wiedergabeliste als Baum: Ordner und ZIP-Archive werden zu Knoten, die Titel hängen darunter.
//! Dieselbe Datei liegt in MIDI Studio und im MOD Player; Änderungen in beide übernehmen.
//!
//! `layout` macht aus den Titeln (in Listenreihenfolge) einen Baum. Ordner und Titel stehen
//! darin in der Reihenfolge, in der sie zuerst vorkommen. Die Liste in Baumreihenfolge
//! (`order`) spielt also genau so ab, wie der Baum sie zeigt.
//!
//! - Jeder hinzugefügte Ordner und jedes ZIP-Archiv („Wurzel“, gespeichert in der Liste der
//!   Wurzeln) ist ein eigener Knoten auf der obersten Ebene, auch wenn es nur einer ist.
//!   Darunter stehen seine Unterordner und Titel.
//! - Einzeln hinzugefügte Titel (in keiner Wurzel) stehen direkt auf der obersten Ebene.
//! - Liegt eine Wurzel in einer anderen, zählt die äußere.
//! - Unterhalb einer Wurzel wird ein Ordner, der nur einen Unterordner enthält, mit ihm zu
//!   einem Knoten zusammengefasst. So gibt es weniger Ebenen zum Aufklappen.
//! - Knoten heißen wie ihr Ordner, nie wie der ganze Pfad (außer mit `TreeView::full_paths`).
//!   Gleichnamige Ordner auf derselben Ebene bekommen einen Ordner darüber in Klammern dazu,
//!   etwa „Midis (Musik)“ und „Midis (Desktop)“.
//!
//! `TreeView` zeigt das in einem nativen Baum (SysTreeView32). Ebene, auf- und zugeklappt und
//! „x von y“ sagt NVDA dort von selbst an. Bei sehr langen Listen kommt der Inhalt eines
//! Ordners erst beim Aufklappen in den Baum (`expanding`), sonst steht das Fenster bei jedem
//! Neuaufbau mehrere Sekunden still.
//!
//! `sort` sortiert einen Ordner (mit allen Unterordnern) oder die ganze Liste: Es liefert die
//! Titel in neuer Reihenfolge, und weil der Baum der Reihenfolge des ersten Auftretens folgt,
//! zeigt er sie danach so.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use wxdragon::prelude::*;

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    /// Ordner (oder ZIP-Archiv) mit seinem vollen Pfad und der Zahl aller Titel darunter
    Folder { key: PathBuf, files: usize },
    /// Titel: Nummer in der übergebenen Liste
    File(usize),
}

#[derive(Debug, Clone)]
pub struct Node {
    pub parent: Option<usize>,
    /// 0 = oberste Ebene
    pub depth: usize,
    /// Anzeigename eines Ordners; bei Titeln leer
    pub name: String,
    pub kind: Kind,
}

struct Dir {
    key: PathBuf,
    kids: Vec<Kid>,
}

enum Kid {
    Dir(usize),
    File(usize),
}

/// Schlüssel für gleiche Ordner: unter Windows ohne Groß- und Kleinschreibung
fn dir_key(p: &Path) -> String {
    let s = p.to_string_lossy();
    if cfg!(windows) {
        s.to_lowercase()
    } else {
        s.into_owned()
    }
}

fn dir_name(key: &Path) -> String {
    match key.file_name() {
        Some(n) => n.to_string_lossy().into_owned(),
        // Laufwerk („C:\“) oder Freigabe („\\Server\Freigabe\“)
        None => key.to_string_lossy().trim_end_matches(['\\', '/']).to_string(),
    }
}

/// Pfad ohne abschließenden Trenner und ohne „.“, damit gleiche Ordner gleich aussehen
fn normal(p: &Path) -> PathBuf {
    p.components().collect()
}

/// Ordner unter Knoten `at` anlegen (oder finden), Schritt für Schritt entlang `chain` (von
/// oben nach unten); gibt den untersten zurück
fn grow<'p>(dirs: &mut Vec<Dir>, index: &mut HashMap<String, usize>, mut at: usize, chain: impl Iterator<Item = &'p Path>) -> usize {
    for a in chain {
        let up = at;
        at = *index.entry(dir_key(a)).or_insert_with(|| {
            dirs.push(Dir { key: a.to_path_buf(), kids: Vec::new() });
            let d = dirs.len() - 1;
            dirs[up].kids.push(Kid::Dir(d));
            d
        });
    }
    at
}

/// Für jeden Titel der äußerste Ordner aus `roots`, in dem er liegt (Nummer in `roots`)
fn assign(paths: &[&Path], roots: &[PathBuf]) -> Vec<Option<usize>> {
    // Bei doppelten Wurzeln gilt die erste
    let index: HashMap<String, usize> = roots.iter().enumerate().rev().map(|(i, r)| (dir_key(&normal(r)), i)).collect();
    let mut last: Option<(&Path, Option<usize>)> = None;
    paths
        .iter()
        .map(|p| {
            let folder = p.parent().unwrap_or(Path::new(""));
            match last {
                Some((lf, r)) if lf == folder => r,
                _ => {
                    let r = if index.is_empty() {
                        None
                    } else {
                        folder.ancestors().filter(|a| !a.as_os_str().is_empty()).filter_map(|a| index.get(&dir_key(a)).copied()).last()
                    };
                    last = Some((folder, r));
                    r
                }
            }
        })
        .collect()
}

/// Ordnerbaum. 0 ist die unsichtbare Wurzel. Mit `roots` hängen darunter die Wurzeln, die
/// einen Titel enthalten, und die Titel ohne Wurzel; ohne (`None`) alle Laufwerke mit ihren
/// Ordnern.
fn trie(paths: &[&Path], roots: Option<&[PathBuf]>) -> Vec<Dir> {
    let mut dirs = vec![Dir { key: PathBuf::new(), kids: Vec::new() }];
    let mut index: HashMap<String, usize> = HashMap::new();
    let owner = roots.map(|r| assign(paths, r));
    let mut last: Option<(&Path, usize)> = None;
    for (i, p) in paths.iter().enumerate() {
        let folder = p.parent().filter(|f| !f.as_os_str().is_empty());
        let root = owner.as_ref().and_then(|o| o[i]);
        let at = match (folder, last) {
            (None, _) => 0,
            (Some(_), _) if roots.is_some() && root.is_none() => 0,
            (Some(f), Some((lf, at))) if f == lf => at,
            (Some(f), _) => {
                let at = match root.zip(roots) {
                    Some((k, r)) => {
                        // Die Wurzel selbst, darunter die Ordner bis zum Titel
                        let r = normal(&r[k]);
                        let rk = dir_key(&r);
                        let top = grow(&mut dirs, &mut index, 0, std::iter::once(r.as_path()));
                        let chain: Vec<&Path> = f.ancestors().take_while(|a| !a.as_os_str().is_empty() && dir_key(a) != rk).collect();
                        grow(&mut dirs, &mut index, top, chain.into_iter().rev())
                    }
                    None => {
                        let chain: Vec<&Path> = f.ancestors().filter(|a| !a.as_os_str().is_empty()).collect();
                        grow(&mut dirs, &mut index, 0, chain.into_iter().rev())
                    }
                };
                last = Some((f, at));
                at
            }
        };
        dirs[at].kids.push(Kid::File(i));
    }
    dirs
}

/// `merge`: einen Ordner mit nur einem Unterordner mit diesem zusammenfassen (nicht bei Wurzeln)
fn walk(dirs: &[Dir], kids: &[Kid], parent: Option<usize>, depth: usize, merge: bool, out: &mut Vec<Node>) {
    for k in kids {
        match *k {
            Kid::File(i) => out.push(Node { parent, depth, name: String::new(), kind: Kind::File(i) }),
            Kid::Dir(mut d) => {
                while let (true, [Kid::Dir(c)]) = (merge, dirs[d].kids.as_slice()) {
                    d = *c;
                }
                let me = out.len();
                out.push(Node { parent, depth, name: dir_name(&dirs[d].key), kind: Kind::Folder { key: dirs[d].key.clone(), files: 0 } });
                walk(dirs, &dirs[d].kids, Some(me), depth + 1, true, out);
                let n = out[me + 1..].iter().filter(|x| matches!(x.kind, Kind::File(_))).count();
                if let Kind::Folder { files, .. } = &mut out[me].kind {
                    *files = n;
                }
            }
        }
    }
}

/// Gleichnamige Ordner auf derselben Ebene unterscheiden: Dazu kommt der Name des ersten Ordners
/// darüber, in dem sie sich unterscheiden, etwa „Midis (Musik)“ und „Midis (Desktop)“
fn disambiguate(nodes: &mut [Node]) {
    let mut groups: HashMap<(Option<usize>, String), Vec<usize>> = HashMap::new();
    for (i, n) in nodes.iter().enumerate() {
        if matches!(n.kind, Kind::Folder { .. }) {
            groups.entry((n.parent, n.name.to_lowercase())).or_default().push(i);
        }
    }
    let key_of = |n: &Node| match &n.kind {
        Kind::Folder { key, .. } => key.clone(),
        Kind::File(_) => PathBuf::new(),
    };
    for g in groups.into_values().filter(|g| g.len() > 1) {
        let keys: Vec<PathBuf> = g.iter().map(|&i| key_of(&nodes[i])).collect();
        let deepest = keys.iter().map(|k| k.components().count()).max().unwrap_or(0);
        let hint = |k: &Path, up: usize| k.ancestors().nth(up).map(dir_name).filter(|s| !s.is_empty());
        let found = (1..deepest).find_map(|up| {
            let l: Option<Vec<String>> = keys.iter().map(|k| hint(k, up)).collect();
            l.filter(|l| l.iter().map(|s| s.to_lowercase()).collect::<HashSet<_>>().len() == l.len())
        });
        let labels = found.unwrap_or_else(|| keys.iter().map(|k| k.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()).collect());
        for (&i, l) in g.iter().zip(labels) {
            nodes[i].name = format!("{} ({l})", nodes[i].name);
        }
    }
}

/// Baum zu den Pfaden, Knoten in Baumreihenfolge (Tiefensuche). `roots`: hinzugefügte Ordner
/// und ZIP-Archive, jeder ein Knoten auf der obersten Ebene.
pub fn layout(paths: &[&Path], roots: &[PathBuf]) -> Vec<Node> {
    let dirs = trie(paths, Some(roots));
    let mut out = Vec::with_capacity(paths.len() + 16);
    walk(&dirs, &dirs[0].kids, None, 0, false, &mut out);
    disambiguate(&mut out);
    out
}

/// Reihenfolge der Titel im Baum: `order(p, r)[k]` ist die Nummer des Titels an Stelle k
pub fn order(paths: &[&Path], roots: &[PathBuf]) -> Vec<usize> {
    layout(paths, roots)
        .into_iter()
        .filter_map(|n| match n.kind {
            Kind::File(i) => Some(i),
            Kind::Folder { .. } => None,
        })
        .collect()
}

/// Wurzel aufnehmen, falls es sie noch nicht gibt
pub fn add_root(roots: &mut Vec<PathBuf>, root: &Path) {
    let r = normal(root);
    let k = dir_key(&r);
    if !r.as_os_str().is_empty() && !roots.iter().any(|x| dir_key(x) == k) {
        roots.push(r);
    }
}

/// Wurzeln weglassen, die keinen Titel (mehr) enthalten oder in einer anderen liegen
pub fn prune_roots(roots: &mut Vec<PathBuf>, paths: &[&Path]) {
    let used: HashSet<usize> = assign(paths, roots).into_iter().flatten().collect();
    let mut k = 0;
    roots.retain(|_| {
        k += 1;
        used.contains(&(k - 1))
    });
}

/// Wurzeln für eine Liste, von der nicht bekannt ist, wie sie entstand (ältere Einstellungen,
/// eingelesene M3U): der Ordner, in dem alle Titel liegen; bei mehreren Laufwerken je Laufwerk
/// der oberste Ordner, der sich verzweigt oder Titel enthält
pub fn infer_roots(paths: &[&Path]) -> Vec<PathBuf> {
    let dirs = trie(paths, None);
    let mut top = 0;
    while let [Kid::Dir(d)] = dirs[top].kids.as_slice() {
        top = *d;
    }
    if top != 0 {
        return vec![dirs[top].key.clone()];
    }
    dirs[0]
        .kids
        .iter()
        .filter_map(|k| match *k {
            Kid::Dir(mut d) => {
                while let [Kid::Dir(c)] = dirs[d].kids.as_slice() {
                    d = *c;
                }
                Some(dirs[d].key.clone())
            }
            Kid::File(_) => None,
        })
        .collect()
}

// ---------- Sortieren ----------

/// Wonach ein Titel einsortiert wird. Ein unbekannter Wert (`None`) steht immer am Ende.
#[derive(Debug, Clone, PartialEq)]
pub enum SortKey {
    Text(String),
    Num(f64),
}

/// Wonach ein Ordner einsortiert wird: nach seinem Namen, nach dem größten Wert darin (etwa dem
/// neuesten Datum) oder nach der Summe (Dauer, Größe)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderKey {
    Name,
    Max,
    Sum,
}

/// Buchstaben zum Vergleichen: klein, Umlaute und Akzente wie ihr Grundbuchstabe, ß wie ss
fn fold(s: &str) -> Vec<char> {
    let mut out = Vec::with_capacity(s.len());
    for c in s.chars().flat_map(char::to_lowercase) {
        let base = match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => "a",
            'æ' => "ae",
            'ç' => "c",
            'è' | 'é' | 'ê' | 'ë' => "e",
            'ì' | 'í' | 'î' | 'ï' => "i",
            'ñ' => "n",
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' => "o",
            'œ' => "oe",
            'ß' => "ss",
            'ù' | 'ú' | 'û' | 'ü' => "u",
            'ý' | 'ÿ' => "y",
            _ => {
                out.push(c);
                continue;
            }
        };
        out.extend(base.chars());
    }
    out
}

/// Vergleich wie im Explorer: ohne Groß- und Kleinschreibung, Umlaute wie ihr Grundbuchstabe,
/// Zahlen nach ihrem Wert („Lied 2“ vor „Lied 10“)
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (a, b) = (fold(a), fold(b));
    let digits = |s: &[char], mut i: usize| {
        while i < s.len() && s[i].is_ascii_digit() {
            i += 1;
        }
        i
    };
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i].is_ascii_digit() && b[j].is_ascii_digit() {
            let (ei, ej) = (digits(&a, i), digits(&b, j));
            // Führende Nullen zählen nicht; dann entscheidet die Länge, dann die Ziffern
            let x: Vec<char> = a[i..ei].iter().copied().skip_while(|&c| c == '0').collect();
            let y: Vec<char> = b[j..ej].iter().copied().skip_while(|&c| c == '0').collect();
            let o = x.len().cmp(&y.len()).then_with(|| x.cmp(&y));
            if o != Ordering::Equal {
                return o;
            }
            (i, j) = (ei, ej);
        } else {
            let o = a[i].cmp(&b[j]);
            if o != Ordering::Equal {
                return o;
            }
            (i, j) = (i + 1, j + 1);
        }
    }
    (a.len() - i).cmp(&(b.len() - j))
}

/// Vergleich zweier Schlüssel; `desc` dreht ihn um, Unbekanntes bleibt trotzdem am Ende
fn cmp_keys(a: &Option<SortKey>, b: &Option<SortKey>, desc: bool) -> Ordering {
    let o = match (a, b) {
        (None, None) => return Ordering::Equal,
        (None, Some(_)) => return Ordering::Greater,
        (Some(_), None) => return Ordering::Less,
        (Some(SortKey::Text(x)), Some(SortKey::Text(y))) => natural_cmp(x, y),
        (Some(SortKey::Num(x)), Some(SortKey::Num(y))) => x.partial_cmp(y).unwrap_or(Ordering::Equal),
        (Some(SortKey::Text(_)), Some(SortKey::Num(_))) => Ordering::Less,
        (Some(SortKey::Num(_)), Some(SortKey::Text(_))) => Ordering::Greater,
    };
    if desc {
        o.reverse()
    } else {
        o
    }
}

/// Titel in sortierter Reihenfolge, wie bei `order`: `sort(…)[k]` ist die Nummer des Titels an
/// Stelle k.
/// - `within`: dieser Ordner (Schlüssel eines Knotens) mit allen Unterordnern; `None` = alles
/// - `key`: Schlüssel des Titels mit dieser Nummer; `folders`: wie Ordner einsortiert werden
/// - Ordner stehen vor den Titeln, auch absteigend. Gleiches bleibt in der bisherigen
///   Reihenfolge. Außerhalb von `within` ändert sich nichts.
pub fn sort(
    paths: &[&Path],
    roots: &[PathBuf],
    within: Option<&Path>,
    key: impl Fn(usize) -> Option<SortKey>,
    folders: FolderKey,
    desc: bool,
) -> Vec<usize> {
    let nodes = layout(paths, roots);
    let top = nodes.len();
    let mut kids: Vec<Vec<usize>> = vec![Vec::new(); top + 1];
    for (i, n) in nodes.iter().enumerate() {
        kids[n.parent.unwrap_or(top)].push(i);
    }
    // Kinder stehen hinter ihrem Ordner, also von hinten rechnen
    let mut keys: Vec<Option<SortKey>> = vec![None; top];
    for i in (0..top).rev() {
        keys[i] = match &nodes[i].kind {
            Kind::File(e) => key(*e),
            Kind::Folder { .. } => {
                let nums = kids[i].iter().filter_map(|&k| match keys[k] {
                    Some(SortKey::Num(v)) => Some(v),
                    _ => None,
                });
                match folders {
                    FolderKey::Name => Some(SortKey::Text(nodes[i].name.clone())),
                    FolderKey::Max => nums.reduce(f64::max).map(SortKey::Num),
                    FolderKey::Sum => nums.reduce(|a, b| a + b).map(SortKey::Num),
                }
            }
        };
    }
    let within = within.map(|w| dir_key(&normal(w)));
    let mut out = Vec::with_capacity(paths.len());
    emit_sorted(&nodes, &kids, &keys, top, within.is_none(), within.as_deref(), desc, &mut out);
    out
}

#[allow(clippy::too_many_arguments)]
fn emit_sorted(
    nodes: &[Node],
    kids: &[Vec<usize>],
    keys: &[Option<SortKey>],
    at: usize,
    sorting: bool,
    within: Option<&str>,
    desc: bool,
    out: &mut Vec<usize>,
) {
    let mut list = kids[at].clone();
    if sorting {
        let is_folder = |k: usize| matches!(nodes[k].kind, Kind::Folder { .. });
        list.sort_by(|&a, &b| is_folder(b).cmp(&is_folder(a)).then_with(|| cmp_keys(&keys[a], &keys[b], desc)));
    }
    for k in list {
        match &nodes[k].kind {
            Kind::File(e) => out.push(*e),
            Kind::Folder { key, .. } => {
                let s = sorting || within.is_some_and(|w| dir_key(key) == w);
                emit_sorted(nodes, kids, keys, k, s, within, desc, out);
            }
        }
    }
}

/// Alle Einträge unter Knoten `n` (bei einem Titel nur er selbst), in Baumreihenfolge
fn entries_in(nodes: &[Node], n: usize) -> Vec<usize> {
    let Some(top) = nodes.get(n) else { return Vec::new() };
    std::iter::once(top)
        .chain(nodes[n + 1..].iter().take_while(|x| x.depth > top.depth))
        .filter_map(|x| match x.kind {
            Kind::File(e) => Some(e),
            Kind::Folder { .. } => None,
        })
        .collect()
}

/// Wohin die Auswahl von Knoten `n` geht, wenn die Einträge verschwinden, für die `gone` gilt:
/// Bleibt unter `n` etwas, bleibt sie. Sonst der nächste Nachbar auf derselben Ebene, unter dem
/// etwas bleibt, sonst der davor; gibt es keinen, gilt dasselbe für den Ordner darüber (der dann
/// ja auch verschwindet).
fn keep_node(nodes: &[Node], mut n: usize, gone: impl Fn(usize) -> bool) -> Option<usize> {
    let stays = |k: usize| !entries_in(nodes, k).into_iter().all(&gone);
    if n >= nodes.len() {
        return None;
    }
    if stays(n) {
        return Some(n);
    }
    loop {
        let parent = nodes[n].parent;
        let sibling = |i: &usize| nodes[*i].parent == parent && stays(*i);
        if let Some(k) = (n + 1..nodes.len()).find(sibling).or_else(|| (0..n).rev().find(sibling)) {
            return Some(k);
        }
        n = parent?;
    }
}

/// Was ausgewählt war, über einen Neuaufbau hinweg
#[derive(Debug, Clone, PartialEq)]
pub enum Sel {
    File(usize),
    Folder(PathBuf),
}

impl Sel {
    /// Dieselbe Auswahl nach einer Umnummerierung der Einträge (`map[alt] = neu`)
    pub fn remap(self, map: &[usize]) -> Option<Sel> {
        match self {
            Sel::File(e) => map.get(e).copied().map(Sel::File),
            folder => Some(folder),
        }
    }
}

/// Ab so vielen Titeln füllen sich Ordner erst beim Aufklappen. So viele Knoten klappt eine
/// Suche dann höchstens von selbst auf.
const LAZY_FROM: usize = 5000;

/// Der Baum im Fenster. Die Knoten tragen die Einträge der Liste des Programms.
pub struct TreeView {
    pub tree: TreeCtrl,
    nodes: Vec<Node>,
    /// Beschriftung jedes Knotens, auch der noch nicht angelegten
    labels: Vec<String>,
    root: Option<TreeItemId>,
    /// Elemente im Baum; `None`: noch nicht angelegt, weil der Ordner darüber zu ist
    items: Vec<Option<TreeItemId>>,
    lazy: bool,
    /// Zahl der angelegten Elemente
    made: usize,
    of_entry: HashMap<usize, usize>,
    /// Aufgeklappte Ordner (Schlüssel), damit sie es nach einem Neuaufbau wieder sind
    open: HashSet<String>,
    /// Gerade alles aufgeklappt (Suche): dann nichts in `open` übernehmen
    all_open: bool,
    /// Ordner mit vollem Pfad beschriften statt nur mit ihrem Namen (Einstellung)
    pub full_paths: bool,
}

impl TreeView {
    pub fn new(tree: TreeCtrl) -> TreeView {
        TreeView {
            tree,
            nodes: Vec::new(),
            labels: Vec::new(),
            root: None,
            items: Vec::new(),
            lazy: false,
            made: 0,
            of_entry: HashMap::new(),
            open: HashSet::new(),
            all_open: false,
            full_paths: false,
        }
    }

    /// Ein- und zugeklappte Ordner für den nächsten Neuaufbau merken
    fn remember_open(&mut self) {
        if self.all_open {
            return;
        }
        for (n, it) in self.nodes.iter().zip(&self.items) {
            if let (Kind::Folder { key, .. }, Some(it)) = (&n.kind, it) {
                if self.tree.is_expanded(it) {
                    self.open.insert(dir_key(key));
                } else {
                    self.open.remove(&dir_key(key));
                }
            }
        }
    }

    /// Baut den Baum neu.
    /// - `entries`: Eintrag, Pfad und Beschriftung der sichtbaren Titel, in Listenreihenfolge
    /// - `roots`: hinzugefügte Ordner und ZIP-Archive (siehe `layout`)
    /// - `folder_label`: Beschriftung eines Ordners aus Name (oder vollem Pfad) und Zahl der Titel
    /// - `all_open`: alles aufklappen (Suche); danach gilt wieder, was vorher offen war
    /// - `keep`: das wieder auswählen; sonst den ersten Knoten
    pub fn rebuild(
        &mut self,
        entries: &[(usize, &Path, String)],
        roots: &[PathBuf],
        folder_label: impl Fn(&str, usize) -> String,
        all_open: bool,
        keep: Option<&Sel>,
    ) {
        self.remember_open();
        self.all_open = all_open;
        let paths: Vec<&Path> = entries.iter().map(|e| e.1).collect();
        let mut nodes = layout(&paths, roots);
        self.labels = nodes
            .iter()
            .map(|n| match &n.kind {
                Kind::File(k) => entries[*k].2.clone(),
                Kind::Folder { files, key } if self.full_paths => folder_label(&key.to_string_lossy(), *files),
                Kind::Folder { files, .. } => folder_label(&n.name, *files),
            })
            .collect();
        // Ab hier tragen die Titel die Nummern der Einträge
        for n in &mut nodes {
            if let Kind::File(k) = &mut n.kind {
                *k = entries[*k].0;
            }
        }
        self.of_entry = nodes
            .iter()
            .enumerate()
            .filter_map(|(i, n)| match n.kind {
                Kind::File(e) => Some((e, i)),
                Kind::Folder { .. } => None,
            })
            .collect();
        let t = self.tree;
        t.freeze();
        self.items.clear();
        self.root = None;
        t.delete_all_items();
        self.root = t.add_root("", None, None);
        self.items.resize_with(nodes.len(), || None);
        self.lazy = nodes.len() > LAZY_FROM;
        self.made = 0;
        self.nodes = nodes;
        self.fill(None);
        t.thaw();
        let target = keep.and_then(|k| self.find(k)).or(if self.nodes.is_empty() { None } else { Some(0) });
        if let Some(n) = target {
            self.select_node(n);
        }
    }

    /// Legt an, was direkt unter Knoten `n` steht (`None`: die oberste Ebene), und klappt auf,
    /// was vorher offen war
    fn fill(&mut self, n: Option<usize>) {
        let (first, depth) = n.map_or((0, 0), |n| (n + 1, self.nodes[n].depth + 1));
        let mut folders = Vec::new();
        let mut c = first;
        while c < self.nodes.len() && self.nodes[c].depth >= depth {
            if self.nodes[c].depth == depth {
                if self.items[c].is_some() {
                    // Schon früher gefüllt
                    return;
                }
                let Some(parent) = n.map_or(self.root.as_ref(), |n| self.items[n].as_ref()) else { return };
                let Some(it) = self.tree.append_item_with_data(parent, &self.labels[c], c, None, None) else { return };
                if matches!(self.nodes[c].kind, Kind::Folder { .. }) {
                    if self.lazy {
                        self.tree.set_item_has_children(&it, true);
                    }
                    folders.push(c);
                }
                self.items[c] = Some(it);
                self.made += 1;
            }
            c += 1;
        }
        for f in folders {
            let open = match &self.nodes[f].kind {
                _ if self.all_open => !self.lazy || self.made < LAZY_FROM,
                Kind::Folder { key, .. } => self.open.contains(&dir_key(key)),
                Kind::File(_) => false,
            };
            if open || !self.lazy {
                self.fill(Some(f));
            }
            if let (true, Some(it)) = (open, &self.items[f]) {
                self.tree.expand(it);
            }
        }
    }

    /// Der Benutzer klappt einen Ordner auf (aus dem Ereignis `on_item_expanding` aufrufen)
    pub fn expanding(&mut self, it: &TreeItemId) {
        if let Some(n) = self.node_of(it).filter(|_| self.lazy) {
            self.fill(Some(n));
        }
    }

    fn find(&self, sel: &Sel) -> Option<usize> {
        match sel {
            Sel::File(e) => self.of_entry.get(e).copied(),
            Sel::Folder(key) => {
                let k = dir_key(key);
                self.nodes.iter().position(|n| matches!(&n.kind, Kind::Folder { key, .. } if dir_key(key) == k))
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    pub fn node(&self, n: usize) -> Option<&Node> {
        self.nodes.get(n)
    }

    /// Knoten eines Elements im Baum (etwa aus einem Ereignis)
    pub fn node_of(&self, it: &TreeItemId) -> Option<usize> {
        let data = self.tree.get_custom_data_direct(it)?;
        data.downcast_ref::<usize>().copied().filter(|&n| n < self.nodes.len())
    }

    /// Knoten der Auswahl
    pub fn selected(&self) -> Option<usize> {
        self.node_of(&self.tree.get_selection()?)
    }

    /// Auswahl als `Sel`, um sie nach einem Neuaufbau wiederzufinden
    pub fn selection(&self) -> Option<Sel> {
        self.selected().map(|n| self.sel_of(n))
    }

    fn sel_of(&self, n: usize) -> Sel {
        match &self.nodes[n].kind {
            Kind::File(e) => Sel::File(*e),
            Kind::Folder { key, .. } => Sel::Folder(key.clone()),
        }
    }

    /// Der Ordner, den Sortieren bei Knoten `n` meint, mit Schlüssel und Namen: der Ordner
    /// selbst, bei einem Titel der Ordner darüber; `None` auf der obersten Ebene (ganze Liste)
    pub fn folder_of(&self, n: usize) -> Option<(PathBuf, String)> {
        let n = match self.nodes.get(n)? {
            Node { kind: Kind::File(_), parent, .. } => (*parent)?,
            _ => n,
        };
        match &self.nodes.get(n)?.kind {
            Kind::Folder { key, .. } => Some((key.clone(), self.nodes[n].name.clone())),
            Kind::File(_) => None,
        }
    }

    /// Alle Einträge unter einem Knoten (bei einem Titel nur er selbst), in Baumreihenfolge
    pub fn entries_under(&self, n: usize) -> Vec<usize> {
        entries_in(&self.nodes, n)
    }

    /// Die Auswahl, wie sie nach dem Verschwinden der Einträge sein soll, für die `gone` gilt
    /// (siehe `keep_node`)
    pub fn keep_after(&self, gone: impl Fn(usize) -> bool) -> Option<Sel> {
        keep_node(&self.nodes, self.selected()?, gone).map(|k| self.sel_of(k))
    }

    pub fn has_entry(&self, entry: usize) -> bool {
        self.of_entry.contains_key(&entry)
    }

    pub fn select_node(&mut self, n: usize) {
        if n >= self.nodes.len() {
            return;
        }
        // Noch nicht angelegte Ordner darüber von oben nach unten füllen
        let mut above: Vec<usize> = std::iter::successors(self.nodes[n].parent, |&p| self.nodes[p].parent).collect();
        while let Some(p) = above.pop() {
            self.fill(Some(p));
        }
        if let Some(it) = &self.items[n] {
            // klappt die Ordner darüber auf
            self.tree.ensure_visible(it);
            self.tree.select_item(it);
        }
    }

    /// Wählt den Titel aus (und klappt seine Ordner auf); `false`, wenn er nicht im Baum steht
    pub fn select_entry(&mut self, entry: usize) -> bool {
        match self.of_entry.get(&entry).copied() {
            Some(n) => {
                self.select_node(n);
                true
            }
            None => false,
        }
    }

    /// Beschriftung eines Titels ändern, nur wenn sie anders ist (sonst sagt NVDA sie neu an)
    pub fn set_label(&mut self, entry: usize, text: &str) {
        let Some(&n) = self.of_entry.get(&entry) else { return };
        if self.labels[n] != text {
            self.labels[n] = text.to_string();
            if let Some(it) = &self.items[n] {
                self.tree.set_item_text(it, text);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(nodes: &[Node]) -> Vec<String> {
        nodes
            .iter()
            .map(|n| match &n.kind {
                Kind::File(i) => format!("{}#{i}", "  ".repeat(n.depth)),
                Kind::Folder { files, .. } => format!("{}{} ({files})", "  ".repeat(n.depth), n.name),
            })
            .collect()
    }

    fn paths(v: &[&'static str]) -> Vec<&'static Path> {
        v.iter().map(|s| Path::new(*s)).collect()
    }

    fn roots(v: &[&str]) -> Vec<PathBuf> {
        v.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn an_added_folder_is_its_own_node_even_alone() {
        let p = paths(&[
            r"C:\Musik\MIDI\a.mid",
            r"C:\Musik\MIDI\Klassik\b.mid",
            r"C:\Musik\MIDI\c.mid",
            r"C:\Musik\MIDI\Pop\d.mid",
            r"C:\Musik\MIDI\Klassik\e.mid",
        ]);
        let r = roots(&[r"C:\Musik\MIDI\"]);
        let l = layout(&p, &r);
        assert_eq!(names(&l), ["MIDI (5)", "  #0", "  Klassik (2)", "    #1", "    #4", "  #2", "  Pop (1)", "    #3"]);
        assert_eq!(l[0].kind, Kind::Folder { key: PathBuf::from(r"C:\Musik\MIDI"), files: 5 });
        assert_eq!(order(&p, &r), [0, 1, 4, 2, 3]);
        assert_eq!(l[3].parent, Some(2));
        assert_eq!(l[5].parent, Some(0));
        // In Baumreihenfolge gebracht bleibt alles, wie es ist
        let again: Vec<&Path> = order(&p, &r).into_iter().map(|i| p[i]).collect();
        assert_eq!(order(&again, &r), [0, 1, 2, 3, 4]);
    }

    #[test]
    fn single_files_stay_on_top() {
        let p = paths(&[r"D:\x\1.mid", r"C:\M\a.mid", r"D:\x\2.mid", r"C:\M\Sub\b.mid"]);
        assert_eq!(names(&layout(&p, &[])), ["#0", "#1", "#2", "#3"]);
        // Einzelne Titel und ein Ordner gemischt, in der Reihenfolge des ersten Auftretens
        assert_eq!(names(&layout(&p, &roots(&[r"c:\m"]))), ["#0", "m (2)", "  #1", "  Sub (1)", "    #3", "#2"]);
    }

    #[test]
    fn below_a_root_single_subfolders_are_merged_with_their_name_only() {
        let p = paths(&[r"C:\A\B\C\1.mid", r"D:\Lieder\2.mid", r"C:\A\B\C\3.mid", r"\\Server\Freigabe\M\4.mid"]);
        let r = roots(&[r"C:\A", r"D:\Lieder", r"\\Server\Freigabe\M"]);
        let l = layout(&p, &r);
        assert_eq!(names(&l), ["A (2)", "  C (2)", "    #0", "    #2", "Lieder (1)", "  #1", "M (1)", "  #3"]);
        assert_eq!(l[1].kind, Kind::Folder { key: PathBuf::from(r"C:\A\B\C"), files: 2 });
    }

    #[test]
    fn same_names_on_one_level_get_a_hint() {
        let p = paths(&[r"C:\U\Music\Midis\1.mid", r"C:\U\Desktop\Midis\2.mid", r"C:\R\A\Sub\3.mid", r"C:\R\B\Sub\4.mid"]);
        let r = roots(&[r"C:\U\Music\Midis", r"C:\U\Desktop\midis", r"C:\R"]);
        assert_eq!(
            names(&layout(&p, &r)),
            ["Midis (Music) (1)", "  #0", "midis (Desktop) (1)", "  #1", "R (2)", "  Sub (A) (1)", "    #2", "  Sub (B) (1)", "    #3"]
        );
        // Gleicher Ordner darüber: weiter oben unterscheiden
        let p = paths(&[r"C:\A\Music\Midis\1.mid", r"D:\B\Music\Midis\2.mid"]);
        let r = roots(&[r"C:\A\Music\Midis", r"D:\B\Music\Midis"]);
        assert_eq!(names(&layout(&p, &r)), ["Midis (A) (1)", "  #0", "Midis (B) (1)", "  #1"]);
    }

    #[test]
    fn zip_archives_are_roots_and_case_does_not_split() {
        let p = paths(&[r"E:\m\Pack.zip\1.mid", r"E:\m\Pack.zip\Sub\2.mid", r"E:\M\pack.zip\3.mid", r"E:\m\4.mid"]);
        let l = layout(&p, &roots(&[r"E:\m\Pack.zip"]));
        assert_eq!(names(&l), ["Pack.zip (3)", "  #0", "  Sub (1)", "    #1", "  #2", "#3"]);
        // Ein Ordner mit ZIP darin: das Archiv ist ein Unterordner
        let l = layout(&p, &roots(&[r"E:\m"]));
        assert_eq!(names(&l), ["m (4)", "  Pack.zip (3)", "    #0", "    Sub (1)", "      #1", "    #2", "  #3"]);
    }

    #[test]
    fn the_outer_root_counts_and_unused_roots_go() {
        let p = paths(&[r"C:\M\Midis\1.mid", r"C:\M\2.mid"]);
        let mut r = roots(&[r"C:\M\Midis", r"C:\Leer", r"C:\M", r"c:\m\"]);
        assert_eq!(names(&layout(&p, &r)), ["M (2)", "  Midis (1)", "    #0", "  #1"]);
        prune_roots(&mut r, &p);
        assert_eq!(r, roots(&[r"C:\M"]));
        add_root(&mut r, Path::new(r"c:\m\"));
        add_root(&mut r, Path::new(r"C:\Neu\"));
        assert_eq!(r, roots(&[r"C:\M", r"C:\Neu"]));
    }

    #[test]
    fn roots_of_old_lists_are_guessed() {
        // Ein Ordner (auch mit Titeln direkt darin und Unterordnern)
        let p = paths(&[r"C:\U\Music\Coll\1.mod", r"C:\U\Music\Media\M\mods\2.mod", r"C:\U\Music\3.mod"]);
        assert_eq!(infer_roots(&p), roots(&[r"C:\U\Music"]));
        // Mehrere Laufwerke: je Laufwerk der Ordner, der sich verzweigt oder Titel hat
        let p = paths(&[r"C:\A\B\1.mid", r"D:\X\2.mid", r"D:\Y\3.mid"]);
        assert_eq!(infer_roots(&p), roots(&[r"C:\A\B", r"D:\"]));
        assert!(infer_roots(&[]).is_empty());
    }

    #[test]
    fn empty_list_gives_an_empty_tree() {
        assert!(layout(&[], &[]).is_empty());
    }

    #[test]
    fn names_compare_like_the_explorer() {
        use std::cmp::Ordering::*;
        assert_eq!(natural_cmp("Lied 2", "Lied 10"), Less);
        assert_eq!(natural_cmp("lied 02", "Lied 2"), Equal);
        assert_eq!(natural_cmp("Äpfel", "Birne"), Less);
        assert_eq!(natural_cmp("Straße", "strasse"), Equal);
        assert_eq!(natural_cmp("abc", "ab"), Greater);
        assert_eq!(natural_cmp("Zebra", "apfel"), Greater);
        assert_eq!(natural_cmp("track9", "track10b"), Less);
    }

    /// Schlüssel aus dem Dateinamen
    fn by_name<'a>(p: &'a [&'a Path]) -> impl Fn(usize) -> Option<SortKey> + 'a {
        move |i| p[i].file_name().map(|f| SortKey::Text(f.to_string_lossy().into_owned()))
    }

    fn sorted_names(p: &[&Path], r: &[PathBuf], order: &[usize]) -> Vec<String> {
        let again: Vec<&Path> = order.iter().map(|&i| p[i]).collect();
        let l = layout(&again, r);
        names(&l)
            .into_iter()
            .zip(&l)
            .map(|(s, n)| match n.kind {
                // Titel mit ihrem Dateinamen statt der Nummer
                Kind::File(i) => format!("{}{}", "  ".repeat(n.depth), again[i].file_name().unwrap().to_string_lossy()),
                Kind::Folder { .. } => s,
            })
            .collect()
    }

    #[test]
    fn sorting_the_whole_list_puts_folders_first_on_every_level() {
        let p = paths(&[
            r"C:\M\z10.mid",
            r"C:\M\Pop\b.mid",
            r"C:\M\z2.mid",
            r"C:\M\Klassik\y.mid",
            r"C:\M\Klassik\x.mid",
            r"D:\einzeln.mid",
            r"C:\M\a.mid",
        ]);
        let r = roots(&[r"C:\M"]);
        let up = sort(&p, &r, None, by_name(&p), FolderKey::Name, false);
        assert_eq!(sorted_names(&p, &r, &up), ["M (6)", "  Klassik (2)", "    x.mid", "    y.mid", "  Pop (1)", "    b.mid", "  a.mid", "  z2.mid", "  z10.mid", "einzeln.mid"]);
        let down = sort(&p, &r, None, by_name(&p), FolderKey::Name, true);
        assert_eq!(sorted_names(&p, &r, &down), ["M (6)", "  Pop (1)", "    b.mid", "  Klassik (2)", "    y.mid", "    x.mid", "  z10.mid", "  z2.mid", "  a.mid", "einzeln.mid"]);
        // Es kommt jeder Titel genau einmal vor
        let mut all = down.clone();
        all.sort();
        assert_eq!(all, (0..p.len()).collect::<Vec<_>>());
    }

    #[test]
    fn sorting_one_folder_leaves_the_rest_alone() {
        let p = paths(&[r"C:\M\z.mid", r"C:\M\K\d.mid", r"C:\M\K\c.mid", r"C:\M\P\f.mid", r"C:\M\P\e.mid", r"C:\M\a.mid"]);
        let r = roots(&[r"C:\M"]);
        // Groß- und Kleinschreibung und ein „\“ am Ende spielen keine Rolle
        let o = sort(&p, &r, Some(Path::new(r"c:\m\k\")), by_name(&p), FolderKey::Name, false);
        assert_eq!(sorted_names(&p, &r, &o), ["M (6)", "  z.mid", "  K (2)", "    c.mid", "    d.mid", "  P (2)", "    f.mid", "    e.mid", "  a.mid"]);
        // Ein Ordner, den es nicht gibt: nichts ändert sich
        assert_eq!(sort(&p, &r, Some(Path::new(r"C:\X")), by_name(&p), FolderKey::Name, false), order(&p, &r));
    }

    #[test]
    fn unknown_values_go_last_and_folders_use_newest_or_total() {
        let p = paths(&[r"C:\M\A\1.mid", r"C:\M\A\2.mid", r"C:\M\B\3.mid", r"C:\M\4.mid", r"C:\M\5.mid"]);
        let r = roots(&[r"C:\M"]);
        // Werte je Titel; 4 ist unbekannt
        let v = [Some(10.0), Some(50.0), Some(30.0), None, Some(20.0)];
        let key = |i: usize| v[i].map(SortKey::Num);
        // Neuester zuerst: A (50) vor B (30); Titel 5 vor dem unbekannten 4
        let o = sort(&p, &r, None, key, FolderKey::Max, true);
        assert_eq!(sorted_names(&p, &r, &o), ["M (5)", "  A (2)", "    2.mid", "    1.mid", "  B (1)", "    3.mid", "  5.mid", "  4.mid"]);
        // Summe aufsteigend: B (30) vor A (60)
        let o = sort(&p, &r, None, key, FolderKey::Sum, false);
        assert_eq!(sorted_names(&p, &r, &o), ["M (5)", "  B (1)", "    3.mid", "  A (2)", "    1.mid", "    2.mid", "  5.mid", "  4.mid"]);
    }

    #[test]
    fn selection_moves_to_a_neighbour_that_stays() {
        let p = paths(&[r"C:\M\a.mid", r"C:\M\K\b.mid", r"C:\M\c.mid", r"C:\M\P\d.mid", r"C:\M\K\e.mid"]);
        let l = layout(&p, &roots(&[r"C:\M\K", r"C:\M\P"]));
        // 0:#0  1:K(#1,#4)  2:#1  3:#4  4:#2  5:P(#3)  6:#3
        assert_eq!(names(&l), ["#0", "K (2)", "  #1", "  #4", "#2", "P (1)", "  #3"]);
        assert_eq!(keep_node(&l, 2, |e| e == 0), Some(2), "nichts Eigenes weg: bleibt");
        assert_eq!(keep_node(&l, 2, |e| e == 1), Some(3), "nächster Titel im Ordner");
        assert_eq!(keep_node(&l, 3, |e| e == 4), Some(2), "letzter im Ordner: der davor");
        assert_eq!(keep_node(&l, 1, |e| e == 1 || e == 4), Some(4), "Ordner weg: nächster Nachbar");
        assert_eq!(keep_node(&l, 6, |e| e == 3), Some(4), "einziger Titel: Nachbar des Ordners");
        assert_eq!(keep_node(&l, 5, |e| e == 3 || e == 2), Some(1), "Nachbarn, die auch gehen, zählen nicht");
        assert_eq!(keep_node(&l, 0, |_| true), None);
        assert_eq!(keep_node(&l, 99, |_| false), None);
    }
}
