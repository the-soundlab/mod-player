//! Ausgabegerät, Unterlieder, Kanäle stumm oder solo, Favoriten und „Als Nächstes spielen“

use super::*;

/// Auswahl aus einer Liste mit OK (Eingabetaste) und Abbrechen
fn pick(frame: Frame, title: &str, label: &str, items: &[String], selected: usize) -> Option<usize> {
    let dlg = Dialog::builder(&frame, title).build();
    let dip = |v: i32| dlg.from_dip_int(v);
    let root = BoxSizer::builder(Orientation::Vertical).build();
    let l = StaticText::builder(&dlg).with_label(label).build();
    root.add(&l, 0, SizerFlag::Left | SizerFlag::Right | SizerFlag::Top, dip(10));
    let list = ListBox::builder(&dlg).build();
    list.append_items(&items.iter().map(|s| s.as_str()).collect::<Vec<_>>());
    list.set_accessibility_label(&plain(label).trim_end_matches(':').to_string());
    list.set_min_size(Size::new(dip(420), dip(200)));
    list.set_selection(selected.min(items.len().saturating_sub(1)) as u32, true);
    root.add(&list, 1, SizerFlag::Expand | SizerFlag::All, dip(10));
    add_ok_cancel(&dlg, &root);
    list.on_item_double_clicked(move |_| dlg.end_modal(ID_OK));
    dlg.set_sizer_and_fit(root, true);
    dlg.centre();
    list.set_focus();
    let res = dlg.show_modal();
    let sel = list.get_selection().map(|s| s as usize);
    dlg.destroy();
    sel.filter(|_| res == ID_OK)
}

/// Knöpfe OK (Vorgabe) und Abbrechen unten anfügen
fn add_ok_cancel(dlg: &Dialog, root: &BoxSizer) {
    let ok = add_buttons(dlg, root, "OK");
    let dlg = *dlg;
    ok.on_click(move |_| dlg.end_modal(ID_OK));
}

/// Vorgabeknopf mit eigener Beschriftung und Abbrechen; was der Vorgabeknopf tut, legt der
/// Aufrufer fest
pub(super) fn add_buttons(dlg: &Dialog, root: &BoxSizer, label: &str) -> Button {
    let dip = |v: i32| dlg.from_dip_int(v);
    let row = BoxSizer::builder(Orientation::Horizontal).build();
    let ok = Button::builder(dlg).with_label(label).build();
    let cancel = Button::builder(dlg).with_id(ID_CANCEL).with_label(t(if label == "OK" { "Abbrechen" } else { "Schließen" })).build();
    ok.set_default();
    row.add_stretch_spacer(1);
    row.add(&ok, 0, SizerFlag::Right, dip(6));
    row.add(&cancel, 0, SizerFlag::empty(), 0);
    root.add_sizer(&row, 0, SizerFlag::Expand | SizerFlag::All, dip(10));
    ok
}

// ---------- Ausgabegerät ----------

pub(super) fn device_dialog(rc: &AppRc, frame: Frame) {
    let Ok(wanted) = rc.try_borrow().map(|a| a.p.settings.audio_device.clone()) else { return };
    let mut names = crate::audio::output_devices();
    let mut items = vec![t("Standardgerät von Windows").to_string()];
    items.extend(names.iter().cloned());
    // Ein gewähltes, gerade nicht angeschlossenes Gerät bleibt wählbar
    if !wanted.is_empty() && !names.contains(&wanted) {
        items.push(tf!("{} (nicht angeschlossen)", wanted));
        names.push(wanted.clone());
    }
    let selected = names.iter().position(|n| *n == wanted).map_or(0, |i| i + 1);
    let Some(i) = pick(frame, t("Ausgabegerät"), t("&Ausgabegerät:"), &items, selected) else { return };
    let name = if i == 0 { String::new() } else { names[i - 1].clone() };
    with(rc, |a| {
        if name != wanted {
            a.p.set_device(&name);
        }
        a.message(&tf!("Ausgabegerät: {}", items[i]), true);
    });
}

// ---------- Unterlieder ----------

