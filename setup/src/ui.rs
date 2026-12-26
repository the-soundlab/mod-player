//! Der Setup-Assistent (Sprache, Lizenz, Art der Installation, Ordner und Optionen,
//! Fortschritt, Fertig) und die Rückfragen der Deinstallation. Für Screenreader gebaut wie
//! das Setup des 3D Audio Mixers: Jede Seite ist eine beschriftete Gruppe, der Fokus springt
//! zum ersten Steuerelement einer neuen Seite, Erklärungen sind zugängliche Beschreibungen,
//! und das fokussierte Steuerelement wird nie versteckt oder gesperrt.

use crate::install::{self, Failure, Options};
use crate::payload::{self, Payload};
use crate::system::{self, APP_EXE, APP_NAME};
use crate::text::{plain, t, tf, Lang};
use crate::Args;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use wxdragon::prelude::*;
use wxdragon::timer::Timer;

const WRAP: i32 = 580;
const GAUGE_RANGE: i32 = 1000;
/// NOTICE und Lizenztext (Apache 2.0), wie sie auch im Programmordner liegen
const LICENSE_TEXT: &str = concat!(include_str!("../../NOTICE"), "\n\n\n", include_str!("../../LICENSE"));

#[derive(Clone, Copy, PartialEq, Debug)]
enum Page {
    Language,
    License,
    Mode,
    Folder,
    Progress,
    Done,
}

#[derive(Clone, Copy)]
struct Widgets {
    frame: Frame,
    panel: Panel,
    page_lang: Panel,
    box_lang: StaticBox,
    lbl_welcome: StaticText,
    lbl_lang: StaticText,
    ch_lang: Choice,
    page_license: Panel,
    box_license: StaticBox,
    lbl_license_hint: StaticText,
    lbl_license: StaticText,
    txt_license: TextCtrl,
    page_mode: Panel,
    box_mode: StaticBox,
    rb_install: RadioButton,
    lbl_install: StaticText,
    rb_portable: RadioButton,
    lbl_portable: StaticText,
    page_folder: Panel,
    box_folder: StaticBox,
    lbl_folder: StaticText,
    txt_folder: TextCtrl,
    btn_browse: Button,
    box_options: StaticBox,
    chk_desktop: CheckBox,
    chk_start_menu: CheckBox,
    chk_assoc: CheckBox,
    page_progress: Panel,
    box_progress: StaticBox,
    lbl_status: StaticText,
    gauge: Gauge,
    page_done: Panel,
    box_done: StaticBox,
    lbl_done: StaticText,
    chk_start: CheckBox,
    btn_finish: Button,
    btn_back: Button,
    btn_next: Button,
    btn_cancel: Button,
}

/// Zwischen dem Arbeitsthread und dem Fenster.
#[derive(Default)]
struct Shared {
    done: u64,
    total: u64,
    file: String,
    admin_wait: bool,
    result: Option<Result<(), Failure>>,
}

struct Job {
    shared: Arc<Mutex<Shared>>,
    cancel: Arc<AtomicBool>,
    /// Der Ordner gab es vorher nicht (wird beim Abbrechen wieder entfernt).
    new_dir: bool,
}

struct State {
    lang: Lang,
    page: Page,
    /// Der zuletzt vorgeschlagene Ordner (wird beim Wechsel der Installationsart ersetzt,
    /// außer der Benutzer hat einen anderen gewählt).
    suggested_dir: PathBuf,
    job: Option<Job>,
    opts: Option<Options>,
    status: String,
}

struct Ctx {
    w: Widgets,
    payload: Payload,
    s: RefCell<State>,
    timer: RefCell<Option<Timer<Frame>>>,
}

type App = Rc<Ctx>;

fn message(parent: &dyn WxWidget, lang: Lang, text: &str, error: bool) {
    let style = if error {
        MessageDialogStyle::OK | MessageDialogStyle::IconError
    } else {
        MessageDialogStyle::OK | MessageDialogStyle::IconInformation
    };
    MessageDialog::builder(parent, text, t(lang, "setup-title")).with_style(style).build().show_modal();
}

fn ask(parent: &dyn WxWidget, caption: &str, text: &str, default_no: bool) -> bool {
    let mut style = MessageDialogStyle::YesNo | MessageDialogStyle::IconQuestion;
    if default_no {
        style |= MessageDialogStyle::NoDefault;
    }
    MessageDialog::builder(parent, text, caption).with_style(style).build().show_modal() == ID_YES
}

