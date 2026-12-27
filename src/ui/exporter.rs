//! Exportdialog (WAV, FLAC, MP3, auch ganze Ordner) und Fortschrittsfenster. Der Export läuft
//! im Hintergrund weiter; das Fortschrittsfenster lässt sich ausblenden.

use super::extras::add_buttons;
use super::*;
use crate::export::{self as ex, BatchMsg, ExportSettings, Format, Options};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

const RATES: [u32; 3] = [44100, 48000, 96000];

/// Fortschrittsfenster (nicht modal: das Hauptfenster bleibt bedienbar)
struct ProgressWin {
    dlg: Dialog,
    text: StaticText,
    gauge: Gauge,
    shown: String,
}

pub(super) struct ExportRun {
    rx: Receiver<BatchMsg>,
    cancel: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    names: Vec<String>,
    progress: f64,
    done: usize,
    files: usize,
    errors: Vec<String>,
    started: Instant,
    folder: PathBuf,
    win: ProgressWin,
}

fn titles(n: usize) -> String {
    if n == 1 {
        t("1 Titel").to_string()
    } else {
        tf!("{} Titel", n)
    }
}

impl App {
    /// Was sich exportieren lässt: Beschriftung und Titel
    fn export_choices(&self) -> Vec<(String, Vec<usize>)> {
        let mut v = Vec::new();
        if let Some(n) = self.ptree.selected() {
            let list = self.ptree.entries_under(n);
            let label = match self.ptree.node(n) {
                Some(x) if matches!(x.kind, playtree::Kind::Folder { .. }) => tf!("Ausgewählter Ordner: {}, {}", x.name, titles(list.len())),
                _ => tf!("Ausgewählter Titel: {}", list.first().map(|&i| self.p.entries[i].display_title()).unwrap_or_default()),
            };
            v.push((label, list));
        }
        if let Some(c) = self.p.loaded().filter(|&c| !v.iter().any(|(_, l)| *l == [c])) {
            v.push((tf!("Laufender Titel: {}", self.p.entries[c].display_title()), vec![c]));
        }
        let there = |fav: bool| -> Vec<usize> {
            (0..self.p.entries.len()).filter(|&i| !self.p.entries[i].missing && (!fav || self.p.entries[i].favorite)).collect()
        };
        let (all, fav) = (there(false), there(true));
        if !fav.is_empty() {
            v.push((tf!("Favoriten, {}", titles(fav.len())), fav));
        }
        if !all.is_empty() {
            v.push((tf!("Ganze Titelliste, {}", titles(all.len())), all));
        }
        v.retain(|(_, l)| !l.is_empty());
        v
    }
}

