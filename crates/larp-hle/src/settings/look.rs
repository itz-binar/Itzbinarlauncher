//! The settings menu, ITZBINAR's look (the only one: the classic panel is
//! shown only when this cannot be painted): a sidebar with the brand,
//! Kurdistan's flag and the tabs one under another, the tab's rows as
//! rounded cards in the middle (the one picked lit cyan to violet), and
//! what the row picked does in a card on the right. The rows, their
//! values and what changing them does are the menu's (`super::menu`); this
//! file says which tab and section a row is in and how it all looks.
//!
//! Painted on the processor with GDI (Bahnschrift and Segoe UI) into a
//! picture the size of the output only when something changes, and blended
//! over the game by each pixel's alpha (`larp_gpu::overlay`): the
//! background 20% see-through, the text and the controls solid. The layout
//! is that of a 1920 x 1080 reference, scaled and kept in a 16:9 area in
//! the middle. M switches to the classic panel; if the picture cannot be
//! painted the classic panel is shown instead.

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::Arc;

use larp_game::settings::{Page, When};

use crate::modules::gameinput::mouse;

use super::State;
use super::menu::{self, BACK, CONFIRM, DOWN, LEFT, NEXT_PAGE, PREV_PAGE, RESET, RESET_ALL, RIGHT, UP};

/// Where the cursor is in the new look.
#[derive(Default)]
pub(super) struct Place {
    tab: usize,
    /// Per tab: the row picked (an index into the tab's rows).
    row: Vec<usize>,
    /// Asking whether to reset the tab's options to their defaults.
    ask_reset: bool,
    /// Choosing a value of the row from its list (Enter opened it): the
    /// value the cursor is on.
    pub(super) choosing: Option<usize>,
    /// The last input came from a pad: its buttons are shown at the foot.
    pub(super) pad: bool,
}

/// A row of a tab: an option (an index into the state's) or the menu's style.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Item {
    Opt(usize),
    Style,
    Console,
    See,
    /// The size of the new look's text.
    Text,
    /// NVIDIA's shader heap.
    Heap,
    /// One of `super::extra::STARTS`.
    Start(usize),
    /// Writes every F10 setting to a shareable `.ini` (`super::share`).
    Export,
    /// Reads such a file, chosen in a dialog, and applies it.
    Import,
    /// Starts the game again (two presses).
    Restart,
    /// Keyboard driving (takes effect after a restart).
    KeyboardDriving,
    /// A row of the keys' tab: an index into `menu::control_rows` (the layout, mouse and
    /// keyboard on or off, a key binding, putting the bindings back).
    Key(usize),
}

struct Section {
    title: &'static str,
    items: Vec<Item>,
}

struct Tab {
    name: &'static str,
    sections: Vec<Section>,
}

/// The tested options' places: tab, then its sections and their keys. A
/// key that is not an option is passed over; `*style` is the menu's style.
const LAYOUT: &[(&str, &[(&str, &[&str])])] = &[
    (
        "look.tab.display",
        &[
            ("look.section.output", &["*console", "+display_mode", "resolution", "frame_rate", "sync_interval"]),
            ("look.section.image", &["gamma", "exposure"]),
            ("look.section.language", &["language"]),
            ("look.section.output", &["+stretch"]),
            ("look.section.menu", &["*see", "*text", "*export", "*import", "*restart"]),
        ],
    ),
    (
        "look.tab.controls",
        &[
            ("look.section.mouse", &["+sensitivity", "+invert_y", "+wheel_invert"]),
            ("look.section.camera", &["first_person", "+vehicle_auto_center"]),
            ("look.section.vehicle", &["*keyboard_driving"]),
            ("look.section.pad", &["+controls", "+prompts", "+ds_triggers", "+ds_trigger_strength", "+ds_lightbar", "+ds_haptics", "+haptics_gain"]),
        ],
    ),
    (
        "look.tab.hud",
        &[
            ("look.section.indicators", &["+advisor"]),
            (
                "look.section.panels",
                &["+panel_shown", "+perf_overlay", "+panel_corner", "+panel_scale", "+panel_opacity", "+panel_color"],
            ),
            ("look.section.panel_small", &["+panel_small_detail"]),
        ],
    ),
    (
        "look.tab.memory",
        &[("look.section.memory", &["+stream_budget", "+card_budget", "*heap", "nvapi_cvv"])],
    ),
    (
        "look.tab.upscaling",
        &[
            ("look.section.upscaler", &["upscaler", "scaling_mode", "upscaler_mode", "upscaler_sharpening"]),
            ("look.section.detail", &["taa", "texture_detail", "+graphics_preset"]),
        ],
    ),
    (
        "look.tab.frames",
        &[
            ("look.section.generation", &["frame_generation", "frame_generator", "+fg_backend"]),
            ("look.section.compat", &["+mfg_unlocker"]),
            ("look.section.latency", &["reflex"]),
            ("look.section.blur", &["motion_blur", "motion_blur_limit", "motion_blur_scale"]),
        ],
    ),
];

/// The untested options' tabs, by their keys.
const UNTESTED_TABS: [&str; 4] = ["look.tab.quality", "look.tab.shadows", "look.tab.textures", "look.tab.water"];

fn untested_tab(key: &str) -> usize {
    if key.contains("shadow") || key.starts_with("rt_") {
        1
    } else if key.starts_with("water") || key.starts_with("volumetrics") {
        3
    } else if key.starts_with("tex_")
        || key.contains("lod")
        || key.contains("texture")
        || key.contains("mip")
        || key.contains("cull")
        || key.contains("decoration")
        || key == "object_detail_distance"
    {
        2
    } else {
        0
    }
}

/// The tabs with the options there are, every option in one of them.
fn tabs(s: &State) -> Vec<Tab> {
    let find = |key: &str| s.opts.iter().position(|o| o.def.key == key);
    let mut placed = vec![false; s.opts.len()];
    let mut tabs: Vec<Tab> = LAYOUT
        .iter()
        .map(|(name, sections)| Tab {
            name,
            sections: sections
                .iter()
                .map(|(title, keys)| Section {
                    title,
                    items: keys
                        .iter()
                        .filter_map(|&k| {
                            if k == "*style" {
                                return Some(Item::Style);
                            }
                            if k == "*see" {
                                return Some(Item::See);
                            }
                            if k == "*text" {
                                return Some(Item::Text);
                            }
                            if k == "*heap" {
                                return Some(Item::Heap);
                            }
                            if k == "*restart" {
                                return Some(Item::Restart);
                            }
                            if k == "*export" {
                                return Some(Item::Export);
                            }
                            if k == "*import" {
                                return Some(Item::Import);
                            }
                            if k == "*keyboard_driving" {
                                return Some(Item::KeyboardDriving);
                            }
                            if let Some(key) = k.strip_prefix('+') {
                                return super::extra::start(key).map(Item::Start);
                            }
                            if k == "*console" {
                                return Some(Item::Console);
                            }
                            let o = find(k).filter(|&o| s.opts[o].def.page == Page::Picture)?;
                            placed[o] = true;
                            Some(Item::Opt(o))
                        })
                        .collect(),
                })
                .collect(),
        })
        .collect();
    // The keys: the layout and each binding, after the controls (the classic panel's page, here).
    {
        let mut setup = Vec::new();
        let mut binds = Vec::new();
        for (i, row) in menu::control_rows().into_iter().enumerate() {
            match row {
                menu::ControlRow::Profile | menu::ControlRow::Enabled | menu::ControlRow::ResetDefaults => setup.push(Item::Key(i)),
                menu::ControlRow::Bind(_) => binds.push(Item::Key(i)),
                _ => {}
            }
        }
        let at = tabs.iter().position(|t| t.name == "look.tab.controls").map_or(tabs.len(), |p| p + 1);
        tabs.insert(
            at,
            Tab {
                name: "look.tab.keys",
                sections: vec![
                    Section { title: "look.section.keys_setup", items: setup },
                    Section { title: "look.section.keys_bind", items: binds },
                ],
            },
        );
    }
    // Tested options this layout does not name: under "Other" in the first tab.
    let other: Vec<Item> = (0..s.opts.len())
        .filter(|&o| !placed[o] && s.opts[o].def.page == Page::Picture)
        .map(Item::Opt)
        .collect();
    tabs[0].sections.push(Section { title: "look.section.other", items: other });
    let mut untested: Vec<Vec<Item>> = vec![Vec::new(); UNTESTED_TABS.len()];
    for (o, opt) in s.opts.iter().enumerate() {
        if opt.def.page == Page::Untested {
            untested[untested_tab(opt.def.key)].push(Item::Opt(o));
        }
    }
    for (name, items) in UNTESTED_TABS.iter().zip(untested) {
        tabs.push(Tab { name, sections: vec![Section { title: "look.section.untested", items }] });
    }
    for t in &mut tabs {
        t.sections.retain(|s| !s.items.is_empty());
    }
    tabs.retain(|t| !t.sections.is_empty());
    tabs
}

fn rows(tab: &Tab) -> Vec<Item> {
    tab.sections.iter().flat_map(|s| s.items.iter().copied()).collect()
}

fn t(key: &str) -> &str {
    larp_core::i18n::text(key)
}

/// The new look's share of a press: `act`, the actions pressed or repeating.
/// How many values a row has and the index of the one it has, in the order
/// the help lists them; none for a row whose value is not chosen here.
fn values_of(s: &State, item: &Item) -> Option<(usize, usize)> {
    match *item {
        Item::Opt(o) if s.opts[o].env.is_none() => Some((s.opts[o].def.choices.len() + 1, menu::index(s.opts[o].wanted))),
        Item::Style => Some((2, usize::from(menu::classic(s)))),
        Item::Text => Some((TEXTS.len(), TEXTS.iter().position(|t| t.0 == text_size(s).0).unwrap_or(0))),
        Item::Heap => {
            let now = super::extra::asked().or(super::extra::heap().flatten());
            Some((super::extra::HEAPS.len(), super::extra::HEAPS.iter().position(|&mb| Some(mb) == now).unwrap_or(0)))
        }
        Item::Start(i) if !super::extra::fixed(i) => Some((super::extra::STARTS[i].values.len(), super::extra::current(s, i))),
        Item::See => Some((menu::SEES.len(), menu::SEES.iter().position(|&v| v == menu::see(s)).unwrap_or(0))),
        Item::Console if !menu::console_fixed() => Some((2, usize::from(menu::series_s(s)))),
        Item::KeyboardDriving => Some((2, usize::from(mouse::keyboard_driving_wanted()))),
        Item::Key(i) => match menu::control_rows().get(i).copied() {
            Some(menu::ControlRow::Bind(_) | menu::ControlRow::ResetDefaults) | None => None,
            Some(row) => Some((menu::control_choice_count(row), menu::control_current_edit_idx(row))),
        },
        _ => None,
    }
}