fn ok_cancel(parent: &dyn WxWidget, caption: &str, text: &str) -> bool {
    let style = MessageDialogStyle::OK | MessageDialogStyle::Cancel | MessageDialogStyle::IconWarning;
    MessageDialog::builder(parent, text, caption).with_style(style).build().show_modal() == ID_OK
}

/// Eine Meldung ohne Assistent (keine Programmdaten, beschädigte Datei).
fn fatal(lang: Lang, key: &str) {
    let frame = Frame::builder().with_title(t(lang, "setup-title")).build();
    message(&frame, lang, t(lang, key), true);
    frame.close(true);
}

pub fn start(args: &Args) {
    let lang = args.value("--lang").and_then(Lang::from_code).unwrap_or_else(Lang::system);
    let preset_portable = args.value("--mode") == Some("portable");
    let preset_dir = args.value("--dir").map(PathBuf::from);
    let payload = match std::env::current_exe().map(|exe| payload::open(&exe)) {
        Ok(Ok(Some(p))) => p,
        // (auch ein abgebrochener Download: dann fehlt sein Ende)
        _ => return fatal(lang, "setup-damaged"),
    };

    let frame = Frame::builder().with_title(t(lang, "setup-title")).with_size(Size::new(680, 600)).build();
    let panel = Panel::builder(&frame).build();
    let root = BoxSizer::builder(Orientation::Vertical).build();
    let pad = 8;
    let flags = SizerFlag::All | SizerFlag::Expand;

    // Jede Seite: ein Panel mit beschrifteten Gruppen (Erstellungsreihenfolge = Tab-Reihenfolge).
    let page = |sizer: &StaticBoxSizer, page: &Panel| {
        let s = BoxSizer::builder(Orientation::Vertical).build();
        s.add_sizer(sizer, 0, flags, 0);
        page.set_sizer(s, true);
    };

    let page_lang = Panel::builder(&panel).build();
    let s_lang = StaticBoxSizerBuilder::new_with_label(Orientation::Vertical, &page_lang, "-").build();
    let box_lang = s_lang.get_static_box().expect("static box");
    let lbl_welcome = StaticText::builder(&box_lang).with_label("-").build();
    let lbl_lang = StaticText::builder(&box_lang).with_label("-").build();
    let ch_lang = Choice::builder(&box_lang).build();
    s_lang.add(&lbl_welcome, 0, flags, pad);
    s_lang.add(&lbl_lang, 0, flags, pad);
    s_lang.add(&ch_lang, 0, flags, pad);
    page(&s_lang, &page_lang);

    let page_license = Panel::builder(&panel).build();
    let s_license = StaticBoxSizerBuilder::new_with_label(Orientation::Vertical, &page_license, "-").build();
    let box_license = s_license.get_static_box().expect("static box");
    let lbl_license_hint = StaticText::builder(&box_license).with_label("-").build();
    let lbl_license = StaticText::builder(&box_license).with_label("-").build();
    let txt_license = TextCtrl::builder(&box_license)
        .with_style(TextCtrlStyle::MultiLine | TextCtrlStyle::ReadOnly)
        .with_size(Size::new(-1, 280))
        .build();
    s_license.add(&lbl_license_hint, 0, flags, pad);
    s_license.add(&lbl_license, 0, flags, pad);
    s_license.add(&txt_license, 0, flags, pad);
    page(&s_license, &page_license);

    let page_mode = Panel::builder(&panel).build();
    let s_mode = StaticBoxSizerBuilder::new_with_label(Orientation::Vertical, &page_mode, "-").build();
    let box_mode = s_mode.get_static_box().expect("static box");
    let rb_install = RadioButton::builder(&box_mode).with_label("-").first_in_group().build();
    let lbl_install = StaticText::builder(&box_mode).with_label("-").build();
    let rb_portable = RadioButton::builder(&box_mode).with_label("-").build();
    let lbl_portable = StaticText::builder(&box_mode).with_label("-").build();
    s_mode.add(&rb_install, 0, flags, pad);
    s_mode.add(&lbl_install, 0, flags, pad);
    s_mode.add(&rb_portable, 0, flags, pad);
    s_mode.add(&lbl_portable, 0, flags, pad);
    page(&s_mode, &page_mode);

    let page_folder = Panel::builder(&panel).build();
    let s_folder = StaticBoxSizerBuilder::new_with_label(Orientation::Vertical, &page_folder, "-").build();
    let box_folder = s_folder.get_static_box().expect("static box");
    let lbl_folder = StaticText::builder(&box_folder).with_label("-").build();
    let row = BoxSizer::builder(Orientation::Horizontal).build();
    let txt_folder = TextCtrl::builder(&box_folder).build();
    let btn_browse = Button::builder(&box_folder).with_label("-").build();
    row.add(&txt_folder, 1, SizerFlag::All | SizerFlag::AlignCenterVertical, 4);
    row.add(&btn_browse, 0, SizerFlag::All, 4);
    s_folder.add(&lbl_folder, 0, flags, pad);
    s_folder.add_sizer(&row, 0, SizerFlag::Expand, 0);
    let s_options = StaticBoxSizerBuilder::new_with_label(Orientation::Vertical, &page_folder, "-").build();
    let box_options = s_options.get_static_box().expect("static box");
    let chk_desktop = CheckBox::builder(&box_options).with_label("-").build();
    let chk_start_menu = CheckBox::builder(&box_options).with_label("-").build();
    let chk_assoc = CheckBox::builder(&box_options).with_label("-").build();
    s_options.add(&chk_desktop, 0, flags, pad);
    s_options.add(&chk_start_menu, 0, flags, pad);
    s_options.add(&chk_assoc, 0, flags, pad);
    {
        let s = BoxSizer::builder(Orientation::Vertical).build();
        s.add_sizer(&s_folder, 0, flags, 0);
        s.add_sizer(&s_options, 0, flags, 0);
        page_folder.set_sizer(s, true);
    }

    let page_progress = Panel::builder(&panel).build();
    let s_progress = StaticBoxSizerBuilder::new_with_label(Orientation::Vertical, &page_progress, "-").build();
    let box_progress = s_progress.get_static_box().expect("static box");
    let lbl_status = StaticText::builder(&box_progress).with_label("").build();
    let gauge = Gauge::builder(&box_progress).with_range(GAUGE_RANGE).build();
    s_progress.add(&lbl_status, 0, flags, pad);
    s_progress.add(&gauge, 0, flags, pad);
    page(&s_progress, &page_progress);

    let page_done = Panel::builder(&panel).build();
    let s_done = StaticBoxSizerBuilder::new_with_label(Orientation::Vertical, &page_done, "-").build();
    let box_done = s_done.get_static_box().expect("static box");
    let lbl_done = StaticText::builder(&box_done).with_label("").build();
    let chk_start = CheckBox::builder(&box_done).with_label("-").build();
    let btn_finish = Button::builder(&box_done).with_label("-").build();
    s_done.add(&lbl_done, 0, flags, pad);
    s_done.add(&chk_start, 0, flags, pad);
    s_done.add(&btn_finish, 0, SizerFlag::All, pad);
    page(&s_done, &page_done);

    for p in [&page_lang, &page_license, &page_mode, &page_folder, &page_progress, &page_done] {
        root.add(p, 0, flags, pad);
    }
    root.add_stretch_spacer(1);
    let nav = BoxSizer::builder(Orientation::Horizontal).build();
    let btn_back = Button::builder(&panel).with_label("-").build();
    let btn_next = Button::builder(&panel).with_label("-").build();
    let btn_cancel = Button::builder(&panel).with_label("-").build();
    nav.add(&btn_back, 0, SizerFlag::All, 6);
    nav.add(&btn_next, 0, SizerFlag::All, 6);
    nav.add(&btn_cancel, 0, SizerFlag::All, 6);
    root.add_sizer(&nav, 0, SizerFlag::All | SizerFlag::AlignRight, 6);
    panel.set_sizer(root, true);

    let w = Widgets {
        frame,
        panel,
        page_lang,
        box_lang,
        lbl_welcome,
        lbl_lang,
        ch_lang,
        page_license,
        box_license,
        lbl_license_hint,
        lbl_license,
        txt_license,
        page_mode,
        box_mode,
        rb_install,
        lbl_install,
        rb_portable,
        lbl_portable,
        page_folder,
        box_folder,
        lbl_folder,
        txt_folder,
        btn_browse,
        box_options,
        chk_desktop,
        chk_start_menu,
        chk_assoc,
        page_progress,
        box_progress,
        lbl_status,
        gauge,
        page_done,
        box_done,
        lbl_done,
        chk_start,
        btn_finish,
        btn_back,
        btn_next,
        btn_cancel,
    };
    let suggested_dir = if preset_portable { system::default_portable_dir() } else { system::default_install_dir() };
    let state = State { lang, page: Page::Language, suggested_dir: suggested_dir.clone(), job: None, opts: None, status: String::new() };
    let app: App = Rc::new(Ctx { w, payload, s: RefCell::new(state), timer: RefCell::new(None) });

    for l in Lang::ALL {
        w.ch_lang.append(l.native_name());
    }
    w.ch_lang.set_selection(Lang::ALL.iter().position(|&l| l == lang).unwrap_or(0) as u32);
    w.txt_license.set_value(LICENSE_TEXT);
    w.txt_license.set_insertion_point(0);
    w.rb_install.set_value(!preset_portable);
    w.rb_portable.set_value(preset_portable);
    w.txt_folder.set_value(&preset_dir.unwrap_or_else(|| suggested_dir.clone()).display().to_string());
    // bei einer vorhandenen Installation (auch der des früheren Inno-Setups) deren Auswahl
    let (desktop, start_menu, assoc) = install::previous_choices().unwrap_or((true, true, true));
    w.chk_desktop.set_value(!preset_portable && desktop);
    w.chk_start_menu.show(!preset_portable);
    w.chk_start_menu.set_value(start_menu);
    w.chk_assoc.show(!preset_portable);
    w.chk_assoc.set_value(assoc);
    w.chk_start.set_value(true);
    apply_texts(&app);
    bind_events(&app);

    let timer = Timer::new(&frame);
    {
        let app = app.clone();
        timer.on_tick(move |_| poll(&app));
    }
    timer.start(100, false);
    *app.timer.borrow_mut() = Some(timer);

    show_page(&app, Page::Language);
    frame.show(true);
    frame.centre();
    w.ch_lang.set_focus();
}

