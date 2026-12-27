//! Pattern lesen: das Modul Zeile für Zeile in Worten, mit den Pfeiltasten wie eine Liste.
//! Gelesen wird aus einer eigenen Kopie ohne Samples; die Wiedergabe läuft ungestört weiter.

use super::extras::add_buttons;
use super::*;
use crate::patterntext;
use std::cell::Cell;

struct Reader {
    m: openmpt::Module,
    /// Abschnitte mit Pattern: (Stelle der Abfolge, Pattern)
    orders: Vec<(i32, i32)>,
}

/// Ansicht, Pattern lesen … (Strg+R): der laufende Titel, sonst der ausgewählte
pub(super) fn pattern_dialog(rc: &AppRc, frame: Frame) {
    let Ok(found) = rc.try_borrow().map(|a| {
        let i = a.p.loaded().or(a.selected_entry())?;
        let here = lock(&a.p.shared).module.as_ref().filter(|_| a.p.loaded() == Some(i)).map(|m| (m.order(), m.row()));
        let e = a.p.entries.get(i)?;
        let subsong = a.p.now.as_ref().filter(|_| here.is_some()).map_or(0, |n| n.subsong);
        Some((e.path.clone(), e.display_title().to_string(), here.unwrap_or((0, 0)), subsong))
    }) else {
        return;
    };
    let Some((path, title, here, subsong)) = found else {
        with(rc, |a| a.message(t("Kein Titel ausgewählt."), true));
        return;
    };
    let loaded = crate::archive::read(&path).map_err(|e| e.to_string()).and_then(|d| openmpt::Module::load(&d, true));
    let m = match loaded {
        Ok(mut m) => {
            m.select_subsong(subsong);
            m
        }
        Err(e) => {
            with(rc, |a| a.message(&tf!("„{}“ konnte nicht geladen werden: {}", title, e), true));
            return;
        }
    };
    let orders: Vec<(i32, i32)> = (0..m.num_orders()).filter_map(|o| m.order_pattern(o).map(|p| (o, p))).collect();
    if orders.is_empty() {
        with(rc, |a| a.message(t("Dieser Titel hat keine lesbaren Pattern."), true));
        return;
    }
    let channels = m.channels().max(1);
    let r = Rc::new(Reader { m, orders });

    let dlg = Dialog::builder(&frame, &tf!("Pattern lesen: {}", title))
        .with_style(DialogStyle::DefaultDialogStyle | DialogStyle::ResizeBorder)
        .build();
    let dip = |v: i32| dlg.from_dip_int(v);
    let root = BoxSizer::builder(Orientation::Vertical).build();
    let top = BoxSizer::builder(Orientation::Horizontal).build();
    let choice = |label: &str, items: Vec<String>| {
        let l = StaticText::builder(&dlg).with_label(label).build();
        let c = Choice::builder(&dlg).build();
        for i in &items {
            c.append(i);
        }
        c.set_selection(0);
        c.set_accessibility_label(plain(label).trim_end_matches(':'));
        top.add(&l, 0, SizerFlag::AlignCenterVertical | SizerFlag::Right, dip(6));
        top.add(&c, 0, SizerFlag::AlignCenterVertical | SizerFlag::Right, dip(12));
        c
    };
    let section = choice(t("A&bschnitt:"), r.orders.iter().map(|(o, p)| tf!("{}, Pattern {}", o, p)).collect());
    let channel = choice(
        t("&Kanal:"),
        std::iter::once(t("Alle Kanäle").to_string()).chain((0..channels).map(|c| tf!("Kanal {}", c + 1))).collect(),
    );
    root.add_sizer(&top, 0, SizerFlag::All, dip(10));
    let skip = CheckBox::builder(&dlg).with_label(t("&Leere Zeilen auslassen")).build();
    root.add(&skip, 0, SizerFlag::Left | SizerFlag::Right, dip(10));
    let label = StaticText::builder(&dlg).with_label(t("&Zeilen:")).build();
    root.add(&label, 0, SizerFlag::Left | SizerFlag::Right | SizerFlag::Top, dip(10));
    let list = ListBox::builder(&dlg).build();
    list.set_accessibility_label(t("Zeilen"));
    list.set_min_size(Size::new(dip(680), dip(320)));
    root.add(&list, 1, SizerFlag::Expand | SizerFlag::All, dip(10));
    let hint = StaticText::builder(&dlg)
        .with_label(t("Pfeil links und rechts: Kanal wechseln. Strg+Bild auf und Strg+Bild ab: Abschnitt wechseln. Leertaste: Pause."))
        .build();
    hint.wrap(dip(680));
    root.add(&hint, 0, SizerFlag::Left | SizerFlag::Right, dip(10));
    let row = BoxSizer::builder(Orientation::Horizontal).build();
    let current = Button::builder(&dlg).with_label(t("Zur laufenden &Stelle")).build();
    row.add(&current, 0, SizerFlag::empty(), 0);
    root.add_sizer(&row, 0, SizerFlag::Left | SizerFlag::Right | SizerFlag::Top, dip(10));
    let play = add_buttons(&dlg, &root, t("Ab hier s&pielen"));

    // Zeilennummern der gezeigten Listeneinträge
    let rows: Rc<RefCell<Vec<i32>>> = Rc::default();
    let shown = Rc::new(Cell::new((-1i32, -1i32)));
    // Liste neu füllen und bei `row` (oder der nächsten gezeigten Zeile) stehen bleiben
    let fill: Rc<dyn Fn(i32)> = {
        let (r, rows, shown) = (r.clone(), rows.clone(), shown.clone());
        Rc::new(move |row: i32| {
            let s = section.get_selection().unwrap_or(0) as usize % r.orders.len();
            let ch = channel.get_selection().unwrap_or(0) as i32 - 1;
            let pattern = r.orders[s].1;
            let empty = format!(": {}", t("leer"));
            let (nums, texts): (Vec<i32>, Vec<String>) = (0..r.m.pattern_rows(pattern))
                .map(|k| (k, patterntext::row(&r.m, pattern, k, (ch >= 0).then_some(ch))))
                .filter(|(_, text)| !skip.is_checked() || !text.ends_with(&empty))
                .unzip();
            list.clear();
            list.append_items(&texts.iter().map(|s| s.as_str()).collect::<Vec<_>>());
            if !nums.is_empty() {
                let at = nums.iter().position(|&k| k >= row).unwrap_or(nums.len() - 1);
                list.set_selection(at as u32, true);
                list.ensure_visible(at as i32);
            }
            *rows.borrow_mut() = nums;
            shown.set((s as i32, ch));
        })
    };
    // Zeile, auf der die Auswahl steht
    let row_now: Rc<dyn Fn() -> i32> = {
        let rows = rows.clone();
        Rc::new(move || list.get_selection().and_then(|i| rows.borrow().get(i as usize).copied()).unwrap_or(0))
    };
    let go_to: Rc<dyn Fn(i32, i32)> = {
        let (r, fill) = (r.clone(), fill.clone());
        Rc::new(move |order: i32, row: i32| {
            section.set_selection(r.orders.iter().position(|&(o, _)| o >= order).unwrap_or(0) as u32);
            fill(row);
        })
    };
    go_to(here.0, here.1);

    {
        let fill = fill.clone();
        section.on_selection_changed(move |_| fill(0));
    }
    for on_change in [0, 1] {
        let (fill, row_now) = (fill.clone(), row_now.clone());
        if on_change == 0 {
            channel.on_selection_changed(move |_| fill(row_now()));
        } else {
            skip.on_toggled(move |_| fill(row_now()));
        }
    }
    {
        let (h, path, go_to) = (rc.clone(), path.clone(), go_to.clone());
        current.on_click(move |_| {
            let at = h.try_borrow().ok().filter(|a| a.p.now.as_ref().is_some_and(|n| n.path == path)).and_then(|a| {
                let eng = lock(&a.p.shared);
                eng.module.as_ref().map(|m| (m.order(), m.row()))
            });
            match at {
                Some((order, row)) => {
                    go_to(order, row);
                    list.set_focus();
                }
                None => a11y::announce(dlg.get_handle(), t("Dieser Titel läuft gerade nicht.")),
            }
        });
    }
    {
        // Eingabetaste in der Liste oder die Schaltfläche: ab dieser Zeile spielen
        let (h, r, row_now) = (rc.clone(), r.clone(), row_now.clone());
        play.on_click(move |_| {
            let order = r.orders[section.get_selection().unwrap_or(0) as usize % r.orders.len()].0;
            let row = row_now();
            with(&h, |a| {
                if a.p.now.as_ref().is_none_or(|n| n.path != path) {
                    let Some(i) = a.p.entries.iter().position(|e| e.path == path) else { return };
                    a.play_entry(i, false, false);
                }
                a.p.play_from(order, row);
                a.refresh_changed_rows();
                a.update_transport();
            });
            a11y::announce(dlg.get_handle(), &tf!("Spielt ab Zeile {}", row));
        });
    }
    {
        let (h, fill, row_now) = (rc.clone(), fill.clone(), row_now.clone());
        let sections = r.orders.len() as i32;
        on_list_key(&list, move |key, ctrl, shift| {
            let (s, ch) = shown.get();
            match key {
                WXK_LEFT | WXK_RIGHT if !ctrl && !shift => {
                    // Position 0 sind alle Kanäle
                    let to = ch + 1 + if key == WXK_RIGHT { 1 } else { -1 };
                    if (0..=channels).contains(&to) {
                        channel.set_selection(to as u32);
                        fill(row_now());
                        let name = if to == 0 { t("Alle Kanäle").to_string() } else { tf!("Kanal {}", to) };
                        let row = list.get_string_selection().unwrap_or_default();
                        a11y::announce(dlg.get_handle(), &format!("{name}. {row}"));
                    }
                }
                WXK_PAGEUP | WXK_PAGEDOWN if ctrl && !shift => {
                    let to = s + if key == WXK_PAGEDOWN { 1 } else { -1 };
                    if (0..sections).contains(&to) {
                        section.set_selection(to as u32);
                        fill(0);
                        let name = section.get_string_selection().unwrap_or_default();
                        let row = list.get_string_selection().unwrap_or_default();
                        a11y::announce(dlg.get_handle(), &tf!("Abschnitt {}. {}", name, row));
                    }
                }
                WXK_SPACE if !ctrl && !shift => {
                    with(&h, |a| {
                        if a.p.is_loaded() {
                            a.play_pause();
                        }
                    });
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
}