/// The row given its value `to`, an index as [`values_of`] counts.
fn set_to(s: &mut State, item: Item, to: usize) {
    match item {
        Item::Opt(o) => {
            if menu::index(s.opts[o].wanted) != to {
                menu::change(s, o, menu::pick(to));
            }
        }
        Item::Style => {
            if (to == 1) != menu::classic(s) {
                menu::switch_style(s);
            }
        }
        Item::Text => menu::set_value(s, "text", (to != 0).then_some(TEXTS[to].0)),
        Item::Heap => {
            let mb = super::extra::HEAPS[to];
            let now = super::extra::asked().or(super::extra::heap().flatten());
            if Some(mb) != now && !super::extra::set_heap(mb) {
                s.menu.note = Some(t("look.heap.refused").to_owned());
            }
        }
        Item::Start(i) => {
            if super::extra::current(s, i) != to {
                super::extra::set(s, i, to);
            }
        }
        Item::See => menu::set_see(s, menu::SEES[to]),
        Item::Console => {
            if (to == 1) != menu::series_s(s) {
                menu::switch_console(s);
            }
        }
        Item::KeyboardDriving => menu::set_keyboard_driving(s, to != 0),
        Item::Key(i) => {
            if let Some(row) = menu::control_rows().get(i).copied() {
                menu::apply_control_edit(s, row, to);
            }
        }
        Item::Restart | Item::Export | Item::Import => {}
    }
}

/// The new look's share of a press: `act`, the actions pressed or repeating.
pub(super) fn act_on(s: &mut State, act: u32) {
    let tabs = tabs(s);
    let n = tabs.len();
    s.menu.look.row.resize(n, 0);
    s.menu.look.tab = s.menu.look.tab.min(n - 1);
    let tab = s.menu.look.tab;
    let list = rows(&tabs[tab]);
    let at = s.menu.look.row[tab].min(list.len().saturating_sub(1));
    let armed = s.menu.note.as_deref() == Some(t("look.restart.again"));
    let keys_armed = s.menu.note.as_deref() == Some(t("look.keys.reset_again"));
    s.menu.note = None;
    // Reset the tab? Yes or no, nothing else.
    if s.menu.look.ask_reset {
        if act & CONFIRM != 0 {
            for item in &list {
                if let Item::Opt(o) = *item
                    && s.opts[o].env.is_none()
                {
                    menu::change(s, o, None);
                }
            }
            s.menu.look.ask_reset = false;
        } else if act & BACK != 0 {
            s.menu.look.ask_reset = false;
        }
        return;
    }
    // Choosing from the row's list: up and down move, Enter takes, back leaves.
    if let Some(k) = s.menu.look.choosing {
        let Some((n, _)) = list.get(at).and_then(|i| values_of(s, i)) else {
            s.menu.look.choosing = None;
            return;
        };
        if act & UP != 0 {
            s.menu.look.choosing = Some((k + n - 1) % n);
        } else if act & DOWN != 0 {
            s.menu.look.choosing = Some((k + 1) % n);
        } else if act & CONFIRM != 0 {
            s.menu.look.choosing = None;
            set_to(s, list[at], k);
        } else if act & BACK != 0 {
            s.menu.look.choosing = None;
        }
        return;
    }
    if act & UP != 0 {
        s.menu.look.row[tab] = (at + list.len() - 1) % list.len();
    } else if act & DOWN != 0 {
        s.menu.look.row[tab] = (at + 1) % list.len();
    } else if act & PREV_PAGE != 0 {
        s.menu.look.tab = (tab + n - 1) % n;
    } else if act & NEXT_PAGE != 0 {
        s.menu.look.tab = (tab + 1) % n;
    } else if act & RESET_ALL != 0 {
        s.menu.look.ask_reset = true;
    } else if act & CONFIRM != 0
        && let Some((n, now)) = list.get(at).and_then(|i| values_of(s, i))
        && n > 2
    {
        s.menu.look.choosing = Some(now);
    } else if act & (LEFT | RIGHT | CONFIRM | RESET) != 0 {
        let back = act & LEFT != 0;
        match list.get(at) {
            Some(Item::Export) => {
                if act & CONFIRM != 0 {
                    s.menu.note = Some(super::share::export(s));
                }
            }
            Some(Item::Import) => {
                if act & CONFIRM != 0 {
                    s.menu.note = Some(super::share::start_import(s));
                }
            }
            Some(Item::Restart) => {
                if act & CONFIRM != 0 {
                    if !armed {
                        s.menu.note = Some(t("look.restart.again").to_owned());
                    } else if !super::extra::restart() {
                        s.menu.note = Some(t("look.restart.failed").to_owned());
                    }
                }
            }
            Some(Item::Style) => {
                if act & RESET == 0 || menu::classic(s) {
                    menu::switch_style(s);
                }
            }
            Some(Item::Text) => {
                let now = TEXTS.iter().position(|t| t.0 == text_size(s).0).unwrap_or(0);
                let n = TEXTS.len();
                let to = if act & RESET != 0 { 0 } else if back { (now + n - 1) % n } else { (now + 1) % n };
                menu::set_value(s, "text", (to != 0).then_some(TEXTS[to].0));
            }
            Some(Item::Heap) => {
                if act & RESET == 0 {
                    let now = super::extra::asked().or(super::extra::heap().flatten());
                    let to = match now {
                        Some(1024) if !back => 2048,
                        Some(2048) if back => 1024,
                        Some(mb @ (1024 | 2048)) => mb,
                        _ => if back { 2048 } else { 1024 },
                    };
                    if Some(to) != now && !super::extra::set_heap(to) {
                        s.menu.note = Some(t("look.heap.refused").to_owned());
                    }
                }
            }
            Some(&Item::Start(i)) if super::extra::STARTS[i].key == "graphics_preset" => {
                if act & CONFIRM != 0 {
                    super::extra::toggle_performance_preset(s);
                } else if act & RIGHT != 0 {
                    super::extra::apply_performance_preset(s);
                } else if act & (RESET | LEFT) != 0 {
                    super::extra::restore_performance_preset(s);
                }
            }
            Some(&Item::Start(i)) if super::extra::fixed(i) => {
                s.menu.note = Some(t("look.start.fixed").to_owned());
            }
            Some(&Item::Start(i)) => {
                let n = super::extra::STARTS[i].values.len();
                let now = super::extra::current(s, i);
                let to = if act & RESET != 0 { 0 } else if back { (now + n - 1) % n } else { (now + 1) % n };
                super::extra::set(s, i, to);
            }
            Some(Item::See) => {
                let now = menu::SEES.iter().position(|&v| v == menu::see(s)).unwrap_or(2);
                let count = menu::SEES.len();
                let to = if act & RESET != 0 {
                    menu::SEE_DEFAULT
                } else {
                    menu::SEES[if back { (now + count - 1) % count } else { (now + 1) % count }]
                };
                menu::set_see(s, to);
            }
            Some(Item::Console) if menu::console_fixed() => {
                s.menu.note = Some(t("look.console.cli").to_owned());
            }
            Some(Item::Console) => {
                if act & RESET == 0 || menu::series_s(s) {
                    menu::switch_console(s);
                }
            }
            Some(Item::KeyboardDriving) => {
                let now = usize::from(mouse::keyboard_driving_wanted());
                let to = if act & RESET != 0 { 0 } else { 1 - now };
                if to != now {
                    menu::set_keyboard_driving(s, to != 0);
                }
            }
            Some(&Item::Key(i)) => match menu::control_rows().get(i).copied() {
                Some(menu::ControlRow::Bind(control)) => {
                    if act & CONFIRM != 0 {
                        menu::start_rebind(s, control);
                    }
                }
                Some(menu::ControlRow::ResetDefaults) => {
                    if act & CONFIRM != 0 {
                        if keys_armed {
                            menu::apply_control_edit(s, menu::ControlRow::ResetDefaults, 1);
                        } else {
                            s.menu.note = Some(t("look.keys.reset_again").to_owned());
                        }
                    }
                }
                Some(menu::ControlRow::Enabled) if mouse::controls_mode() == mouse::ControlsMode::Pad => {
                    s.menu.note = Some(t("look.keys.fixed").to_owned());
                }
                Some(row) => {
                    let n = menu::control_choice_count(row).max(1);
                    let now = menu::control_current_edit_idx(row);
                    let to = if act & RESET != 0 { 0 } else if back { (now + n - 1) % n } else { (now + 1) % n };
                    if to != now {
                        menu::apply_control_edit(s, row, to);
                    }
                }
                None => {}
            },
            Some(&Item::Opt(o)) => match s.opts[o].def.env.filter(|_| s.opts[o].env.is_some()) {
                Some(var) => s.menu.note = Some(larp_core::i18n::format("menu.note.fixed_by_env", &[&var])),
                None if act & RESET != 0 => menu::change(s, o, None),
                None => {
                    let count = s.opts[o].def.choices.len() + 1;
                    let now = menu::index(s.opts[o].wanted);
                    let next = if back { (now + count - 1) % count } else { (now + 1) % count };
                    menu::change(s, o, menu::pick(next));
                }
            },
            None => {}
        }
    } else if act & BACK != 0 {
        menu::close(s);
    }
}

/// A row's control at the right of the list.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Control {
    /// Off or on, as a switch.
    Switch(bool),
    /// One of a list: the value, its place ("2 / 5") and both arrows.
    Choice,
}

/// A line of the list as it is laid out.
#[derive(Clone)]
enum Line {
    Heading(String),
    Row { label: String, value: String, values: Vec<String>, control: Control, dim: bool, pending: bool },
}

/// What the picture shows, read from the state under its lock, so that the
/// painting (at the present) needs nothing of it.
#[derive(Clone)]
struct View {
    chinese: bool,
    title: String,
    tabs: Vec<String>,
    tab: usize,
    lines: Vec<Line>,
    picked: usize,
    help_title: String,
    help_text: String,
    options: Vec<(String, bool)>,
    /// The option the cursor is on while a value is chosen from the list.
    pub(super) choosing: Option<usize>,
    notes: Vec<String>,
    foot_note: Option<String>,
    pad: bool,
    ask_reset: bool,
    see: u8,
    /// The text's own scale (letters and button prompts, not the layout).
    text: f32,
    words: Words,
}

/// The look's own words in the language shown.
#[derive(Clone)]
struct Words {
    options: String,
    buttons: [(String, char); 5],
    reset_title: String,
    reset_text: String,
    yes: String,
    no: String,
}

fn upper(text: &str, chinese: bool) -> String {
    if chinese { text.to_owned() } else { text.to_uppercase() }
}