fn apply_texts(app: &App) {
    let w = app.w;
    let (lang, page) = {
        let s = app.s.borrow();
        (s.lang, s.page)
    };
    let version = app.payload.index.version.clone();
    w.frame.set_title(t(lang, "setup-title"));
    w.box_lang.set_label(t(lang, "setup-lang-group"));
    w.lbl_welcome.set_label(&tf(lang, "setup-welcome", &[("version", version)]));
    w.lbl_welcome.wrap(WRAP);
    w.lbl_lang.set_label(t(lang, "setup-lang"));
    w.ch_lang.set_accessibility_label(&plain(t(lang, "setup-lang")));
    w.ch_lang.set_accessibility_description(&w.lbl_welcome.get_label());

    w.box_license.set_label(t(lang, "setup-license-group"));
    w.lbl_license_hint.set_label(t(lang, "setup-license-hint"));
    w.lbl_license_hint.wrap(WRAP);
    w.lbl_license.set_label(t(lang, "setup-license-text"));
    w.txt_license.set_accessibility_label(&plain(t(lang, "setup-license-text")));
    w.txt_license.set_accessibility_description(t(lang, "setup-license-hint"));

    w.box_mode.set_label(t(lang, "setup-mode-group"));
    w.rb_install.set_label(t(lang, "setup-mode-install"));
    w.lbl_install.set_label(t(lang, "setup-mode-install-hint"));
    w.lbl_install.wrap(WRAP - 30);
    w.rb_install.set_accessibility_description(t(lang, "setup-mode-install-hint"));
    w.rb_portable.set_label(t(lang, "setup-mode-portable"));
    w.lbl_portable.set_label(t(lang, "setup-mode-portable-hint"));
    w.lbl_portable.wrap(WRAP - 30);
    w.rb_portable.set_accessibility_description(t(lang, "setup-mode-portable-hint"));

    w.box_folder.set_label(t(lang, "setup-folder-group"));
    w.lbl_folder.set_label(t(lang, "setup-folder"));
    w.txt_folder.set_accessibility_label(&plain(t(lang, "setup-folder")));
    w.btn_browse.set_label(t(lang, "setup-browse"));
    w.box_options.set_label(t(lang, "setup-options-group"));
    w.chk_desktop.set_label(t(lang, "setup-desktop"));
    w.chk_start_menu.set_label(t(lang, "setup-startmenu"));
    w.chk_assoc.set_label(t(lang, "setup-assoc"));
    w.chk_assoc.set_accessibility_description(t(lang, "setup-assoc-hint"));

    w.box_progress.set_label(t(lang, "setup-progress-group"));
    w.gauge.set_accessibility_label(t(lang, "setup-progress-group"));
    w.box_done.set_label(t(lang, "setup-done-group"));
    w.chk_start.set_label(t(lang, "setup-start-now"));
    w.btn_finish.set_label(t(lang, "setup-finish"));

    w.btn_back.set_label(t(lang, "setup-back"));
    w.btn_next.set_label(t(lang, if page == Page::Folder { "setup-install" } else { "setup-next" }));
    w.btn_cancel.set_label(t(lang, "setup-cancel"));
    w.panel.layout();
}