/// Datei, Als Audio speichern … (Strg+Umschalt+S)
pub(super) fn export_dialog(rc: &AppRc, frame: Frame) {
    // Läuft schon ein Export: dessen Fortschritt zeigen
    if with(rc, |a| a.export.as_ref().map(|e| e.win.reveal()).is_some()).unwrap_or(false) {
        return;
    }
    let Ok((es, choices)) = rc.try_borrow().map(|a| (a.p.settings.export.clone(), a.export_choices())) else { return };
    if choices.is_empty() {
        with(rc, |a| a.message(t("Die Titelliste ist leer."), true));
        return;
    }
    let dlg = Dialog::builder(&frame, t("Als Audio speichern")).with_style(DialogStyle::DefaultDialogStyle | DialogStyle::ResizeBorder).build();
    let dip = |v: i32| dlg.from_dip_int(v);
    let root = BoxSizer::builder(Orientation::Vertical).build();
    let grid = FlexGridSizer::builder(0, 2).with_hgap(dip(8)).with_vgap(dip(6)).build();
    grid.add_growable_col(1, 1);
    let choice = |label: &str, items: Vec<String>, selected: usize| {
        let l = StaticText::builder(&dlg).with_label(label).build();
        let c = Choice::builder(&dlg).build();
        for i in &items {
            c.append(i);
        }
        c.set_selection(selected as u32);
        c.set_accessibility_label(plain(label).trim_end_matches(':'));
        grid.add(&l, 0, SizerFlag::AlignCenterVertical, 0);
        grid.add(&c, 1, SizerFlag::Expand, 0);
        c
    };
    let what = choice(t("&Was:"), choices.iter().map(|(l, _)| l.clone()).collect(), 0);
    let format = choice(
        t("&Format:"),
        Format::ALL.iter().map(|f| t(f.label()).to_string()).collect(),
        Format::ALL.iter().position(|&f| f == es.format).unwrap_or(0),
    );
    let rate = choice(
        t("Abtast&rate:"),
        RATES.iter().map(|r| format!("{r} Hz")).collect(),
        RATES.iter().position(|&r| r == es.sample_rate).unwrap_or(0),
    );
    root.add_sizer(&grid, 0, SizerFlag::Expand | SizerFlag::All, dip(10));

    let check = |label: &str, on: bool| {
        let c = CheckBox::builder(&dlg).with_label(label).build();
        c.set_value(on);
        root.add(&c, 0, SizerFlag::Left | SizerFlag::Right | SizerFlag::Bottom, dip(10));
        c
    };
    let sound = check(t("&Klangeinstellungen des Players anwenden (sonst Originalklang)"), es.sound);
    let subsongs = check(t("Jedes &Unterlied als eigene Datei"), es.subsongs);
    let folders = check(t("Unter&ordner wie in der Titelliste anlegen"), es.folders);
    let overwrite = check(t("&Vorhandene Dateien überschreiben"), es.overwrite);

    let frow = BoxSizer::builder(Orientation::Horizontal).build();
    let l_folder = StaticText::builder(&dlg).with_label(t("&Zielordner:")).build();
    let folder = TextCtrl::builder(&dlg).with_value(&es.folder.as_ref().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()).build();
    folder.set_accessibility_label(t("Zielordner"));
    folder.set_min_size(Size::new(dip(320), -1));
    let browse = Button::builder(&dlg).with_label(t("&Durchsuchen …")).build();
    frow.add(&l_folder, 0, SizerFlag::AlignCenterVertical | SizerFlag::Right, dip(8));
    frow.add(&folder, 1, SizerFlag::AlignCenterVertical | SizerFlag::Right, dip(8));
    frow.add(&browse, 0, SizerFlag::AlignCenterVertical, 0);
    root.add_sizer(&frow, 0, SizerFlag::Expand | SizerFlag::Left | SizerFlag::Right, dip(10));
    let hint = StaticText::builder(&dlg)
        .with_label(t("Die Lautstärke des Players und stummgeschaltete Kanäle gelten hier nicht. MP3 geht bis 48000 Hz."))
        .build();
    hint.wrap(dip(520));
    root.add(&hint, 0, SizerFlag::All, dip(10));
    let ok = add_buttons(&dlg, &root, t("&Speichern"));

    browse.on_click(move |_| {
        let dd = DirDialog::builder(&dlg, t("Zielordner für die Audiodateien"), &folder.get_value()).build();
        if dd.show_modal() == ID_OK {
            if let Some(p) = dd.get_path() {
                folder.set_value(&p);
            }
        }
    });
    ok.on_click(move |_| {
        if folder.get_value().trim().is_empty() {
            a11y::announce(dlg.get_handle(), t("Bitte einen Zielordner angeben."));
            folder.set_focus();
        } else {
            dlg.end_modal(ID_OK);
        }
    });
    dlg.set_sizer_and_fit(root, true);
    dlg.centre();
    what.set_focus();
    let go = dlg.show_modal() == ID_OK;
    let picked = what.get_selection().unwrap_or(0) as usize % choices.len();
    let target = folder.get_value().trim().to_string();
    let new = ExportSettings {
        format: Format::ALL[format.get_selection().unwrap_or(0) as usize % Format::ALL.len()],
        sample_rate: RATES[rate.get_selection().unwrap_or(0) as usize % RATES.len()],
        sound: sound.is_checked(),
        subsongs: subsongs.is_checked(),
        folders: folders.is_checked(),
        overwrite: overwrite.is_checked(),
        folder: Some(target).filter(|s| !s.is_empty()).map(PathBuf::from),
    };
    dlg.destroy();
    if go {
        with(rc, |a| {
            a.p.settings.export = new.clone();
            a.p.mark_dirty();
            a.start_export(&choices[picked].1, &new, frame);
        });
    }
}