/// The sizes of the new look's text: kept value, message key, scale (as Darner's).
const TEXTS: [(&str, &str, f32); 4] =
    [("small", "look.text.small", 1.0), ("medium", "look.text.medium", 1.12), ("large", "look.text.large", 1.25), ("xlarge", "look.text.xlarge", 1.4)];

fn text_size(s: &State) -> (&'static str, &'static str, f32) {
    let kept = menu::value(s, "text");
    TEXTS.iter().copied().find(|t| Some(t.0) == kept.as_deref()).unwrap_or(TEXTS[0])
}

/// The text size kept in the menu's file, by its name (`small` when none).
pub(super) fn text_name(s: &State) -> &'static str {
    text_size(s).0
}

/// The names of the text sizes, the default first.
pub(super) fn text_names() -> Vec<&'static str> {
    TEXTS.iter().map(|t| t.0).collect()
}

fn heap_name(mb: Option<u32>) -> String {
    match mb {
        Some(mb) => format!("{mb} MiB"),
        None => format!("512 MiB ({})", t("look.heap.driver_default")),
    }
}

fn console_name(series_s: bool) -> &'static str {
    if series_s { "Xbox Series S" } else { "Xbox Series X" }
}

fn view(s: &State) -> View {
    let chinese = larp_core::i18n::language().starts_with("zh");
    let tabs = tabs(s);
    let tab = s.menu.look.tab.min(tabs.len() - 1);
    let list = rows(&tabs[tab]);
    let at = s.menu.look.row.get(tab).copied().unwrap_or(0).min(list.len().saturating_sub(1));
    let style_words = [t("look.menu_style.new").to_owned(), t("look.menu_style.classic").to_owned()];
    let console_words = [console_name(false).to_owned(), console_name(true).to_owned()];
    let mut lines = Vec::new();
    let mut picked = 0;
    let mut n = 0;
    let mut pending_any = false;
    for section in &tabs[tab].sections {
        lines.push(Line::Heading(upper(t(section.title), chinese)));
        for item in &section.items {
            if n == at {
                picked = lines.len();
            }
            n += 1;
            lines.push(match *item {
                Item::Style => Line::Row {
                    label: t("look.menu_style.label").to_owned(),
                    value: style_words[usize::from(menu::classic(s))].clone(),
                    values: style_words.to_vec(),
                    control: Control::Choice,
                    dim: false,
                    pending: false,
                },
                Item::Export => Line::Row {
                    label: t("look.share.export.label").to_owned(),
                    value: t("look.share.export.value").to_owned(),
                    values: vec![t("look.share.export.value").to_owned()],
                    control: Control::Choice,
                    dim: false,
                    pending: false,
                },
                Item::Import => Line::Row {
                    label: t("look.share.import.label").to_owned(),
                    value: t("look.share.import.value").to_owned(),
                    values: vec![t("look.share.import.value").to_owned()],
                    control: Control::Choice,
                    dim: false,
                    pending: false,
                },
                Item::Restart => Line::Row {
                    label: t("look.restart.label").to_owned(),
                    value: t("look.restart.value").to_owned(),
                    values: vec![t("look.restart.value").to_owned()],
                    control: Control::Choice,
                    dim: false,
                    pending: false,
                },
                Item::KeyboardDriving => {
                    let on = mouse::keyboard_driving_wanted();
                    let pending = on != crate::vehicle::keyboard_driving();
                    pending_any |= pending;
                    Line::Row {
                        label: t("controls.keyboard_driving.label").to_owned(),
                        value: t(if on { "menu.choice.on" } else { "menu.choice.off" }).to_owned(),
                        values: vec![t("menu.choice.off").to_owned(), t("menu.choice.on").to_owned()],
                        control: Control::Switch(on),
                        dim: false,
                        pending,
                    }
                }
                Item::Text => Line::Row {
                    label: t("look.text.label").to_owned(),
                    value: t(text_size(s).1).to_owned(),
                    values: TEXTS.iter().map(|x| t(x.1).to_owned()).collect(),
                    control: Control::Choice,
                    dim: false,
                    pending: false,
                },
                Item::Heap => {
                    let read = super::extra::heap();
                    let pending = super::extra::asked().is_some_and(|a| Some(Some(a)) != read);
                    pending_any |= pending;
                    let shown = super::extra::asked().map(Some).or(read);
                    Line::Row {
                        label: t("look.heap.label").to_owned(),
                        value: shown.map_or_else(|| t("look.heap.unknown").to_owned(), heap_name),
                        values: super::extra::HEAPS.iter().map(|&mb| heap_name(Some(mb))).collect(),
                        control: Control::Choice,
                        dim: read.is_none(),
                        pending,
                    }
                }
                Item::Start(i) => {
                    let o = &super::extra::STARTS[i];
                    let at = super::extra::current(s, i);
                    let fixed = super::extra::fixed(i);
                    let values: Vec<String> = o.values.iter().map(|v| super::extra::name(v.1).to_owned()).collect();
                    let off_on = o.values.len() == 2 && o.values.iter().all(|v| v.1.starts_with("menu.choice.o"));
                    Line::Row {
                        label: t(&format!("look.start.{}.label", o.key)).to_owned(),
                        value: values[at].clone(),
                        control: if off_on { Control::Switch(o.values[at].0 == "1") } else { Control::Choice },
                        values,
                        dim: fixed,
                        pending: false,
                    }
                }
                Item::See => Line::Row {
                    label: t("look.see.label").to_owned(),
                    value: format!("{} %", menu::see(s)),
                    values: menu::SEES.iter().map(|v| format!("{v} %")).collect(),
                    control: Control::Choice,
                    dim: false,
                    pending: false,
                },
                Item::Console => {
                    let chosen = menu::series_s(s);
                    let running = crate::console::current() == crate::console::Console::SeriesS;
                    let pending = !menu::console_fixed() && chosen != running;
                    pending_any |= pending;
                    Line::Row {
                        label: t("look.console.label").to_owned(),
                        value: console_words[usize::from(chosen)].clone(),
                        values: console_words.to_vec(),
                        control: Control::Choice,
                        dim: menu::console_fixed(),
                        pending,
                    }
                }
                Item::Key(i) => {
                    let row = menu::control_rows().get(i).copied().unwrap_or(menu::ControlRow::ResetDefaults);
                    let (label, value, _, _) = menu::control_row_info(row);
                    match row {
                        menu::ControlRow::Bind(control) => {
                            let value = if menu::rebinding(s) == Some(control) { t("look.keys.listening").to_owned() } else { value };
                            Line::Row { label: label.to_owned(), values: vec![value.clone()], value, control: Control::Choice, dim: false, pending: false }
                        }
                        menu::ControlRow::Enabled => Line::Row {
                            label: label.to_owned(),
                            value,
                            values: vec![t("menu.choice.off").to_owned(), t("menu.choice.on").to_owned()],
                            control: Control::Switch(mouse::live_enabled()),
                            dim: mouse::controls_mode() == mouse::ControlsMode::Pad,
                            pending: false,
                        },
                        menu::ControlRow::ResetDefaults => {
                            Line::Row { label: label.to_owned(), values: vec![value.clone()], value, control: Control::Choice, dim: false, pending: false }
                        }
                        _ => Line::Row {
                            label: label.to_owned(),
                            value,
                            values: (0..menu::control_choice_count(row)).map(|j| menu::control_edit_choice_text(row, j)).collect(),
                            control: Control::Choice,
                            dim: false,
                            pending: false,
                        },
                    }
                }
                Item::Opt(o) => {
                    let opt = &s.opts[o];
                    let label = menu::setting_label(opt.def).to_owned();
                    match &opt.env {
                        Some((text, _)) => Line::Row {
                            label,
                            value: text.clone(),
                            values: vec![text.clone()],
                            control: Control::Choice,
                            dim: true,
                            pending: false,
                        },
                        None => {
                            let values: Vec<String> = std::iter::once(opt.display_text(None))
                                .chain((0..opt.def.choices.len()).map(|i| opt.display_text(Some(i))))
                                .collect();
                            let texts: Vec<&str> = opt.def.choices.iter().map(|c| c.text).collect();
                            let control = match opt.wanted {
                                Some(i) if texts == ["off", "on"] => Control::Switch(i == 1),
                                _ => Control::Choice,
                            };
                            let pending = opt.wanted != opt.running && matches!(opt.when(s.live), When::Start(_));
                            pending_any |= pending;
                            let values: Vec<String> = values.into_iter().enumerate().map(|(j, v)| with_size(s, opt, j.checked_sub(1), v)).collect();
                            let value = with_size(s, opt, opt.wanted, opt.display_text(opt.wanted));
                            Line::Row { label, value, values, control, dim: unused(s, opt), pending }
                        }
                    }
                }
            });
        }
    }
    let (help_title, help_text, options, mut notes) = match list.get(at) {
        Some(Item::Style) => (
            t("look.menu_style.label").to_owned(),
            t("look.menu_style.about").to_owned(),
            vec![(style_words[0].clone(), !menu::classic(s)), (style_words[1].clone(), menu::classic(s))],
            Vec::new(),
        ),
        Some(Item::Export) => (
            t("look.share.export.label").to_owned(),
            larp_core::i18n::format("look.share.export.about", &[&super::share::FILE_NAME]),
            Vec::new(),
            vec![t("look.share.effect").to_owned()],
        ),
        Some(Item::Import) => (
            t("look.share.import.label").to_owned(),
            t("look.share.import.about").to_owned(),
            Vec::new(),
            vec![t("look.share.effect").to_owned()],
        ),
        Some(Item::Restart) => (
            t("look.restart.label").to_owned(),
            t("look.restart.about").to_owned(),
            Vec::new(),
            Vec::new(),
        ),
        Some(Item::KeyboardDriving) => (
            t("controls.keyboard_driving.label").to_owned(),
            t("controls.about.keyboard_driving").to_owned(),
            vec![
                (t("menu.choice.off").to_owned(), !mouse::keyboard_driving_wanted()),
                (t("menu.choice.on").to_owned(), mouse::keyboard_driving_wanted()),
            ],
            Vec::new(),
        ),
        Some(&Item::Key(i)) => {
            let row = menu::control_rows().get(i).copied().unwrap_or(menu::ControlRow::ResetDefaults);
            let (label, _, _, about) = menu::control_row_info(row);
            let (options, notes) = match row {
                menu::ControlRow::Bind(control) => {
                    let note = if menu::rebinding(s) == Some(control) {
                        t("look.keys.listen_help").to_owned()
                    } else {
                        format!("\t{}", larp_core::i18n::format("look.keys.default", &[&mouse::CONTROLS[control].default_text]))
                    };
                    (Vec::new(), vec![note])
                }
                menu::ControlRow::ResetDefaults => (Vec::new(), Vec::new()),
                _ => {
                    let now = menu::control_current_edit_idx(row);
                    (
                        (0..menu::control_choice_count(row)).map(|j| (menu::control_edit_choice_text(row, j), j == now)).collect(),
                        Vec::new(),
                    )
                }
            };
            (label.to_owned(), about.to_owned(), options, notes)
        }
        Some(Item::Text) => (
            t("look.text.label").to_owned(),
            t("look.text.about").to_owned(),
            TEXTS.iter().map(|x| (t(x.1).to_owned(), x.0 == text_size(s).0)).collect(),
            Vec::new(),
        ),
        Some(Item::Heap) => {
            let read = super::extra::heap();
            let mut notes = vec![t("look.heap.admin").to_owned()];
            if read.is_none() {
                notes.push(t("look.heap.unknown").to_owned());
            }
            if let Some(a) = super::extra::asked() {
                notes.push(format!("\t{}", larp_core::i18n::format("look.heap.asked", &[&heap_name(Some(a))])));
            }
            (
                t("look.heap.label").to_owned(),
                t("look.heap.about").to_owned(),
                super::extra::HEAPS.iter().map(|&mb| (heap_name(Some(mb)), read == Some(Some(mb)))).collect(),
                notes,
            )
        }
        Some(&Item::Start(i)) => {
            let o = &super::extra::STARTS[i];
            let at = super::extra::current(s, i);
            let mut notes = if matches!(
                o.key,
                "display_mode"
                    | "graphics_preset"
                    | "ds_trigger_strength"
                    | "ds_lightbar"
                    | "haptics_gain"
            ) || o.key.starts_with("panel_")
                || (o.key == "ds_haptics" && crate::modules::gameinput::dualsense_haptics_live())
            {
                Vec::new()
            } else {
                vec![t("look.console.next").to_owned()]
            };
            if super::extra::fixed(i) {
                notes.push(larp_core::i18n::format("look.start.fixed_by", &[&o.first.unwrap_or("")]));
            }
            (
                t(&format!("look.start.{}.label", o.key)).to_owned(),
                t(&format!("look.start.{}.about", o.key)).to_owned(),
                o.values.iter().enumerate().map(|(j, v)| (super::extra::name(v.1).to_owned(), j == at)).collect(),
                notes,
            )
        }
        Some(Item::See) => (
            t("look.see.label").to_owned(),
            t("look.see.about").to_owned(),
            menu::SEES.iter().map(|&v| (format!("{v} %"), v == menu::see(s))).collect(),
            Vec::new(),
        ),
        Some(Item::Console) => {
            let chosen = menu::series_s(s);
            let running = crate::console::current() == crate::console::Console::SeriesS;
            let mut notes = vec![t("look.console.next").to_owned()];
            if menu::console_fixed() {
                notes.push(t("look.console.cli").to_owned());
            }
            notes.push(format!("\t{}", larp_core::i18n::format("menu.status.this_run", &[&console_name(running)])));
            (
                t("look.console.label").to_owned(),
                t("look.console.about").to_owned(),
                vec![(console_words[0].clone(), !chosen), (console_words[1].clone(), chosen)],
                notes,
            )
        }
        Some(&Item::Opt(o)) => {
            let opt = &s.opts[o];
            // The default named for whose it is: the game's or the layer's.
            let layer = opt.def.target.layer_default().is_some();
            let short = larp_core::i18n::text(if layer { "menu.value.default" } else { "menu.value.title" });
            let shown = opt.display_text(None);
            let whose = t(if layer { "look.default.layer_name" } else { "look.default.title_name" });
            // "Default (Larp): DLSS ...", the value known after a colon.
            let detail = shown.strip_prefix(short).map(str::trim).and_then(|d| d.strip_prefix('(')).and_then(|d| d.strip_suffix(')'));
            let default_text = match detail {
                Some(d) if !d.is_empty() => format!("{whose}: {d}"),
                _ => whose.to_owned(),
            };
            let mut options = vec![(with_size(s, opt, None, default_text), opt.wanted.is_none())];
            options.extend((0..opt.def.choices.len()).map(|i| (with_size(s, opt, Some(i), opt.display_text(Some(i))), opt.wanted == Some(i))));
            let mut notes = Vec::new();
            if matches!(opt.def.key, "scaling_mode" | "upscaler_mode") {
                let (w, h) = output_size(s);
                notes.push(larp_core::i18n::format("look.res.output", &[&format!("{w} × {h}")]));
                if unused(s, opt) {
                    notes.push(t(if opt.def.key == "scaling_mode" { "look.res.unused_upscaler" } else { "look.res.needs_upscaler" }).to_owned());
                }
            }
            match (&opt.env, opt.def.env) {
                (Some((text, _)), Some(var)) => notes.push(larp_core::i18n::format("menu.effect.env", &[&var, text])),
                _ => {
                    let when = opt.when(s.live);
                    let soon = matches!(when, When::Now | When::Reset);
                    let running = if opt.wanted != opt.running && !soon {
                        larp_core::i18n::format("menu.status.this_run", &[&opt.display_text(opt.running)])
                    } else {
                        super::ours_status(opt.def.target)
                    };
                    // A line after a tab: plain help under the pink note, in white.
                    notes.push(format!("{}\t{running}", super::file::when_localized(when)));
                }
            }
            if opt.env.is_none() {
                // What the first value, the default, is.
                let key = if opt.def.target.layer_default().is_some() { "look.default.layer" } else { "look.default.title" };
                notes.push(format!("	{}", t(key)));
            }
            if s.manager.is_none() && opt.def.target.in_block() {
                notes.push(t("menu.status.no_hooks").to_owned());
            }
            (menu::setting_label(opt.def).to_owned(), menu::setting_about(opt.def).to_owned(), options, notes)
        }
        None => (String::new(), String::new(), Vec::new(), Vec::new()),
    };
    if tabs[tab].sections.iter().any(|s| s.title == "look.section.untested") {
        notes.push(format!("\t{}", t("menu.page_about.untested")));
    }
    let foot_note = match &s.menu.note {
        Some(note) => Some(note.clone()),
        None if pending_any => Some(t("look.pending_restart").to_owned()),
        None => None,
    };
    View {
        chinese,
        title: t("look.title").to_owned(),
        tabs: tabs.iter().map(|t_| upper(t(t_.name), chinese)).collect(),
        tab,
        lines,
        picked,
        help_title: upper(&help_title, chinese),
        help_text,
        options,
        choosing: s.menu.look.choosing,
        notes,
        foot_note,
        pad: s.menu.look.pad,
        ask_reset: s.menu.look.ask_reset,
        see: menu::see(s),
        text: text_size(s).2,
        words: Words {
            options: t("look.options").to_owned(),
            buttons: [
                (upper(t("look.foot.reset_all"), chinese), 'Y'),
                (upper(t("look.foot.reset_default"), chinese), 'X'),
                (upper(t("look.foot.switch_tab"), chinese), 'T'),
                (upper(t("look.foot.select"), chinese), 'A'),
                (upper(t("look.foot.back"), chinese), 'B'),
            ],
            reset_title: upper(t("look.reset.title"), chinese),
            reset_text: t("look.reset.text").to_owned(),
            yes: upper(t("look.reset.yes"), chinese),
            no: upper(t("look.reset.no"), chinese),
        },
    }
}