fn bind_events(app: &App) {
    let w = app.w;
    {
        let app = app.clone();
        w.ch_lang.on_selection_changed(move |_| {
            if let Some(i) = app.w.ch_lang.get_selection() {
                app.s.borrow_mut().lang = Lang::ALL[i as usize];
                apply_texts(&app);
            }
        });
    }
    for rb in [w.rb_install, w.rb_portable] {
        let app = app.clone();
        rb.on_selected(move |_| mode_changed(&app));
    }
    {
        let app = app.clone();
        w.btn_browse.on_click(move |_| browse(&app));
    }
    {
        let app = app.clone();
        w.btn_next.on_click(move |_| {
            let page = app.s.borrow().page;
            match page {
                Page::Language => show_page(&app, Page::License),
                Page::License => show_page(&app, Page::Mode),
                Page::Mode => show_page(&app, Page::Folder),
                Page::Folder => begin_install(&app),
                _ => {}
            }
        });
    }
    {
        let app = app.clone();
        w.btn_back.on_click(move |_| {
            let page = app.s.borrow().page;
            match page {
                Page::License => show_page(&app, Page::Language),
                Page::Mode => show_page(&app, Page::License),
                Page::Folder => show_page(&app, Page::Mode),
                _ => {}
            }
        });
    }
    {
        let app = app.clone();
        w.btn_cancel.on_click(move |_| cancel_clicked(&app));
    }
    {
        let app = app.clone();
        w.btn_finish.on_click(move |_| finish_clicked(&app));
    }
    {
        let app = app.clone();
        w.frame.on_close(move |e| {
            let (running, page) = {
                let s = app.s.borrow();
                (s.job.is_some(), s.page)
            };
            if running || matches!(page, Page::Language | Page::License | Page::Mode | Page::Folder) {
                if let WindowEventData::General(ev) = &e {
                    if ev.can_veto() {
                        // wie der Abbrechen-Knopf (fragt vorher)
                        ev.veto();
                        cancel_clicked(&app);
                        return;
                    }
                }
            }
            if let Some(timer) = app.timer.borrow().as_ref() {
                timer.stop();
            }
            e.skip(true);
        });
    }
}