/// Name eines Unterlieds für Liste und Ansage
fn subsong_text(names: &[String], i: i32) -> String {
    match names.get(i as usize).filter(|n| !n.is_empty()) {
        Some(n) => tf!("Unterlied {}, {}", i + 1, n),
        None => tf!("Unterlied {}", i + 1),
    }
}

pub(super) fn subsong_dialog(rc: &AppRc, frame: Frame) {
    let Ok(now) = rc.try_borrow().map(|a| a.p.now.as_ref().map(|n| (n.path.clone(), n.subsongs, n.subsong, n.subsong_names.clone()))) else { return };
    let Some((path, count, current, names)) = now.filter(|n| n.1 > 1) else {
        with(rc, |a| a.no_subsongs());
        return;
    };
    // Dauer jedes Unterlieds aus einer eigenen Kopie ohne Samples, die Wiedergabe läuft weiter
    let mut copy = crate::archive::read(&path).ok().and_then(|d| openmpt::Module::load(&d, true).ok());
    let items: Vec<String> = (0..count)
        .map(|i| {
            let mut text = subsong_text(&names, i);
            if let Some(m) = copy.as_mut().filter(|_| count <= 200) {
                if m.select_subsong(i) {
                    text += &format!(", {}", fmt_time(m.duration()));
                }
            }
            text
        })
        .collect();
    if let Some(i) = pick(frame, t("Unterlied wählen"), t("&Unterlieder:"), &items, current as usize) {
        with(rc, |a| a.play_subsong(i as i32, true));
    }
}

impl App {
    fn no_subsongs(&mut self) {
        let text = if self.p.is_loaded() { t("Dieser Titel hat keine Unterlieder.") } else { t("Es läuft kein Titel.") };
        self.message(text, true);
    }

    pub(super) fn play_subsong(&mut self, i: i32, announce: bool) {
        if !self.p.select_subsong(i) {
            return;
        }
        self.show_now_playing();
        if announce {
            let text = self.p.now.as_ref().map(|n| tf!("{} von {}", subsong_text(&n.subsong_names, i), n.subsongs)).unwrap_or_default();
            self.message(&text, true);
        }
    }

    /// Nächstes (`1`) oder voriges (`-1`) Unterlied, am Ende wieder von vorn
    pub(super) fn step_subsong(&mut self, delta: i32) {
        match self.p.now.as_ref().map(|n| (n.subsong, n.subsongs)) {
            Some((cur, n)) if n > 1 => self.play_subsong((cur + delta).rem_euclid(n), true),
            _ => self.no_subsongs(),
        }
    }

    /// Am Ende eines Unterlieds das nächste spielen, wenn das gewünscht ist
    pub(super) fn next_subsong_at_end(&mut self) -> bool {
        match self.p.now.as_ref().map(|n| (n.subsong, n.subsongs)) {
            Some((cur, n)) if self.p.settings.subsongs_all && cur + 1 < n => {
                self.play_subsong(cur + 1, true);
                true
            }
            _ => false,
        }
    }

    /// Angabe für Infofeld und Ansage, zum Beispiel „2 von 3, Finale“
    pub(super) fn subsong_info(&self) -> String {
        match &self.p.now {
            Some(n) if n.subsongs > 1 => {
                let name = n.subsong_names.get(n.subsong as usize).filter(|s| !s.is_empty()).map(|s| format!(", {s}")).unwrap_or_default();
                tf!("{} von {}", n.subsong + 1, n.subsongs) + &name
            }
            _ => String::new(),
        }
    }

    // ---------- Favoriten und Warteschlange ----------

    /// Titel des ausgewählten Knotens, bei einem Ordner alle darin
    fn selected_entries(&mut self) -> Vec<usize> {
        let list = self.ptree.selected().map(|n| self.ptree.entries_under(n)).unwrap_or_default();
        if list.is_empty() {
            self.message(t("Kein Titel ausgewählt."), true);
        }
        list
    }