fn opt_of<'a>(s: &'a State, key: &str) -> Option<&'a super::Opt> {
    s.opts.iter().find(|o| o.def.key == key)
}

/// The value an option has in the file (the environment's first), if any.
fn value_of(opt: &super::Opt) -> Option<f64> {
    match &opt.env {
        Some((_, v)) => Some(*v),
        None => opt.wanted.map(|i| opt.def.choices[i].value),
    }
}

/// The output size chosen (at the next start), else the console's default.
fn output_size(s: &State) -> (u32, u32) {
    match opt_of(s, "resolution").and_then(value_of) {
        Some(v) => larp_game::settings::size_of(v),
        None if crate::console::current() == crate::console::Console::SeriesS => (1920, 1080),
        None => (3840, 2160),
    }
}

/// Whether DLSS or FSR upscales (the default is the layer's DLSS or FSR).
fn upscaler_on(s: &State) -> bool {
    opt_of(s, "upscaler").and_then(value_of).is_none_or(|v| v != 0.0)
}

/// Whether the option does nothing as the others stand.
fn unused(s: &State, opt: &super::Opt) -> bool {
    match opt.def.key {
        "scaling_mode" => upscaler_on(s),
        "upscaler_mode" => !upscaler_on(s),
        _ => false,
    }
}

/// The render size of a value of the render scale or of the upscaler's mode,
/// after its name: "2/3 · 1280 × 720".
fn with_size(s: &State, opt: &super::Opt, pick: Option<usize>, text: String) -> String {
    let (w, h) = output_size(s);
    let size = match opt.def.key {
        "scaling_mode" => {
            let i = match pick {
                Some(i) => Some(i),
                None => opt.title.map(|v| v as usize),
            };
            i.and_then(|i| opt.def.choices.get(i)).and_then(|c| {
                let (a, b) = c.text.split_once('/')?;
                let (a, b): (f64, f64) = (a.parse().ok()?, b.parse().ok()?);
                Some(((w as f64 * a / b).round() as u32, (h as f64 * a / b).round() as u32))
            })
        }
        "upscaler_mode" => {
            let r = match &opt.env {
                Some((_, v)) => *v,
                None => pick.map_or(0.5, |i| opt.def.choices[i].value),
            };
            let side = |x: u32| (((x as f64 * r) / 16.0).round() as u32 * 16).max(16);
            Some((side(w), side(h)))
        }
        _ => None,
    };
    match size {
        Some((a, b)) => format!("{text} · {a} × {b}"),
        None => text,
    }
}

/// Shows the menu as it stands in the new look, from the next present on.
/// False if it cannot be (the caller shows the classic panel).
pub(super) fn show(s: &State) -> bool {
    if s.opts.is_empty() {
        return false;
    }
    let v = view(s);
    // A first painting here, small, tells whether GDI paints at all.
    if paint(&v, 320, 180).is_none() {
        return false;
    }
    larp_gpu::overlay::show_painted(Arc::new(move |w, h| paint(&v, w, h)));
    true
}

// ---------------------------------------------------------------- painting

type Rgb = (u8, u8, u8);