fn is_portable(app: &App) -> bool {
    app.w.rb_portable.get_value()
}

fn mode_changed(app: &App) {
    let w = app.w;
    let portable = is_portable(app);
    let suggestion = if portable { system::default_portable_dir() } else { system::default_install_dir() };
    {
        let mut s = app.s.borrow_mut();
        let current = w.txt_folder.get_value();
        if Path::new(current.trim()) == s.suggested_dir {
            w.txt_folder.set_value(&suggestion.display().to_string());
        }
        s.suggested_dir = suggestion;
    }
    w.chk_desktop.set_value(!portable && install::previous_choices().is_none_or(|(desktop, _, _)| desktop));
    w.chk_start_menu.show(!portable);
    w.chk_assoc.show(!portable);
    w.panel.layout();
}

fn browse(app: &App) {
    let w = app.w;
    let lang = app.s.borrow().lang;
    let current = w.txt_folder.get_value();
    let dialog = DirDialog::builder(&w.frame, t(lang, "setup-browse-title"), current.trim()).build();
    if dialog.show_modal() == ID_OK {
        if let Some(path) = dialog.get_path() {
            let mut dir = PathBuf::from(path);
            // ein allgemeiner Ordner (etwa „D:\Programme“): ein eigener Unterordner darin
            let named_ours = dir.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(APP_NAME));
            if !named_ours && !install::is_empty_or_ours(&dir) {
                dir = dir.join(APP_NAME);
            }
            w.txt_folder.set_value(&dir.display().to_string());
        }
    }
    w.txt_folder.set_focus();
}