impl ProgressWin {
    fn new(frame: Frame, cancel: Arc<AtomicBool>, first: String) -> ProgressWin {
        let dlg = Dialog::builder(&frame, t("Audio wird gespeichert")).with_style(DialogStyle::DefaultDialogStyle).build();
        let dip = |v: i32| dlg.from_dip_int(v);
        let text = StaticText::builder(&dlg).with_label(&first).build();
        text.set_min_size(Size::new(dip(440), -1));
        let label = StaticText::builder(&dlg).with_label(t("&Fortschritt:")).build();
        let gauge = Gauge::builder(&dlg).build();
        gauge.set_range(1000);
        gauge.set_accessibility_label(t("Fortschritt"));
        // Escape blendet nur aus; abgebrochen wird ausschließlich mit der Schaltfläche
        let hide = Button::builder(&dlg).with_id(ID_CANCEL).with_label(t("Im &Hintergrund weiterarbeiten")).build();
        let stop = Button::builder(&dlg).with_label(t("Speichern &abbrechen")).build();
        hide.on_click(move |_| dlg.show(false));
        stop.on_click(move |_| {
            cancel.store(true, Ordering::Relaxed);
            text.set_label(t("Wird abgebrochen …"));
            a11y::announce(dlg.get_handle(), t("Wird abgebrochen …"));
        });
        dlg.on_close(move |e| {
            if let WindowEventData::General(ev) = &e {
                if ev.can_veto() {
                    ev.veto();
                }
            }
            dlg.show(false);
        });
        let root = BoxSizer::builder(Orientation::Vertical).build();
        root.add(&text, 0, SizerFlag::Expand | SizerFlag::All, dip(10));
        root.add(&label, 0, SizerFlag::Left | SizerFlag::Right, dip(10));
        root.add(&gauge, 0, SizerFlag::Expand | SizerFlag::All, dip(10));
        let row = BoxSizer::builder(Orientation::Horizontal).build();
        row.add_stretch_spacer(1);
        row.add(&hide, 0, SizerFlag::Right, dip(6));
        row.add(&stop, 0, SizerFlag::empty(), 0);
        root.add_sizer(&row, 0, SizerFlag::Expand | SizerFlag::Left | SizerFlag::Right | SizerFlag::Bottom, dip(10));
        dlg.set_sizer_and_fit(root, true);
        dlg.centre();
        dlg.show(true);
        hide.set_focus();
        ProgressWin { dlg, text, gauge, shown: first }
    }

    /// Wieder einblenden (Menüpunkt während eines Exports)
    fn reveal(&self) {
        self.dlg.show(true);
        self.dlg.raise();
        self.dlg.set_focus();
    }

    fn update(&mut self, progress: f64, text: String) {
        self.gauge.set_value((progress * 1000.0).round().clamp(0.0, 1000.0) as i32);
        if text != self.shown {
            self.text.set_label(&text);
            self.shown = text;
        }
    }
}

impl App {
    fn start_export(&mut self, list: &[usize], es: &ExportSettings, frame: Frame) {
        let Some(folder) = es.folder.clone() else { return };
        let mut sound = self.p.settings.clone();
        if !es.sound {
            sound.apply_profile(Profile::Original);
        }
        // Die Titelliste kann sich geändert haben, während der Dialog offen war
        let paths: Vec<PathBuf> = list.iter().filter_map(|&i| self.p.entries.get(i)).map(|e| e.path.clone()).collect();
        let normalize = sound.normalize;
        let jobs = ex::jobs(&paths, &self.p.roots, es, &folder, |p| if normalize { self.p.known_loudness(p) } else { None });
        let names: Vec<String> = paths.iter().map(|p| p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()).collect();
        let opts = Options { format: es.format, sample_rate: es.sample_rate, subsongs: es.subsongs, overwrite: es.overwrite, sound };
        let (tx, rx) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let thread = std::thread::Builder::new()
            .name("export".into())
            .spawn(move || {
                ex::run_batch(jobs, opts, stop, move |m| {
                    let _ = tx.send(m);
                })
            })
            .ok();
        let text = tf!("Speichern von {} gestartet.", titles(names.len()));
        let win = ProgressWin::new(frame, cancel.clone(), text.clone());
        self.export =
            Some(ExportRun { rx, cancel, thread, names, progress: 0.0, done: 0, files: 0, errors: Vec::new(), started: Instant::now(), folder, win });
        self.message(&text, true);
    }