    pub(super) fn toggle_favorite(&mut self) {
        let list = self.selected_entries();
        let Some(&first) = list.first() else { return };
        let on = self.p.toggle_favorite(&list);
        let name = self.p.entries[first].display_title().to_string();
        let text = match (list.len(), on) {
            (1, true) => tf!("„{}“ ist jetzt ein Favorit.", name),
            (1, false) => tf!("„{}“ ist kein Favorit mehr.", name),
            (n, true) => tf!("{} Titel sind jetzt Favoriten.", n),
            (n, false) => tf!("{} Titel sind keine Favoriten mehr.", n),
        };
        if self.p.settings.only_favorites && !on {
            self.refresh_view();
        }
        self.refresh_changed_rows();
        self.message(&text, true);
    }

    pub(super) fn toggle_only_favorites(&mut self) {
        let on = !self.p.settings.only_favorites;
        self.p.settings.only_favorites = on;
        self.p.mark_dirty();
        self.m.only_favorites.check(on);
        self.refresh_view();
        let text = match (on, self.view.len()) {
            (true, 0) => t("Nur Favoriten: noch keine da. Strg+D macht den ausgewählten Titel zum Favoriten.").to_string(),
            (true, 1) => t("Nur Favoriten, 1 Titel").to_string(),
            (true, n) => tf!("Nur Favoriten, {} Titel", n),
            (false, _) => t("Alle Titel").to_string(),
        };
        self.message(&text, true);
    }

    pub(super) fn toggle_queue(&mut self) {
        let list = self.selected_entries();
        let Some(&first) = list.first() else { return };
        let on = self.p.toggle_queue(&list);
        let e = &self.p.entries[first];
        let text = match (list.len(), on) {
            (1, true) if e.queue == 1 => tf!("„{}“ kommt als Nächstes.", e.display_title()),
            (1, true) => tf!("„{}“ kommt an Stelle {}.", e.display_title(), e.queue),
            (1, false) => tf!("„{}“ aus der Warteschlange genommen.", e.display_title()),
            (n, true) => tf!("{} Titel in die Warteschlange gestellt.", n),
            (n, false) => tf!("{} Titel aus der Warteschlange genommen.", n),
        };
        self.refresh_changed_rows();
        self.message(&text, true);
    }

    pub(super) fn clear_queue(&mut self) {
        let n = self.p.queue_len();
        self.p.clear_queue();
        self.refresh_changed_rows();
        self.message(if n == 0 { t("Die Warteschlange ist leer.") } else { t("Warteschlange geleert.") }, true);
    }
}

// ---------- Kanäle ----------

const C_MUTE: i32 = 6401;
const C_SOLO: i32 = 6402;
const C_ALL: i32 = 6403;