fn show_page(app: &App, page: Page) {
    let w = app.w;
    let pages = [
        (Page::Language, w.page_lang),
        (Page::License, w.page_license),
        (Page::Mode, w.page_mode),
        (Page::Folder, w.page_folder),
        (Page::Progress, w.page_progress),
        (Page::Done, w.page_done),
    ];
    app.s.borrow_mut().page = page;
    let lang = app.s.borrow().lang;
    // neue Seite und ihre Knöpfe zeigen, den Fokus dorthin setzen, erst dann den Rest
    // verstecken (nie das fokussierte Steuerelement verstecken)
    for (p, panel) in pages {
        if p == page {
            panel.show(true);
        }
    }
    let back = matches!(page, Page::License | Page::Mode | Page::Folder);
    let next = matches!(page, Page::Language | Page::License | Page::Mode | Page::Folder);
    let cancel = page != Page::Done;
    if back {
        w.btn_back.show(true);
    }
    if next {
        w.btn_next.show(true);
    }
    if cancel {
        w.btn_cancel.show(true);
    }
    w.btn_next.set_label(t(lang, if page == Page::Folder { "setup-install" } else { "setup-next" }));
    w.btn_cancel.set_accessibility_description(if page == Page::Progress { t(lang, "setup-progress-group") } else { "" });
    w.panel.layout();
    match page {
        Page::Language => w.ch_lang.set_focus(),
        Page::License => w.txt_license.set_focus(),
        Page::Mode => {
            if is_portable(app) {
                w.rb_portable.set_focus()
            } else {
                w.rb_install.set_focus()
            }
        }
        Page::Folder => w.txt_folder.set_focus(),
        Page::Progress => w.btn_cancel.set_focus(),
        Page::Done => w.chk_start.set_focus(),
    }
    for (p, panel) in pages {
        if p != page {
            panel.show(false);
        }
    }
    w.btn_back.show(back);
    w.btn_next.show(next);
    w.btn_cancel.show(cancel);
    w.panel.layout();
}

fn begin_install(app: &App) {
    let w = app.w;
    let lang = app.s.borrow().lang;
    let caption = t(lang, "setup-title");
    let text = w.txt_folder.get_value();
    let text = text.trim().trim_end_matches(['\\', '/']);
    let dir = PathBuf::from(text);
    if text.is_empty() || !dir.is_absolute() {
        message(&w.frame, lang, t(lang, "setup-folder-empty"), true);
        w.txt_folder.set_focus();
        return;
    }
    let dir_text = dir.display().to_string();
    if dir.exists()
        && !install::is_empty_or_ours(&dir)
        && !ask(&w.frame, caption, &tf(lang, "setup-folder-not-empty", &[("dir", dir_text.clone())]), true)
    {
        w.txt_folder.set_focus();
        return;
    }
    let exe = dir.join(APP_EXE);
    while exe.is_file() && system::is_in_use(&exe) {
        if !ok_cancel(&w.frame, caption, t(lang, "setup-in-use")) {
            w.txt_folder.set_focus();
            return;
        }
    }
    let new_dir = !dir.exists();
    let elevated = match system::is_writable(&dir) {
        Ok(true) => false,
        Ok(false) => {
            if !ask(&w.frame, caption, &tf(lang, "setup-admin", &[("dir", dir_text.clone())]), false) {
                w.txt_folder.set_focus();
                return;
            }
            true
        }
        Err(e) => {
            message(&w.frame, lang, &tf(lang, "setup-error", &[("error", format!("{dir_text}: {e}"))]), true);
            w.txt_folder.set_focus();
            return;
        }
    };
    let portable = is_portable(app);
    let opts = Options {
        lang,
        portable,
        dir,
        desktop: w.chk_desktop.get_value(),
        start_menu: !portable && w.chk_start_menu.get_value(),
        assoc: !portable && w.chk_assoc.get_value(),
    };
    let shared = Arc::new(Mutex::new(Shared::default()));
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut s = app.s.borrow_mut();
        s.job = Some(Job { shared: shared.clone(), cancel: cancel.clone(), new_dir });
        s.opts = Some(opts.clone());
        s.status.clear();
    }
    w.gauge.set_value(0);
    w.lbl_status.set_label("");
    show_page(app, Page::Progress);

    let payload = app.payload.clone();
    std::thread::spawn(move || {
        let progress = |done: u64, total: u64, file: &str| {
            let mut sh = shared.lock().unwrap();
            sh.done = done;
            sh.total = total;
            if sh.file != file {
                sh.file = file.to_string();
            }
        };
        let result = (|| -> Result<(), Failure> {
            let bytes = if elevated {
                shared.lock().unwrap().admin_wait = true;
                elevated_extract(&opts, &payload)?
            } else {
                install::extract(&payload, &opts, &cancel, &progress)?
            };
            install::finish(&opts, &payload.index.version, bytes)
        })();
        shared.lock().unwrap().result = Some(result);
    });
}