    /// Zeitgeber: Fortschritt übernehmen, am Ende das Ergebnis melden
    pub(super) fn export_tick(&mut self) {
        let Some(run) = self.export.as_mut() else { return };
        let mut finished = false;
        while let Ok(m) = run.rx.try_recv() {
            match m {
                BatchMsg::Progress(p, done) => (run.progress, run.done) = (p, done),
                BatchMsg::Done(_, Ok(files)) => run.files += files.len(),
                BatchMsg::Done(_, Err(e)) if e == ex::CANCELLED => {}
                BatchMsg::Done(i, Err(e)) => run.errors.push(format!("{}: {e}", run.names.get(i).cloned().unwrap_or_default())),
                BatchMsg::Finished => finished = true,
            }
        }
        let cancelled = run.cancel.load(Ordering::Relaxed);
        if !finished {
            let percent = (run.progress * 100.0).floor() as u32;
            let text = if cancelled {
                t("Wird abgebrochen …").to_string()
            } else {
                tf!("{} von {} fertig, insgesamt {} %.", run.done, titles(run.names.len()), percent)
            };
            run.win.update(run.progress, text);
            return;
        }
        let Some(mut run) = self.export.take() else { return };
        if let Some(th) = run.thread.take() {
            let _ = th.join();
        }
        run.win.dlg.destroy();
        let files = if run.files == 1 { t("1 Datei").to_string() } else { tf!("{} Dateien", run.files) };
        let folder = run.folder.display();
        let mut text = if cancelled {
            tf!("Abgebrochen. {} gespeichert in {}.", files, folder)
        } else {
            tf!("Fertig: {} gespeichert in {}, Dauer {}.", files, folder, speak_time(run.started.elapsed().as_secs_f64()))
        };
        if !run.errors.is_empty() {
            text += &tf!(" Nicht gespeichert: {}, siehe Bericht.", titles(run.errors.len()));
            self.export_report = Some(tf!("Diese Titel konnten nicht gespeichert werden:\n\n{}", run.errors.join("\n")));
            self.w.frame.post_menu_command(ID_EXPORT_REPORT);
        }
        self.message(&text, true);
    }
}

/// Nach dem Ende: Fehlerliste zeigen (ohne gehaltene Sperre)
pub(super) fn show_report(rc: &AppRc, frame: Frame) {
    if let Some(text) = with(rc, |a| a.export_report.take()).flatten() {
        message_box(frame, &text, t("Bericht"));
    }
}

/// Beim Beenden: laufenden Export abbrechen? (`false`: das Fenster bleibt offen)
pub(super) fn confirm_stop(rc: &AppRc, frame: Frame) -> bool {
    if rc.try_borrow().is_ok_and(|a| a.export.is_none()) {
        return true;
    }
    if !ask_yes_no(frame, t("Es werden noch Audiodateien gespeichert. Abbrechen und den MOD Player beenden?"), "MOD Player") {
        return false;
    }
    // Der Export kann inzwischen fertig sein. Sonst kurz warten, damit halbfertige Dateien
    // noch aufgeräumt werden.
    if let Some(run) = with(rc, |a| a.export.take()).flatten() {
        run.cancel.store(true, Ordering::Relaxed);
        let t0 = Instant::now();
        while run.thread.as_ref().is_some_and(|t| !t.is_finished()) && t0.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
        }
        run.win.dlg.destroy();
    }
    true
}