// ITZBINAR's look, the launcher's colours: a deep navy ground darkening to the bottom left, a cyan
// to violet accent, light text, amber for what waits.
const BG_TL: Rgb = (0x10, 0x1C, 0x38);
const BG_TR: Rgb = (0x1D, 0x14, 0x44);
const BG_BL: Rgb = (0x05, 0x08, 0x14);
const BG_BR: Rgb = (0x0B, 0x08, 0x1E);
const SIDEBAR: Rgb = (0x06, 0x09, 0x15);
const CYAN: Rgb = (0x22, 0xD3, 0xEE);
const VIOLET: Rgb = (0x8B, 0x5C, 0xF6);
const WHITE: Rgb = (0xFF, 0xFF, 0xFF);
const TEXT: Rgb = (0xE8, 0xEC, 0xF8);
const DIM: Rgb = (0x8A, 0x94, 0xB3);
const INK: Rgb = (0x08, 0x0C, 0x1A);
const AMBER: Rgb = (0xFB, 0xBF, 0x24);
// Kurdistan's flag, in the corner of the brand.
const FLAG_RED: Rgb = (0xED, 0x20, 0x24);
const FLAG_GREEN: Rgb = (0x27, 0x8E, 0x43);
const FLAG_SUN: Rgb = (0xFE, 0xBD, 0x11);

const TITLE_FACE: &str = "Bahnschrift SemiBold";
const HEAD_FACE: &str = "Bahnschrift SemiBold";
const BODY_FACE: &str = "Segoe UI";
const CHINESE_FACE: &str = "Microsoft YaHei UI";

#[repr(C)]
struct BitmapInfoHeader {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bit_count: u16,
    compression: u32,
    size_image: u32,
    x_pels_per_meter: i32,
    y_pels_per_meter: i32,
    clr_used: u32,
    clr_important: u32,
}

#[repr(C)]
struct BitmapInfo {
    header: BitmapInfoHeader,
    colors: [u32; 1],
}

#[repr(C)]
struct GdiSize {
    cx: i32,
    cy: i32,
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateCompatibleDC(hdc: *mut c_void) -> *mut c_void;
    fn DeleteDC(hdc: *mut c_void) -> i32;
    fn CreateDIBSection(
        hdc: *mut c_void,
        info: *const BitmapInfo,
        usage: u32,
        bits: *mut *mut c_void,
        section: *mut c_void,
        offset: u32,
    ) -> *mut c_void;
    fn SelectObject(hdc: *mut c_void, object: *mut c_void) -> *mut c_void;
    fn DeleteObject(object: *mut c_void) -> i32;
    #[allow(clippy::too_many_arguments)]
    fn CreateFontW(
        height: i32,
        width: i32,
        escapement: i32,
        orientation: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strikeout: u32,
        charset: u32,
        out_precision: u32,
        clip_precision: u32,
        quality: u32,
        pitch_and_family: u32,
        face: *const u16,
    ) -> *mut c_void;
    fn SetBkMode(hdc: *mut c_void, mode: i32) -> i32;
    fn SetTextColor(hdc: *mut c_void, color: u32) -> u32;
    fn TextOutW(hdc: *mut c_void, x: i32, y: i32, text: *const u16, count: i32) -> i32;
    fn GetTextExtentPoint32W(hdc: *mut c_void, text: *const u16, count: i32, size: *mut GdiSize) -> i32;
    fn GdiFlush() -> i32;
}

const TRANSPARENT: i32 = 1;
const ANTIALIASED_QUALITY: u32 = 4;
const DEFAULT_CHARSET: u32 = 1;