/// Entpackt mit Administratorrechten (eine zweite Instanz dieses Programms, Windows fragt
/// nach); der Rest der Installation bleibt beim Benutzer (Verknüpfungen und Apps-Eintrag
/// gehören ihm).
fn elevated_extract(opts: &Options, payload: &Payload) -> Result<u64, Failure> {
    let result_file = std::env::temp_dir().join(format!("modplayer-setup-{}.txt", std::process::id()));
    let args = vec![
        "--extract".to_string(),
        "--dir".into(),
        opts.dir.display().to_string(),
        "--lang".into(),
        opts.lang.code().into(),
        "--mode".into(),
        if opts.portable { "portable" } else { "install" }.into(),
        "--result".into(),
        result_file.display().to_string(),
    ];
    let lang = opts.lang;
    let code = system::run_elevated(&args).map_err(|_| Failure::Other(t(lang, "setup-admin-failed").into()))?;
    let detail = std::fs::read_to_string(&result_file).unwrap_or_default();
    let _ = std::fs::remove_file(&result_file);
    match code {
        0 => Ok(payload.total()),
        2 => Err(Failure::InUse),
        3 => Err(Failure::Damaged),
        _ => Err(Failure::Other(format!("{} {}", t(lang, "setup-admin-failed"), detail.trim()))),
    }
}

fn poll(app: &App) {
    let w = app.w;
    let result = {
        let mut s = app.s.borrow_mut();
        let lang = s.lang;
        let Some(job) = &s.job else { return };
        let mut sh = job.shared.lock().unwrap();
        if sh.total > 0 {
            w.gauge.set_value((sh.done as f64 / sh.total as f64 * GAUGE_RANGE as f64) as i32);
        }
        let status = if sh.admin_wait {
            t(lang, "setup-admin-wait").to_string()
        } else if !sh.file.is_empty() {
            let name = sh.file.rsplit('/').next().unwrap_or_default();
            tf(lang, "setup-copying", &[("name", name.to_string())])
        } else {
            String::new()
        };
        let result = sh.result.take();
        drop(sh);
        if status != s.status {
            w.lbl_status.set_label(&status);
            s.status = status;
        }
        result
    };
    if let Some(result) = result {
        let job = app.s.borrow_mut().job.take();
        finished(app, result, job.is_some_and(|j| j.new_dir));
    }
}

fn finished(app: &App, result: Result<(), Failure>, new_dir: bool) {
    let w = app.w;
    let (lang, opts) = {
        let s = app.s.borrow();
        (s.lang, s.opts.clone())
    };
    let Some(opts) = opts else { return };
    let version = app.payload.index.version.clone();
    let dir = opts.dir.display().to_string();
    match result {
        Ok(()) => {
            w.gauge.set_value(GAUGE_RANGE);
            let key = if opts.portable { "setup-done-portable" } else { "setup-done" };
            let text = tf(lang, key, &[("version", version), ("dir", dir)]);
            w.lbl_done.set_label(&text);
            w.lbl_done.wrap(WRAP);
            w.chk_start.set_accessibility_description(&text);
            w.btn_finish.set_accessibility_description(&text);
            show_page(app, Page::Done);
        }
        Err(Failure::Cancelled) => {
            if new_dir {
                // in einem Ordner, den wir angelegt haben, darf nichts von uns zurückbleiben
                let _ = std::fs::remove_dir_all(&opts.dir);
            }
            message(&w.frame, lang, t(lang, "setup-cancelled"), false);
            close(app);
        }
        Err(Failure::Damaged) => {
            message(&w.frame, lang, t(lang, "setup-damaged"), true);
            close(app);
        }
        Err(Failure::InUse) => {
            show_page(app, Page::Folder);
            message(&w.frame, lang, t(lang, "setup-in-use"), true);
            w.txt_folder.set_focus();
        }
        Err(e) => {
            show_page(app, Page::Folder);
            message(&w.frame, lang, &tf(lang, "setup-error", &[("error", e.text())]), true);
            w.txt_folder.set_focus();
        }
    }
}