/// Kanäle des laufenden Titels stummschalten oder einzeln hören
pub(super) fn channels_dialog(rc: &AppRc, frame: Frame) {
    let names = rc.try_borrow().ok().and_then(|a| a.p.now.as_ref().map(|n| n.channel_names.clone()));
    let Some(names) = names else {
        with(rc, |a| a.message(t("Es läuft kein Titel."), true));
        return;
    };
    let dlg = Dialog::builder(&frame, t("Kanäle")).build();
    let dip = |v: i32| dlg.from_dip_int(v);
    let root = BoxSizer::builder(Orientation::Vertical).build();
    let label = StaticText::builder(&dlg).with_label(t("&Kanäle (M stumm, S solo, Leertaste Pause):")).build();
    root.add(&label, 0, SizerFlag::Left | SizerFlag::Right | SizerFlag::Top, dip(10));
    let list = ListCtrl::builder(&dlg).with_style(ListCtrlStyle::Report | ListCtrlStyle::SingleSel).build();
    list.set_accessibility_label(t("Kanäle"));
    list.set_min_size(Size::new(dip(460), dip(280)));
    list.insert_column(0, t("Kanal"), ListColumnFormat::Left, dip(90));
    list.insert_column(1, t("Name"), ListColumnFormat::Left, dip(220));
    list.insert_column(2, t("Zustand"), ListColumnFormat::Left, dip(120));
    root.add(&list, 1, SizerFlag::Expand | SizerFlag::All, dip(10));

    let row = BoxSizer::builder(Orientation::Horizontal).build();
    let button = |id: i32, text: &str| {
        let b = Button::builder(&dlg).with_id(id).with_label(text).build();
        row.add(&b, 0, SizerFlag::Right, dip(6));
        b
    };
    let mute = button(C_MUTE, t("Stu&mm"));
    let solo = button(C_SOLO, t("S&olo"));
    let all = button(C_ALL, t("&Alle wieder hören"));
    row.add_stretch_spacer(1);
    let close = button(ID_CANCEL, t("Schl&ießen"));
    root.add_sizer(&row, 0, SizerFlag::Expand | SizerFlag::Left | SizerFlag::Right | SizerFlag::Bottom, dip(10));

    for (i, n) in names.iter().enumerate() {
        list.insert_item(i as i64, &tf!("Kanal {}", i + 1), None);
        list.set_item_text_by_column(i as i64, 1, n);
    }
    let show = {
        let h = rc.clone();
        move || {
            let Ok(mix) = h.try_borrow().map(|a| a.p.mix.clone()) else { return };
            for i in 0..mix.mute.len().min(list.get_item_count().max(0) as usize) {
                let text = match (mix.solo[i], mix.mute[i]) {
                    (true, _) => t("solo"),
                    (_, true) => t("stumm"),
                    _ if !mix.audible(i) => t("aus wegen Solo"),
                    _ => "",
                };
                if list.get_item_text(i as i64, 2) != text {
                    list.set_item_text_by_column(i as i64, 2, text);
                }
            }
        }
    };
    show();
    let st = ListItemState::Selected | ListItemState::Focused;
    list.set_item_state(0, st, st);

    let run: Rc<dyn Fn(i32)> = {
        let h = rc.clone();
        Rc::new(move |cmd: i32| {
            let ch = list.get_first_selected_item();
            let text = match cmd {
                C_ALL => {
                    with(&h, |a| a.p.reset_mix());
                    t("Alle Kanäle sind wieder zu hören.").to_string()
                }
                _ if ch < 0 => t("Kein Kanal ausgewählt.").to_string(),
                _ => {
                    let on = with(&h, |a| a.p.toggle_channel(ch as usize, cmd == C_SOLO)).unwrap_or(false);
                    match (cmd == C_SOLO, on) {
                        (true, true) => tf!("Kanal {} solo", ch + 1),
                        (true, false) => tf!("Kanal {} nicht mehr solo", ch + 1),
                        (false, true) => tf!("Kanal {} stumm", ch + 1),
                        (false, false) => tf!("Kanal {} nicht mehr stumm", ch + 1),
                    }
                }
            };
            show();
            a11y::announce(dlg.get_handle(), &text);
        })
    };
    for (b, id) in [(mute, C_MUTE), (solo, C_SOLO), (all, C_ALL)] {
        let run = run.clone();
        b.on_click(move |_| run(id));
    }
    close.on_click(move |_| dlg.end_modal(ID_CANCEL));
    {
        let (run, h) = (run.clone(), rc.clone());
        on_list_key(&list, move |key, ctrl, shift| {
            if ctrl || shift {
                return false;
            }
            match key {
                0x4D => run(C_MUTE),
                0x53 => run(C_SOLO),
                WXK_SPACE => {
                    let paused = with(&h, |a| {
                        let paused = a.p.toggle_pause();
                        a.refresh_changed_rows();
                        a.update_transport();
                        paused
                    });
                    a11y::announce(dlg.get_handle(), if paused == Some(true) { t("Pause") } else { t("Wiedergabe") });
                }
                _ => return false,
            }
            true
        });
    }
    dlg.set_sizer_and_fit(root, true);
    dlg.centre();
    list.set_focus();
    dlg.show_modal();
    dlg.destroy();
    let active = rc.try_borrow().is_ok_and(|a| a.p.mix.is_active());
    if active {
        with(rc, |a| a.message(t("Nicht alle Kanäle sind zu hören. Das gilt bis zum nächsten Titel."), true));
    }
}