type Font = (&'static str, u32, i32);

/// A DIB section to paint on: shapes into its pixels, text with GDI as it
/// comes (GDI leaves the alpha byte of the pixels it touched at 0, which
/// [`Canvas::finish`] makes solid).
struct Canvas {
    dc: *mut c_void,
    bitmap: *mut c_void,
    old: *mut c_void,
    bits: *mut u8,
    w: i32,
    h: i32,
    fonts: HashMap<Font, *mut c_void>,
    chinese: bool,
}

impl Canvas {
    fn new(w: u32, h: u32, chinese: bool) -> Option<Canvas> {
        let info = BitmapInfo {
            header: BitmapInfoHeader {
                size: size_of::<BitmapInfoHeader>() as u32,
                width: w as i32,
                height: -(h as i32),
                planes: 1,
                bit_count: 32,
                compression: 0,
                size_image: 0,
                x_pels_per_meter: 0,
                y_pels_per_meter: 0,
                clr_used: 0,
                clr_important: 0,
            },
            colors: [0],
        };
        // SAFETY: a DC and a DIB section of our own, released in `drop`.
        unsafe {
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            if dc.is_null() {
                return None;
            }
            let mut bits: *mut c_void = std::ptr::null_mut();
            let bitmap = CreateDIBSection(dc, &info, 0, &mut bits, std::ptr::null_mut(), 0);
            if bitmap.is_null() || bits.is_null() {
                DeleteDC(dc);
                return None;
            }
            let old = SelectObject(dc, bitmap);
            SetBkMode(dc, TRANSPARENT);
            Some(Canvas { dc, bitmap, old, bits: bits.cast(), w: w as i32, h: h as i32, fonts: HashMap::new(), chinese })
        }
    }

    fn px(&mut self) -> &mut [u8] {
        // SAFETY: the DIB section's pixels, 4 bytes each, ours while the canvas lives; GDI's
        // drawing so far is finished first.
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, (self.w * self.h * 4) as usize)
        }
    }

    fn font(&mut self, (face, px, weight): Font) -> *mut c_void {
        let face = if self.chinese { CHINESE_FACE } else { face };
        *self.fonts.entry((face, px, weight)).or_insert_with(|| {
            let name: Vec<u16> = face.encode_utf16().chain([0]).collect();
            // SAFETY: a font of our own, deleted in `drop`.
            unsafe { CreateFontW(-(px as i32), 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET, 0, 0, ANTIALIASED_QUALITY, 0, name.as_ptr()) }
        })
    }

    fn width(&mut self, text: &str, font: Font) -> f32 {
        let f = self.font(font);
        let wide: Vec<u16> = text.encode_utf16().collect();
        let mut size = GdiSize { cx: 0, cy: 0 };
        // SAFETY: our DC and font; the text and size are ours.
        unsafe {
            SelectObject(self.dc, f);
            GetTextExtentPoint32W(self.dc, wide.as_ptr(), wide.len() as i32, &mut size);
        }
        size.cx as f32
    }

    /// Text at `x` with its middle at `mid`.
    fn text(&mut self, x: f32, mid: f32, text: &str, font: Font, (r, g, b): Rgb) {
        let f = self.font(font);
        let wide: Vec<u16> = text.encode_utf16().collect();
        let top = mid - font.1 as f32 * if font.0 == BODY_FACE { 0.76 } else { 0.62 };
        // SAFETY: our DC and font; the text is ours.
        unsafe {
            SelectObject(self.dc, f);
            SetTextColor(self.dc, u32::from(r) | u32::from(g) << 8 | u32::from(b) << 16);
            TextOutW(self.dc, x.round() as i32, top.round() as i32, wide.as_ptr(), wide.len() as i32);
        }
    }

    fn text_right(&mut self, right: f32, mid: f32, text: &str, font: Font, rgb: Rgb) {
        let w = self.width(text, font);
        self.text(right - w, mid, text, font, rgb);
    }

    /// `text` cut with "…" to fit `room`.
    fn fitted(&mut self, text: &str, font: Font, room: f32) -> String {
        if self.width(text, font) <= room {
            return text.to_owned();
        }
        let chars: Vec<char> = text.chars().collect();
        for n in (0..chars.len()).rev() {
            let cut = chars[..n].iter().collect::<String>().trim_end().to_owned() + "…";
            if self.width(&cut, font) <= room {
                return cut;
            }
        }
        String::new()
    }

    /// `text` broken into lines no wider than `room`.
    fn wrap(&mut self, text: &str, font: Font, room: f32) -> Vec<String> {
        let mut lines = Vec::new();
        let mut line = String::new();
        let cjk = text.chars().any(|c| larp_core::i18n::char_width(c) > 1);
        let pieces: Vec<String> =
            if cjk { text.chars().map(String::from).collect() } else { text.split_whitespace().map(|w| format!("{w} ")).collect() };
        for p in pieces {
            let next = format!("{line}{p}");
            if !line.is_empty() && self.width(next.trim_end(), font) > room {
                lines.push(line.trim_end().to_owned());
                line = p;
            } else {
                line = next;
            }
        }
        if !line.trim().is_empty() {
            lines.push(line.trim_end().to_owned());
        }
        lines
    }

    /// `rgb` over pixel `(x, y)` by `a`; `solid`: the pixel becomes as solid as that much of it.
    fn put(px: &mut [u8], w: i32, h: i32, x: i32, y: i32, (r, g, b): Rgb, a: f32, solid: bool) {
        if x < 0 || y < 0 || x >= w || y >= h || a <= 0.0 {
            return;
        }
        let a = a.min(1.0);
        let i = (y * w + x) as usize * 4;
        let p = &mut px[i..i + 4];
        p[0] = mix(p[0], b, a);
        p[1] = mix(p[1], g, a);
        p[2] = mix(p[2], r, a);
        if solid {
            let old = if p[3] == 0 { 255.0 } else { f32::from(p[3]) };
            p[3] = (old + (255.0 - old) * a).round().clamp(1.0, 255.0) as u8;
        }
    }

    fn rect(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, rgb: Rgb, a: f32, solid: bool) {
        let (w, h) = (self.w, self.h);
        let px = self.px();
        for y in (y0.floor() as i32).max(0)..(y1.ceil() as i32).min(h) {
            let cy = (y1.min(y as f32 + 1.0) - y0.max(y as f32)).clamp(0.0, 1.0);
            for x in (x0.floor() as i32).max(0)..(x1.ceil() as i32).min(w) {
                let cx = (x1.min(x as f32 + 1.0) - x0.max(x as f32)).clamp(0.0, 1.0);
                Self::put(px, w, h, x, y, rgb, a * cx * cy, solid);
            }
        }
    }

    /// A shape by its signed distance (negative inside) over its box, smoothed at the edge.
    fn shape(&mut self, (x0, y0, x1, y1): (f32, f32, f32, f32), rgb: Rgb, a: f32, solid: bool, d: impl Fn(f32, f32) -> f32) {
        let (w, h) = (self.w, self.h);
        let px = self.px();
        for y in (y0.floor() as i32 - 1).max(0)..(y1.ceil() as i32 + 1).min(h) {
            for x in (x0.floor() as i32 - 1).max(0)..(x1.ceil() as i32 + 1).min(w) {
                let cover = (0.5 - d(x as f32 + 0.5, y as f32 + 0.5)).clamp(0.0, 1.0);
                if cover > 0.0 {
                    Self::put(px, w, h, x, y, rgb, a * cover, solid);
                }
            }
        }
    }

    fn disc(&mut self, cx: f32, cy: f32, r: f32, rgb: Rgb) {
        self.shape((cx - r, cy - r, cx + r, cy + r), rgb, 1.0, true, |px, py| ((px - cx).powi(2) + (py - cy).powi(2)).sqrt() - r);
    }

    fn line(&mut self, (ax, ay): (f32, f32), (bx, by): (f32, f32), t: f32, rgb: Rgb) {
        let (dx, dy) = (bx - ax, by - ay);
        let len2 = (dx * dx + dy * dy).max(1e-6);
        let r = t / 2.0;
        let b = (ax.min(bx) - r, ay.min(by) - r, ax.max(bx) + r, ay.max(by) + r);
        self.shape(b, rgb, 1.0, true, |px, py| {
            let s = (((px - ax) * dx + (py - ay) * dy) / len2).clamp(0.0, 1.0);
            ((px - ax - s * dx).powi(2) + (py - ay - s * dy).powi(2)).sqrt() - r
        });
    }

    /// A chevron pointing left or right, its middle at `(x, y)`, `h` high.
    fn chevron(&mut self, x: f32, y: f32, h: f32, right: bool, rgb: Rgb) {
        let w = h * 0.45 * if right { 1.0 } else { -1.0 };
        let t = (h * 0.13).max(1.4);
        self.line((x - w / 2.0, y - h / 2.0), (x + w / 2.0, y), t, rgb);
        self.line((x + w / 2.0, y), (x - w / 2.0, y + h / 2.0), t, rgb);
    }

    /// A rounded box's signed distance at `(px, py)`: negative inside.
    fn rounded_d((x0, y0, x1, y1): (f32, f32, f32, f32), r: f32, px: f32, py: f32) -> f32 {
        let (cx, cy, hx, hy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0, (x1 - x0) / 2.0, (y1 - y0) / 2.0);
        let r = r.min(hx).min(hy).max(0.0);
        let qx = (px - cx).abs() - hx + r;
        let qy = (py - cy).abs() - hy + r;
        (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r
    }

    /// A rounded box filled with `rgb` at `a`.
    fn rounded(&mut self, b: (f32, f32, f32, f32), r: f32, rgb: Rgb, a: f32, solid: bool) {
        self.shape(b, rgb, a, solid, |px, py| Self::rounded_d(b, r, px, py));
    }

    /// A rounded box's edge, `t` thick, inside its box.
    fn rounded_edge(&mut self, b: (f32, f32, f32, f32), r: f32, t: f32, rgb: Rgb, a: f32) {
        self.shape(b, rgb, a, true, |px, py| {
            let d = Self::rounded_d(b, r, px, py);
            d.max(-(d + t))
        });
    }

    /// A rounded box filled from `left` at its left to `right` at its right.
    fn rounded_gradient(&mut self, b: (f32, f32, f32, f32), r: f32, left: Rgb, right: Rgb, a: f32) {
        let (w, h) = (self.w, self.h);
        let (x0, y0, x1, y1) = b;
        let span = (x1 - x0).max(1.0);
        let px = self.px();
        for y in (y0.floor() as i32 - 1).max(0)..(y1.ceil() as i32 + 1).min(h) {
            for x in (x0.floor() as i32 - 1).max(0)..(x1.ceil() as i32 + 1).min(w) {
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                let cover = (0.5 - Self::rounded_d(b, r, fx, fy)).clamp(0.0, 1.0);
                if cover > 0.0 {
                    let c = mix_rgb(left, right, ((fx - x0) / span).clamp(0.0, 1.0));
                    Self::put(px, w, h, x, y, c, a * cover, true);
                }
            }
        }
    }

    /// The picture as RGBA: GDI's letters (alpha left at 0) made solid.
    fn finish(mut self) -> Vec<[u8; 4]> {
        self.px().chunks_exact(4).map(|p| [p[2], p[1], p[0], if p[3] == 0 { 255 } else { p[3] }]).collect()
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: objects created by `new` and `font`, deselected before deletion.
        unsafe {
            SelectObject(self.dc, self.old);
            for &f in self.fonts.values() {
                DeleteObject(f);
            }
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

fn mix(a: u8, b: u8, t: f32) -> u8 {
    (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round().clamp(0.0, 255.0) as u8
}

fn mix_rgb(a: Rgb, b: Rgb, t: f32) -> Rgb {
    (mix(a.0, b.0, t), mix(a.1, b.1, t), mix(a.2, b.2, t))
}

/// The reference's measures scaled into the picture: `k` reference pixels to one, and the
/// 16:9 area's corner.
#[derive(Clone, Copy)]
struct Geo {
    k: f32,
    ox: f32,
    oy: f32,
    /// The text's own scale ([`TEXTS`]).
    text: f32,
}

impl Geo {
    fn x(&self, v: f32) -> f32 {
        self.ox + v * self.k
    }
    fn y(&self, v: f32) -> f32 {
        self.oy + v * self.k
    }
    fn s(&self, v: f32) -> f32 {
        v * self.k
    }
    fn px(&self, v: f32) -> u32 {
        (v * self.k * self.text).round().max(8.0) as u32
    }
}

/// A row's control at the right of the list, ending at `right`, its middle at `mid`.
#[allow(clippy::too_many_arguments)]
fn draw_control(
    c: &mut Canvas,
    geo: Geo,
    control: Control,
    value: &str,
    values: &[String],
    mid: f32,
    right: f32,
    picked: bool,
    dim: bool,
    font: Font,
    label_end: f32,
    yes_no: (&str, &str),
) {
    let ink = if picked { INK } else if dim { DIM } else { TEXT };
    match control {
        Control::Switch(on) => {
            // The word, then the switch: a capsule, lit cyan to violet when on, its knob at that end.
            let (wd, ht) = (geo.s(64.0), geo.s(30.0));
            let b = (right - wd, mid - ht / 2.0, right, mid + ht / 2.0);
            match (on, picked) {
                (true, false) => c.rounded_gradient(b, ht / 2.0, CYAN, VIOLET, 1.0),
                (true, true) => c.rounded(b, ht / 2.0, INK, 1.0, true),
                (false, false) => c.rounded(b, ht / 2.0, WHITE, 0.14, true),
                (false, true) => c.rounded(b, ht / 2.0, INK, 0.28, true),
            }
            let r = ht / 2.0 - geo.s(4.0);
            let cx = if on { right - ht / 2.0 } else { right - wd + ht / 2.0 };
            c.disc(cx, mid, r, if on || picked { WHITE } else { DIM });
            c.text_right(right - wd - geo.s(16.0), mid, if on { yes_no.0 } else { yes_no.1 }, font, ink);
        }
        Control::Choice => {
            // The value in a pill with an arrow at each end when there are others, and before it
            // its place in the list, "2 / 4".
            let many = values.len() > 1;
            let arrows = if many { geo.s(34.0) } else { geo.s(18.0) };
            let at = values.iter().position(|v| v == value);
            let count = match (at, many) {
                (Some(i), true) => format!("{} / {}", i + 1, values.len()),
                _ => String::new(),
            };
            let small = (BODY_FACE, (font.1 as f32 * 0.8) as u32, 400);
            let count_w = if count.is_empty() { 0.0 } else { c.width(&count, small) + geo.s(18.0) };
            let room = (right - label_end - geo.s(36.0) - count_w - 2.0 * arrows).max(geo.s(120.0));
            let shown = c.fitted(value, font, room);
            let vw = c.width(&shown, font);
            let (pw, ph) = (vw + 2.0 * arrows, geo.s(38.0));
            let b = (right - pw, mid - ph / 2.0, right, mid + ph / 2.0);
            if picked {
                c.rounded(b, ph / 2.0, INK, 0.2, true);
            } else {
                c.rounded(b, ph / 2.0, WHITE, 0.07, true);
            }
            c.text(right - pw + arrows, mid, &shown, font, ink);
            if many {
                let ch = geo.s(14.0);
                let arrow_ink = if picked { INK } else { CYAN };
                c.chevron(right - pw + arrows / 2.0 + geo.s(2.0), mid, ch, false, arrow_ink);
                c.chevron(right - arrows / 2.0 - geo.s(2.0), mid, ch, true, arrow_ink);
            }
            if !count.is_empty() {
                c.text_right(right - pw - geo.s(14.0), mid, &count, small, if picked { INK } else { DIM });
            }
        }
    }
}

/// A button's key and its word at the foot, ending at `right`. Where it begins.
#[allow(clippy::too_many_arguments)]
fn foot_button(c: &mut Canvas, geo: Geo, right: f32, mid: f32, word: &str, key: char, pad: bool, px: u32) -> f32 {
    let r = geo.s(17.0) * geo.text;
    let gap = geo.s(12.0) * geo.text;
    let key_font = (HEAD_FACE, geo.px(18.0), 600);
    let font = (HEAD_FACE, px, 400);
    let ww = c.width(word, font);
    // The word at the right, its key before it: a key cap, or the pad's round button.
    c.text(right - ww, mid, word, font, TEXT);
    let kr = right - ww - gap;
    let cap = |c: &mut Canvas, k: &str| {
        let kw = c.width(k, key_font);
        let key_w = (kw + geo.s(22.0)).max(2.0 * r);
        let b = (kr - key_w, mid - r, kr, mid + r);
        c.rounded(b, geo.s(8.0), WHITE, 0.08, true);
        c.rounded_edge(b, geo.s(8.0), geo.s(1.6).max(1.0), CYAN, 0.7);
        c.text(kr - key_w + (key_w - kw) / 2.0, mid, k, key_font, WHITE);
        key_w
    };
    let key_w = if key == 'T' {
        cap(c, if pad { "LB / RB" } else { "Q / E" })
    } else if pad {
        let cx = kr - r;
        c.disc(cx, mid, r, WHITE);
        let k = key.to_string();
        let kf = (HEAD_FACE, geo.px(20.0), 600);
        let kw = c.width(&k, kf);
        c.text(cx - kw / 2.0, mid, &k, kf, INK);
        2.0 * r
    } else {
        cap(
            c,
            match key {
                'A' => "ENTER",
                'X' => "SPACE",
                'Y' => "F",
                _ => "ESC",
            },
        )
    };
    kr - key_w
}

/// The picture of `v` for an output `w` x `h`: ITZBINAR's menu. A sidebar at the left with the
/// brand, Kurdistan's flag and the tabs one under another; the tab's rows in the middle under
/// its name, each a rounded card (the one picked lit cyan to violet); what the row does in a
/// card at the right; the keys along the foot.
fn paint(v: &View, w: u32, h: u32) -> Option<(u32, u32, Vec<[u8; 4]>)> {
    if w < 64 || h < 36 {
        return None;
    }
    let mut c = Canvas::new(w, h, v.chinese)?;
    let k = (w as f32 / 1920.0).min(h as f32 / 1080.0);
    let geo = Geo { k, ox: (w as f32 - 1920.0 * k) / 2.0, oy: (h as f32 - 1080.0 * k) / 2.0, text: v.text };
    // The ground: navy, lighter and bluer at the top left, violet at the top right, see-through.
    {
        let alpha = (255.0 * (1.0 - f32::from(v.see) / 100.0)).round() as u8;
        let (fw, fh) = ((w.max(2) - 1) as f32, (h.max(2) - 1) as f32);
        let px = c.px();
        for y in 0..h as usize {
            let t = y as f32 / fh;
            let (l, r) = (mix_rgb(BG_TL, BG_BL, t), mix_rgb(BG_TR, BG_BR, t));
            for x in 0..w as usize {
                let col = mix_rgb(l, r, x as f32 / fw);
                let i = (y * w as usize + x) * 4;
                px[i..i + 4].copy_from_slice(&[col.2, col.1, col.0, alpha]);
            }
        }
    }
    let line_t = geo.s(1.5).max(1.0);
    let head_font = (HEAD_FACE, geo.px(46.0), 600);
    let section_font = (HEAD_FACE, geo.px(19.0), 600);
    let tab_font = (HEAD_FACE, geo.px(24.0), 400);
    let tab_on = (HEAD_FACE, geo.px(24.0), 600);
    let label_font = (BODY_FACE, geo.px(23.0), 400);
    let label_on = (BODY_FACE, geo.px(23.0), 600);
    let help_title_font = (HEAD_FACE, geo.px(32.0), 600);
    let help_font = (BODY_FACE, geo.px(22.0), 400);
    let help_strong = (BODY_FACE, geo.px(22.0), 600);

    // The sidebar, a little darker and more solid than the ground, to the picture's left edge.
    let side = geo.x(330.0);
    c.rect(0.0, 0.0, side, h as f32, SIDEBAR, 0.75, true);
    c.rect(side - line_t, 0.0, side, h as f32, WHITE, 0.07, true);
    // The brand: ITZ in cyan, BINAR in white; what the menu is under it; the flag beside.
    let brand = (TITLE_FACE, geo.px(46.0), 700);
    let (bx, by) = (geo.x(40.0), geo.y(70.0));
    c.text(bx, by, "ITZ", brand, CYAN);
    let iw = c.width("ITZ", brand);
    c.text(bx + iw, by, "BINAR", brand, WHITE);
    let subtitle = if v.chinese { v.title.clone() } else { v.title.split_whitespace().last().unwrap_or("").to_owned() };
    c.text(bx + geo.s(2.0), geo.y(112.0), &subtitle, (HEAD_FACE, geo.px(18.0), 600), DIM);
    {
        let (fx, fy, fw, fh) = (geo.x(250.0), geo.y(103.0), geo.s(42.0), geo.s(8.0));
        c.rect(fx, fy, fx + fw, fy + fh, FLAG_RED, 1.0, true);
        c.rect(fx, fy + fh, fx + fw, fy + 2.0 * fh, WHITE, 1.0, true);
        c.rect(fx, fy + 2.0 * fh, fx + fw, fy + 3.0 * fh, FLAG_GREEN, 1.0, true);
        c.disc(fx + fw / 2.0, fy + 1.5 * fh, fh * 0.42, FLAG_SUN);
    }
    // The tabs, one under another; the one shown a cyan to violet card with dark letters.
    let (tab_top, tab_bottom) = (170.0f32, 930.0f32);
    let n = v.tabs.len().max(1) as f32;
    let step = ((tab_bottom - tab_top) / n).min(58.0);
    for (i, name) in v.tabs.iter().enumerate() {
        let y0 = tab_top + i as f32 * step;
        let mid = geo.y(y0 + step / 2.0);
        let name = c.fitted(name, tab_on, geo.s(240.0));
        if i == v.tab {
            let b = (geo.x(22.0), geo.y(y0 + 5.0), geo.x(306.0), geo.y(y0 + step - 5.0));
            c.rounded_gradient(b, geo.s(12.0), CYAN, VIOLET, 1.0);
            c.text(geo.x(46.0), mid, &name, tab_on, INK);
        } else {
            c.text(geo.x(46.0), mid, &name, tab_font, DIM);
        }
    }
    c.text(geo.x(40.0), geo.y(1040.0), "made by itzbinar", (BODY_FACE, geo.px(16.0), 400), DIM);

    // The tab's name over the list, where the row picked is in it at the right, a line under.
    let (lx0, lx1): (f32, f32) = (380.0, 1180.0);
    if let Some(name) = v.tabs.get(v.tab) {
        c.text(geo.x(lx0), geo.y(80.0), name, head_font, WHITE);
    }
    c.rounded_gradient((geo.x(lx0), geo.y(116.0), geo.x(lx0 + 160.0), geo.y(116.0) + geo.s(3.0).max(1.0)), geo.s(1.5), CYAN, VIOLET, 1.0);
    c.rect(geo.x(lx0 + 160.0), geo.y(116.0), geo.x(lx1), geo.y(116.0) + line_t, WHITE, 0.08, true);

    // The list: rows 64 high, a section's name 52 high with 16 before it; it scrolls.
    let (top, bottom): (f32, f32) = (146.0, 948.0);
    let mut ys: Vec<(f32, f32)> = Vec::with_capacity(v.lines.len());
    let mut y = top;
    for (i, l) in v.lines.iter().enumerate() {
        let tall = if matches!(l, Line::Heading(_)) {
            if i > 0 {
                y += 16.0;
            }
            52.0
        } else {
            64.0
        };
        ys.push((y, y + tall));
        y += tall;
    }
    let content_end = y;
    let mut scroll: f32 = 0.0;
    if let Some(&(_, end)) = ys.get(v.picked) {
        let at = v.picked;
        let first = if at > 0 && matches!(v.lines[at - 1], Line::Heading(_)) { at - 1 } else { at };
        if end > bottom {
            scroll = end - bottom;
        }
        if ys[first].0 - scroll < top {
            scroll = ys[first].0 - top;
        }
    }
    scroll = scroll.clamp(0.0, (content_end - bottom).max(0.0));
    let yes_no = (t("menu.choice.on"), t("menu.choice.off"));
    let mut counter = (0, 0);
    for (i, (l, &(y0, y1))) in v.lines.iter().zip(&ys).enumerate() {
        if matches!(l, Line::Row { .. }) {
            counter.1 += 1;
            if i == v.picked {
                counter.0 = counter.1;
            }
        }
        let (y0, y1) = (y0 - scroll, y1 - scroll);
        if y0 < top - 0.5 || y1 > bottom + 0.5 {
            continue;
        }
        // A section's name is not left at the foot without its first row.
        if matches!(l, Line::Heading(_)) && ys.get(i + 1).is_some_and(|&(_, next)| next - scroll > bottom + 0.5) {
            continue;
        }
        match l {
            Line::Heading(title) => {
                let mid = geo.y(y0 + 32.0);
                c.text(geo.x(lx0 + 4.0), mid, title, section_font, CYAN);
                let tw = c.width(title, section_font);
                c.rect(geo.x(lx0 + 4.0) + tw + geo.s(16.0), mid, geo.x(lx1), mid + line_t, WHITE, 0.1, true);
            }
            Line::Row { label, value, values, control, dim, pending } => {
                let picked = i == v.picked;
                let mid = geo.y((y0 + y1) / 2.0);
                let b = (geo.x(lx0), geo.y(y0 + 4.0), geo.x(lx1), geo.y(y1 - 4.0));
                if picked {
                    c.rounded_gradient(b, geo.s(14.0), CYAN, VIOLET, 1.0);
                } else {
                    c.rounded(b, geo.s(14.0), WHITE, 0.045, true);
                }
                if *pending {
                    c.disc(geo.x(lx0 + 12.0), mid, geo.s(4.0), if picked { INK } else { AMBER });
                }
                let (lf, ink) = if picked { (label_on, INK) } else { (label_font, if *dim { DIM } else { TEXT }) };
                let label = c.fitted(label, lf, geo.s(440.0));
                c.text(geo.x(lx0 + 26.0), mid, &label, lf, ink);
                let label_end = geo.x(lx0 + 26.0) + c.width(&label, lf);
                draw_control(&mut c, geo, *control, value, values, mid, geo.x(lx1 - 22.0), picked, *dim, label_font, label_end, yes_no);
            }
        }
    }
    // Where the row picked is in the tab, at the right of its name: "17 / 24".
    if counter.0 > 0 {
        let cf = (HEAD_FACE, geo.px(22.0), 400);
        let all = format!(" / {}", counter.1);
        let here = counter.0.to_string();
        let aw = c.width(&all, cf);
        c.text_right(geo.x(lx1), geo.y(84.0), &all, cf, DIM);
        c.text_right(geo.x(lx1) - aw, geo.y(84.0), &here, (HEAD_FACE, geo.px(22.0), 600), CYAN);
    }
    // More above or below: a thin bar at the list's right, as long as the part shown.
    let total = content_end - top;
    if total > bottom - top + 0.5 {
        let (bx0, bx1) = (geo.x(1192.0), geo.x(1197.0));
        let shown = (bottom - top) / total;
        let t0 = top + (bottom - top) * (scroll / total);
        let t1 = (t0 + (bottom - top) * shown).min(bottom);
        c.rounded((bx0, geo.y(top), bx1, geo.y(bottom)), geo.s(2.5), WHITE, 0.06, true);
        c.rounded((bx0, geo.y(t0), bx1, geo.y(t1)), geo.s(2.5), CYAN, 0.8, true);
    }

    // What the row does, in a card at the right: its title, a short cyan to violet line, the
    // text, the values to choose from, then the notes in amber.
    let card = (geo.x(1228.0), geo.y(top), geo.x(1884.0), geo.y(bottom));
    c.rounded(card, geo.s(22.0), WHITE, 0.045, true);
    c.rounded_edge(card, geo.s(22.0), line_t, WHITE, 0.08);
    let (hx0, hx1): (f32, f32) = (1266.0, 1846.0);
    let mut hy = top + 56.0;
    for l in c.wrap(&v.help_title, help_title_font, geo.s(hx1 - hx0)).into_iter().take(2) {
        c.text(geo.x(hx0), geo.y(hy), &l, help_title_font, WHITE);
        hy += 40.0;
    }
    c.rounded_gradient((geo.x(hx0), geo.y(hy - 8.0), geo.x(hx0 + 120.0), geo.y(hy - 8.0) + geo.s(3.0).max(1.0)), geo.s(1.5), CYAN, VIOLET, 1.0);
    hy += 34.0;
    let step = 34.0;
    for l in c.wrap(&v.help_text, help_font, geo.s(hx1 - hx0)) {
        if hy > bottom - 30.0 {
            break;
        }
        c.text(geo.x(hx0), geo.y(hy), &l, help_font, TEXT);
        hy += step;
    }
    if v.options.len() > 1 {
        hy += 18.0;
        c.text(geo.x(hx0), geo.y(hy), &v.words.options, (HEAD_FACE, geo.px(18.0), 600), DIM);
        hy += 40.0;
        for (n, (o, current)) in v.options.iter().enumerate() {
            if hy > bottom - 30.0 {
                break;
            }
            if v.choosing == Some(n) {
                let b = (geo.x(hx0 - 10.0), geo.y(hy - 19.0), geo.x(hx1 + 10.0), geo.y(hy + 19.0));
                c.rounded(b, geo.s(10.0), WHITE, 0.1, true);
                c.rounded((geo.x(hx0 - 10.0), geo.y(hy - 13.0), geo.x(hx0 - 5.0), geo.y(hy + 13.0)), geo.s(2.5), CYAN, 1.0, true);
            }
            if *current {
                c.disc(geo.x(hx0 + 8.0), geo.y(hy), geo.s(5.0), CYAN);
            }
            c.text(geo.x(hx0 + 26.0), geo.y(hy), o, if *current { help_strong } else { help_font }, if *current { CYAN } else { TEXT });
            hy += 38.0;
        }
    }
    if !v.notes.is_empty() {
        hy += 18.0;
        for note in &v.notes {
            // A line after a tab: plain help under the amber warning, in the text's colour.
            let (warn, plain) = note.split_once('\t').unwrap_or((note.as_str(), ""));
            for (part, ink, f) in [(warn, AMBER, (BODY_FACE, geo.px(21.0), 600)), (plain, TEXT, help_font)] {
                for l in c.wrap(part, f, geo.s(hx1 - hx0)) {
                    if hy > bottom - 30.0 {
                        break;
                    }
                    c.text(geo.x(hx0), geo.y(hy), &l, f, ink);
                    hy += step;
                }
            }
        }
    }

    // The foot: a line over it, what the menu says at the left, the keys at the right.
    c.rect(side, geo.y(972.0), w as f32, geo.y(972.0) + line_t, WHITE, 0.07, true);
    let foot_mid = geo.y(1024.0);
    let foot_px = geo.px(24.0);
    let mut right = geo.x(1884.0);
    for (word, key) in v.words.buttons.iter().rev() {
        right = foot_button(&mut c, geo, right, foot_mid, word, *key, v.pad, foot_px);
        right -= geo.s(30.0);
    }
    if let Some(note) = &v.foot_note {
        let f = (BODY_FACE, geo.px(21.0), 600);
        let room = (right - geo.x(lx0)).max(geo.s(200.0));
        let note = c.fitted(note, f, room);
        c.disc(geo.x(lx0 + 6.0), foot_mid, geo.s(4.0), AMBER);
        c.text(geo.x(lx0 + 20.0), foot_mid, &note, f, AMBER);
    }

    // Reset the tab? A card in the middle over all of it, the rest darkened.
    if v.ask_reset {
        c.rect(0.0, 0.0, w as f32, h as f32, (0x03, 0x05, 0x0C), 0.86, true);
        let b = (geo.x(460.0), geo.y(300.0), geo.x(1460.0), geo.y(760.0));
        c.rounded(b, geo.s(26.0), BG_TL, 1.0, true);
        c.rounded_edge(b, geo.s(26.0), geo.s(2.0).max(1.0), CYAN, 0.5);
        let big = (HEAD_FACE, geo.px(52.0), 600);
        let mut yy = 390.0;
        for l in c.wrap(&v.words.reset_title, big, geo.s(880.0)) {
            c.text(geo.x(520.0), geo.y(yy), &l, big, WHITE);
            yy += 60.0;
        }
        c.rounded_gradient((geo.x(520.0), geo.y(yy - 18.0), geo.x(700.0), geo.y(yy - 18.0) + geo.s(3.0).max(1.0)), geo.s(1.5), CYAN, VIOLET, 1.0);
        let mut ty = yy + 30.0;
        for l in c.wrap(&v.words.reset_text, help_font, geo.s(880.0)) {
            c.text(geo.x(520.0), geo.y(ty), &l, help_font, TEXT);
            ty += 34.0;
        }
        let mut right = geo.x(1410.0);
        right = foot_button(&mut c, geo, right, geo.y(710.0), &v.words.no, 'B', v.pad, foot_px);
        right -= geo.s(30.0);
        foot_button(&mut c, geo, right, geo.y(710.0), &v.words.yes, 'A', v.pad, foot_px);
    }
    Some((w, h, c.finish()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn untested_tabs() {
        assert_eq!(untested_tab("shadow_soft_shadows"), 1);
        assert_eq!(untested_tab("rt_local_shadows"), 1);
        assert_eq!(untested_tab("water_quality"), 3);
        assert_eq!(untested_tab("texture_distance_hd_models"), 2);
        assert_eq!(untested_tab("object_detail_distance"), 2);
        assert_eq!(untested_tab("lighting_quality"), 0);
    }

    #[test]
    fn controls_tab_includes_keyboard_driving_toggle() {
        let controls = LAYOUT
            .iter()
            .find(|(tab, _)| *tab == "look.tab.controls")
            .expect("controls tab");
        assert!(
            controls
                .1
                .iter()
                .any(|(_, items)| items.contains(&"*keyboard_driving"))
        );
    }

    fn sample(ask_reset: bool) -> View {
        let row = |label: &str, control| Line::Row {
            label: label.into(),
            value: "b".into(),
            values: vec!["a".into(), "b".into()],
            control,
            dim: false,
            pending: true,
        };
        View {
            chinese: false,
            title: "ITZBINAR SETTINGS".into(),
            tabs: ["Display", "Controls", "Keys", "HUD", "Memory", "Upscaling", "Frames", "Quality", "Shadows", "Textures", "Water"]
                .map(String::from)
                .to_vec(),
            tab: 5,
            lines: vec![
                Line::Heading("UPSCALER".into()),
                row("Upscaler", Control::Choice),
                row("Scaling mode", Control::Choice),
                row("Upscaler mode", Control::Choice),
                row("Sharpening", Control::Switch(true)),
                Line::Heading("DETAIL".into()),
                row("Anti-aliasing (TAA)", Control::Switch(false)),
                row("Texture detail", Control::Choice),
            ],
            picked: 3,
            help_title: "UPSCALER MODE".into(),
            help_text: "How large the title renders before the upscaler brings it to the output: quality renders the most pixels, performance the fewest. Takes effect at once.".into(),
            options: vec![("quality".into(), false), ("balanced".into(), true), ("performance".into(), false)],
            choosing: None,
            notes: vec!["Frame generation needs an upscaler.\tDLSS, FSR or DittoSR.".into()],
            foot_note: Some("Some changes take effect at the next start.".into()),
            pad: false,
            ask_reset,
            see: 20,
            text: 1.0,
            words: Words {
                options: "Options".into(),
                buttons: [('Y', "RESET ALL"), ('X', "RESET"), ('T', "TAB"), ('A', "SELECT"), ('B', "BACK")].map(|(k, w)| (w.to_owned(), k)),
                reset_title: "RESET THIS TAB?".into(),
                reset_text: "Every option of the tab goes back to its default.".into(),
                yes: "YES".into(),
                no: "NO".into(),
            },
        }
    }

    #[test]
    fn paints() {
        for ask in [false, true] {
            let (w, h, px) = paint(&sample(ask), 1280, 720).expect("painted");
            assert_eq!(px.len(), (w * h) as usize);
            assert!(px.iter().any(|p| p[3] == 255));
        }
        // The background is see-through.
        let (_, _, px) = paint(&sample(false), 1280, 720).unwrap();
        assert!(px.iter().any(|p| p[3] == 204));
    }

    /// A picture of the look in `LARP_MENU_SHOT` (a .ppm file), to compare with Darner's.
    #[test]
    #[ignore = "writes a picture; run with LARP_MENU_SHOT"]
    fn look_picture() {
        let Some(path) = std::env::var_os("LARP_MENU_SHOT") else { return };
        // The menu, then the reset question over it, beside it (`<path>.reset.ppm`); each over a
        // grey game so the see-through ground shows as it will.
        let keys = {
            let mut v = sample(false);
            let key = |label: &str, value: &str| Line::Row {
                label: label.into(),
                value: value.into(),
                values: vec![value.into()],
                control: Control::Choice,
                dim: false,
                pending: false,
            };
            v.tab = 2;
            v.lines = vec![
                Line::Heading("LAYOUT".into()),
                Line::Row {
                    label: "Controls profile".into(),
                    value: "Classic PC".into(),
                    values: vec!["Classic PC".into(), "Modern".into(), "Custom".into()],
                    control: Control::Choice,
                    dim: false,
                    pending: false,
                },
                Line::Row {
                    label: "Mouse & keyboard".into(),
                    value: "on".into(),
                    values: vec!["off".into(), "on".into()],
                    control: Control::Switch(true),
                    dim: false,
                    pending: false,
                },
                Line::Heading("KEY BINDINGS".into()),
                key("Move forward / Gas", "W"),
                key("Move backward / Brake", "S"),
                key("Move left / Steer left", "A"),
                key("Move right / Steer right", "D"),
                key("Jump / Confirm (A)", "Space"),
                key("Melee (X)", "Press a key…"),
                key("Crouch / Back (B)", "Ctrl"),
            ];
            v.picked = 9;
            v.help_title = "MELEE (X)".into();
            v.help_text = "The pad's X: melee on foot.".into();
            v.options = Vec::new();
            v.notes = vec!["Press any keyboard key or Mouse 3/4/5 to bind it. Esc cancels; Delete clears the binding.".into()];
            v.foot_note = None;
            v
        };
        let shots = [
            (sample(false), std::path::PathBuf::from(&path)),
            (sample(true), std::path::PathBuf::from(format!("{}.reset.ppm", path.to_string_lossy()))),
            (keys, std::path::PathBuf::from(format!("{}.keys.ppm", path.to_string_lossy()))),
        ];
        for (view, out) in shots {
            let (w, h, px) = paint(&view, 1920, 1080).unwrap();
            let mut ppm = format!("P6\n{w} {h}\n255\n").into_bytes();
            for p in px {
                let a = f32::from(p[3]) / 255.0;
                for ch in &p[..3] {
                    ppm.push((f32::from(*ch) * a + 96.0 * (1.0 - a)).round() as u8);
                }
            }
            std::fs::write(out, ppm).unwrap();
        }
    }
}