fn cancel_clicked(app: &App) {
    let w = app.w;
    let lang = app.s.borrow().lang;
    if !ask(&w.frame, t(lang, "setup-title"), t(lang, "setup-cancel-question"), true) {
        return;
    }
    let running = {
        let s = app.s.borrow();
        if let Some(job) = &s.job {
            job.cancel.store(true, Ordering::Relaxed);
            true
        } else {
            false
        }
    };
    // eine laufende Installation endet mit „abgebrochen“ (siehe `finished`)
    if !running {
        close(app);
    }
}

fn finish_clicked(app: &App) {
    let w = app.w;
    let opts = app.s.borrow().opts.clone();
    if let Some(opts) = opts {
        if w.chk_start.get_value() {
            let _ = system::launch(&opts.dir.join(APP_EXE));
        }
    }
    close(app);
}

fn close(app: &App) {
    if let Some(timer) = app.timer.borrow().as_ref() {
        timer.stop();
    }
    app.s.borrow_mut().page = Page::Done;
    app.w.frame.close(true);
}

/// Die Deinstallation: Rückfragen, Entfernen, eine Abschlussmeldung.
pub fn uninstall(args: &Args) {
    let dir = crate::uninstall_dir(args);
    let lang = install::read_record(&dir)
        .and_then(|r| Lang::from_code(&r.lang))
        .or_else(|| system::reg_get(system::UNINSTALL_KEY, "Language").and_then(|c| Lang::from_code(&c)))
        .unwrap_or_else(Lang::system);
    let caption = t(lang, "uninstall-title");
    // (unsichtbares Elternfenster der Meldungen)
    let frame = Frame::builder().with_title(caption).build();
    let dir_text = dir.display().to_string();
    let done = |text: &str, error: bool| {
        let style = MessageDialogStyle::OK
            | if error { MessageDialogStyle::IconError } else { MessageDialogStyle::IconInformation };
        MessageDialog::builder(&frame, text, caption).with_style(style).build().show_modal();
        frame.close(true);
    };
    if !dir.join(APP_EXE).is_file() && install::read_record(&dir).is_none() {
        return done(&tf(lang, "uninstall-error", &[("error", format!("{dir_text}: {APP_EXE}?"))]), true);
    }
    if !ask(&frame, caption, &tf(lang, "uninstall-question", &[("dir", dir_text.clone())]), false) {
        frame.close(true);
        return;
    }
    let exe = dir.join(APP_EXE);
    while exe.is_file() && system::is_in_use(&exe) {
        if !ok_cancel(&frame, caption, t(lang, "setup-in-use")) {
            frame.close(true);
            return;
        }
    }
    let data_dir = system::user_data_dir()
        .filter(|d| d.join(system::SETTINGS_FILE).is_file() || d.join(system::LOUDNESS_FILE).is_file());
    let remove_data = data_dir.is_some_and(|d| {
        ask(&frame, caption, &tf(lang, "uninstall-settings", &[("dir", d.display().to_string())]), true)
    });
    let result = match install::remove_files(&dir) {
        Err(Failure::NeedsAdmin) => remove_elevated(&dir),
        other => other,
    };
    match result {
        Ok(()) => {
            install::uninstall_user_part(&dir, remove_data);
            install::delete_uninstaller_later(&dir);
            done(t(lang, "uninstall-done"), false);
        }
        Err(Failure::InUse) => done(t(lang, "setup-in-use"), true),
        Err(e) => done(&tf(lang, "uninstall-error", &[("error", e.text())]), true),
    }
}

fn remove_elevated(dir: &Path) -> Result<(), Failure> {
    let args = vec!["--remove-files".to_string(), "--dir".into(), dir.display().to_string()];
    match system::run_elevated(&args) {
        Ok(0) => Ok(()),
        Ok(2) => Err(Failure::InUse),
        Ok(code) => Err(Failure::Other(format!("exit code {code}"))),
        Err(e) => Err(Failure::Other(e)),
    }
}
