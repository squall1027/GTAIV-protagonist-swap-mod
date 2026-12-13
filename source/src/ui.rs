//! The mod's menu: the menu key (F4 by default, set in the menu or the ini; or RB + D-pad Right
//! on an Xbox pad) opens and closes it. It is a small
//! window of its own laid over the game window (topmost, never focused, mouse passes through),
//! drawn with plain Windows drawing, so it is the same on every runtime and never touches the
//! game's picture. Every change applies at once and is written to protagonist-swap.ini.
//!
//! Since alpha 1.5 it has two screens. The main one has a card for each lead: who they play as,
//! and under it that character's outfit and the wardrobe switch; a third card holds what is for
//! both. "Plays as" is changed in the picker (Enter or A): a list of every character, in groups,
//! with a search that is typed into. Left and Right on "plays as" step through the lead and the
//! main cast only, or through everyone when the "quick cycle" switch is on. Keyboard, Xbox pad
//! and the mouse wheel (in the picker) drive it. The maker's line sits at the bottom right.
//!
//! How it looks was settled on a web mock-up of these two screens (mockup\before-after.html),
//! reworked with unslop by Damir Sokolovsky (@heydamir, CC BY 4.0,
//! https://github.com/heydamir/unslop): everything on a 4 px grid, neutral greys, the mod's pink
//! only as a tick at the place chosen, values at the right behind dotted leaders (a casting
//! sheet), keys shown as keycaps, one plain line that says what the chosen row does.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering::Relaxed};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, ClientToScreen, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen, CreateRoundRectRgn,
    CreateSolidBrush, DeleteDC, DeleteObject, EndPaint,
    FillRect, GetTextExtentPoint32W, HDC, InvalidateRect, PAINTSTRUCT, PS_SOLID, RoundRect, SelectObject, SetBkMode,
    SRCCOPY, SetPixelV, SetTextColor, SetWindowRgn, TextOutW, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_BACK, VK_DOWN, VK_ESCAPE, VK_F, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_SPACE, VK_TAB, VK_UP,
};
use windows_sys::Win32::UI::Input::XboxController::{
    XINPUT_GAMEPAD_A, XINPUT_GAMEPAD_B, XINPUT_GAMEPAD_DPAD_DOWN, XINPUT_GAMEPAD_DPAD_LEFT, XINPUT_GAMEPAD_DPAD_RIGHT,
    XINPUT_GAMEPAD_DPAD_UP, XINPUT_GAMEPAD_RIGHT_SHOULDER, XINPUT_GAMEPAD_X, XINPUT_GAMEPAD_Y, XINPUT_STATE, XInputGetState,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DispatchMessageW, EnumWindows, GetClientRect,
    GetForegroundWindow, GetWindowThreadProcessId, HWND_TOPMOST, IsWindowVisible, LWA_ALPHA, MSG, MSLLHOOKSTRUCT,
    MsgWaitForMultipleObjects, PM_REMOVE, PeekMessageW, QS_ALLINPUT, RegisterClassW, SW_HIDE, SWP_NOACTIVATE,
    SWP_SHOWWINDOW, SetLayeredWindowAttributes, SetWindowPos, SetWindowsHookExW, ShowWindow, TranslateMessage,
    UnhookWindowsHookEx, WH_MOUSE_LL, WM_MOUSEWHEEL, WM_PAINT, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::settings::{self, Group, Wardrobe};

static OPEN: AtomicBool = AtomicBool::new(false);
/// The place in the main screen's items.
static ROW: AtomicUsize = AtomicUsize::new(0);
static OVERLAY: AtomicUsize = AtomicUsize::new(0);
/// The picker: 0 closed, 1 open for Lucia, 2 for Jason; the place among its entries; what has
/// been typed into its search; what the mouse wheel has turned since it was last read.
static PICK: AtomicUsize = AtomicUsize::new(0);
static PICK_AT: AtomicUsize = AtomicUsize::new(0);
/// The outfit picker (Enter on the outfit row): 0 closed, else lead+1; the place among its
/// looks; and the digits typed to quick-jump to a look number.
static OPICK: AtomicUsize = AtomicUsize::new(0);
static OPICK_AT: AtomicUsize = AtomicUsize::new(0);
static JUMP: Mutex<String> = Mutex::new(String::new());
static QUERY: Mutex<String> = Mutex::new(String::new());
/// Whether the picker's search is being typed into (Tab turns it on and off). Off: letters do
/// nothing and D removes the favorite under the cursor; on: every letter goes into the search.
/// This keeps D and F from fighting with the search (asked for 2026-12-08).
static SEARCH_ON: AtomicBool = AtomicBool::new(false);
static WHEEL: AtomicI32 = AtomicI32::new(0);
/// Whether the menu was last driven with the pad: the key hints then name the pad's buttons.
static PAD: AtomicBool = AtomicBool::new(false);
/// The one change notice (asked for 2026-12-08): only the last operation is kept, so rapid
/// switching replaces it instead of piling notices up. It shows for a moment, then the usual
/// help line comes back.
static TOAST: Mutex<Option<(String, std::time::Instant)>> = Mutex::new(None);

fn toast(text: String) {
    if let Ok(mut t) = TOAST.lock() {
        *t = Some((text, std::time::Instant::now() + std::time::Duration::from_millis(1800)));
    }
}

/// The notice still to show, if any; clears it once its moment has passed.
fn toast_now() -> Option<String> {
    let mut t = TOAST.lock().ok()?;
    match t.as_ref() {
        Some((s, until)) if std::time::Instant::now() < *until => Some(s.clone()),
        _ => {
            *t = None;
            None
        }
    }
}

/// Whether a notice is on screen now (for the redraw when it appears or expires).
fn toast_on() -> bool {
    TOAST.lock().map(|t| t.as_ref().is_some_and(|(_, u)| std::time::Instant::now() < *u)).unwrap_or(false)
}

/// The notice for a change of the lead's character or outfit: their name and the outfit now.
pub fn toast_change(lead: usize, en: &str, zh: &str) {
    let (name, look) = (settings::character(lead).name, settings::look(lead));
    let text = if settings::zh() { format!("{name}・服裝 {look} {}", tr(en, zh)) } else { format!("{name} · outfit {look} {}", tr(en, zh)) };
    toast(text);
}

pub fn is_open() -> bool {
    OPEN.load(Relaxed)
}

/// Whether the picker is open: every key, and the mouse wheel, is the menu's then.
pub fn picking() -> bool {
    OPEN.load(Relaxed) && (PICK.load(Relaxed) != 0 || OPICK.load(Relaxed) != 0)
}

/// Whether the outfit picker (not the character one) is open.
fn outfit_picking() -> bool {
    OPEN.load(Relaxed) && OPICK.load(Relaxed) != 0
}

// The colours: one neutral ramp for the surfaces and the three kinds of text, the mod's pink
// as the only accent (a tick at the place chosen, the search's caret), amber for a caution.
const PAGE: u32 = rgb(0x14, 0x14, 0x15);
const CARD: u32 = rgb(0x19, 0x19, 0x1B);
const RAISED: u32 = rgb(0x23, 0x23, 0x25);
/// The primary text at 8% over the page, and a raised surface's top edge.
const HAIR: u32 = rgb(0x25, 0x25, 0x26);
const SHINE: u32 = rgb(0x30, 0x30, 0x32);
const DOTS: u32 = rgb(0x37, 0x37, 0x39);
const TEXT: u32 = rgb(0xED, 0xED, 0xED);
const SECOND: u32 = rgb(0xA1, 0xA1, 0xA6);
const MUTED: u32 = rgb(0x85, 0x85, 0x8B);
const ACCENT: u32 = rgb(0xE0, 0x38, 0x7F);
const CAUTION: u32 = rgb(0xD9, 0xA0, 0x5B);

// The measures, all on a 4 px grid.
const WIDTH: i32 = 560;
const HEAD_H: i32 = 48;
const EDGE: i32 = 20;
/// A card: 8 px from the window's edge, 4 px of padding, its rows 12 px further in.
const CARD_X: i32 = 8;
const CARD_W: i32 = WIDTH - 2 * CARD_X;
const ITEM_X: i32 = CARD_X + 4;
const ITEM_W: i32 = CARD_W - 8;
const ROLE_H: i32 = 76;
const ROW_H: i32 = 32;
const FOOT_H: i32 = 76;
const PICK_ROWS: usize = 10;
const PICK_TOP: i32 = HEAD_H + 12 + 36 + 4;
const PICK_HEIGHT: i32 = PICK_TOP + PICK_ROWS as i32 * ROW_H + 4 + 44;
/// The tallest the window gets (both cards open, the quick-cycle row among them).
const MOST_HEIGHT: i32 = 760;
/// The maker's line at the main screen's bottom right (asked for 2026-12-08).
const CREDIT: &str = "By : Seifer.Tong";

const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    r as u32 | (g as u32) << 8 | (b as u32) << 16
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// The menu's text in its language: Traditional Chinese or English.
fn tr<'a>(en: &'a str, zh: &'a str) -> &'a str {
    if settings::zh() { zh } else { en }
}

/// What can be chosen on the main screen. A lead who is themselves has only "plays as".
#[derive(Clone, Copy, PartialEq)]
enum Item {
    Plays(usize),
    Outfit(usize),
    Wardrobe(usize),
    Body(usize),
    Moves(usize),
    Places,
    Mod,
    Lang,
    Quick,
    Key,
}

/// The items under a lead's "plays as": none while the lead is themselves; the body switch only
/// where it is offered at all, and never for the other lead (a ped of that model is that lead's).
fn under(lead: usize) -> Vec<Item> {
    let key = settings::character(lead).key;
    // Themselves: their own model's outfits can be picked too (asked for 2026-12-08); no body
    // switch (it is already their own body).
    let mut list = vec![Item::Outfit(lead), Item::Wardrobe(lead)];
    if key != 0 && settings::BODY_SWITCH && !settings::LEAD_KEYS.contains(&key) {
        list.push(Item::Body(lead));
    }
    // Alpha 2.1: a lead as themselves can still fight like the other lead.
    list.push(Item::Moves(lead));
    list
}

fn items() -> Vec<Item> {
    let mut list = Vec::new();
    for lead in 0..settings::LEADS {
        list.push(Item::Plays(lead));
        list.extend(under(lead));
    }
    list.extend([Item::Places, Item::Mod, Item::Lang, Item::Quick, Item::Key]);
    list
}

/// Where everything of the main screen is: each item's place, each card's, and the height.
fn layout() -> (Vec<(Item, RECT)>, Vec<RECT>, i32) {
    let (mut places, mut cards) = (Vec::new(), Vec::new());
    let item = |y: i32, h: i32| RECT { left: ITEM_X, top: y, right: ITEM_X + ITEM_W, bottom: y + h };
    let mut y = HEAD_H + 8;
    let mut card = |rows: Vec<(Item, i32)>, y: &mut i32| {
        let top = *y;
        *y += 4;
        for (it, h) in rows {
            places.push((it, item(*y, h)));
            *y += h;
        }
        *y += 4;
        cards.push(RECT { left: CARD_X, top, right: CARD_X + CARD_W, bottom: *y });
        *y += 8;
    };
    for lead in 0..settings::LEADS {
        let mut rows = vec![(Item::Plays(lead), ROLE_H)];
        rows.extend(under(lead).into_iter().map(|it| (it, ROW_H)));
        card(rows, &mut y);
    }
    card(vec![(Item::Places, ROW_H), (Item::Mod, ROW_H), (Item::Lang, ROW_H), (Item::Quick, ROW_H), (Item::Key, ROW_H)], &mut y);
    (places, cards, y + FOOT_H)
}

/// The window's height now: the main screen's, or the picker's.
fn height() -> i32 {
    if picking() { PICK_HEIGHT } else { layout().2.min(MOST_HEIGHT) }
}

fn lead_name(lead: usize) -> &'static str {
    ["Lucia", "Jason"][lead]
}

/// The first word of the name of the character a lead plays as ("Brian", "Donatello").
fn short_name(lead: usize) -> String {
    let c = settings::character(lead);
    c.name.split(' ').next().unwrap_or(c.name).chars().take(14).collect()
}

/// The name a card shows: the character's, or "Herself" / "Himself".
fn plays_text(lead: usize) -> &'static str {
    let c = settings::character(lead);
    if c.key == 0 { [tr("Herself", "本人"), tr("Himself", "本人")][lead] } else { c.name }
}

/// What is to be said of the character a lead plays as, if anything: that it cannot be worn, or
/// that it is of the other kind (a man's look on Lucia's skeleton, a woman's on Jason's).
fn plays_note(lead: usize) -> &'static str {
    if settings::character(lead).key == 0 {
        return "";
    }
    match crate::wears::status(lead) {
        crate::wears::NO_LOOKS => tr("Can't be worn: has no outfits", "無法穿著：沒有服裝"),
        crate::wears::NOT_FOUND => tr("Not in this game", "遊戲中沒有此角色"),
        _ if settings::other_kind(lead, settings::character_index(lead)) => tr("Experimental", "實驗性"),
        _ => "",
    }
}

/// How many outfits the menu offers for a lead's character (0: not known yet), the mod's own
/// one (Vicki's base skin) among them.
fn outfits(lead: usize) -> usize {
    match crate::wears::looks(lead) {
        0 => 0,
        n => n + crate::wears::extra_looks(lead),
    }
}

/// An item's name and what it is set to.
fn item_text(item: Item) -> (&'static str, String) {
    let on_off = |on: bool| if on { tr("On", "開").to_string() } else { tr("Off", "關").to_string() };
    match item {
        Item::Plays(lead) => ([tr("Lucia plays as", "Lucia 扮演"), tr("Jason plays as", "Jason 扮演")][lead], plays_text(lead).to_string()),
        Item::Outfit(lead) => {
            let (n, own) = (outfits(lead), crate::wears::looks(lead));
            let look = if n == 0 { settings::look(lead) } else { settings::look(lead).min(n - 1) };
            (tr("Outfit", "服裝"), if n == 0 { look.to_string() } else if look >= own { tr("Base skin", "基礎皮膚").into() } else if settings::zh() { format!("{look} / {}", n - 1) } else { format!("{look} of {}", n - 1) })
        }
        Item::Wardrobe(lead) => (tr("Wardrobe", "遊戲衣櫥"), on_off(settings::wardrobe(lead) != Wardrobe::Off)),
        Item::Body(lead) => (tr("Body", "身體"), if settings::body_lucia(lead) { tr("Lucia's", "Lucia 的").into() } else if settings::body_theirs(lead) { tr("Theirs", "角色的").into() } else if settings::zh() { format!("{} 自己的", lead_name(lead)) } else { format!("{}'s own", lead_name(lead)) }),
        Item::Moves(lead) => (
            tr("Moves", "動作"),
            match settings::moves(lead) {
                1 => if settings::zh() { format!("{} 的", lead_name(1 - lead)) } else { format!("{}'s", lead_name(1 - lead)) },
                2 => tr("Theirs", "角色的").into(),
                _ => if settings::zh() { format!("{} 的", lead_name(lead)) } else { format!("{}'s", lead_name(lead)) },
            },
        ),
        Item::Places => (tr("Swap places", "交換位置"), on_off(settings::swap_places())),
        Item::Mod => (tr("Mod", "模組"), on_off(!settings::restore())),
        Item::Lang => (tr("Language", "語言"), if settings::zh() { "繁體中文".into() } else { "English".into() }),
        Item::Quick => (tr("Quick cycle", "快速輪換"), on_off(settings::quick_all())),
        Item::Key => (tr("Menu key", "選單按鍵"), settings::menu_key_name().into()),
    }
}

/// The one line under the cards: what the item chosen is, or does as it is set now.
fn item_help(item: Item) -> String {
    let zh = settings::zh();
    match item {
        Item::Plays(lead) => {
            if zh { format!("{} 在整個遊戲中的外觀", lead_name(lead)) } else { format!("Who {} looks like, everywhere in the game", lead_name(lead)) }
        }
        Item::Outfit(lead) => match (outfits(lead), zh) {
            (0, true) => format!("{} 自己的服裝", short_name(lead)),
            (0, false) => format!("One of {}'s own outfits", short_name(lead)),
            (n, true) => format!("{} 自己的 {n} 套服裝之一", short_name(lead)),
            (n, false) => format!("One of {}'s own {n} outfits", short_name(lead)),
        },
        Item::Wardrobe(lead) => {
            if settings::wardrobe(lead) == Wardrobe::Off {
                if zh { format!("{} 維持上面選的服裝", short_name(lead)) } else { format!("{} stays in the outfit above", short_name(lead)) }
            } else if zh {
                format!("遊戲衣櫥和商店的衣服會穿在 {} 身上", short_name(lead))
            } else {
                format!("Clothes from the game's wardrobe and shops go on {}", short_name(lead))
            }
        }
        Item::Body(lead) => {
            if settings::body_lucia(lead) {
                if zh { "實驗性：Lucia 的身體＋所選角色的服裝；換角色實時；Lucia 女聲".into() } else { "Experimental: Lucia's body in the character's look; swaps live; Lucia's voice".into() }
            } else if settings::body_theirs(lead) {
                if zh { format!("{} 自己的身體，以 {} 的身分；讀檔後切換身體", short_name(lead), lead_name(lead)) } else { format!("{}'s own body, as {}; load a save to switch body", short_name(lead), lead_name(lead)) }
            } else if zh {
                format!("{} 的外觀套在 {} 自己的骨架上", short_name(lead), lead_name(lead))
            } else {
                format!("{}'s look on {}'s own skeleton", short_name(lead), lead_name(lead))
            }
        }
        Item::Moves(lead) => match settings::moves(lead) {
            1 => if zh { format!("戰鬥動作像 {}；即時生效", lead_name(1 - lead)) } else { format!("Fights like {}; live", lead_name(1 - lead)) },
            2 => if zh { format!("戰鬥動作像遊戲中的 {}；即時生效", short_name(lead)) } else { format!("Fights as {} does in the game; live", short_name(lead)) },
            _ => if zh { format!("戰鬥動作像 {}；即時生效", lead_name(lead)) } else { format!("Fights like {}; live", lead_name(lead)) },
        },
        Item::Places => {
            if settings::swap_places() {
                tr("The game's own one appears as Lucia or Jason, so nobody is doubled", "遊戲中的原角色會改以 Lucia 或 Jason 現身，不會出現分身").into()
            } else {
                tr("The game's own one stays as they are", "遊戲中的原角色維持原樣").into()
            }
        }
        Item::Mod => if settings::restore() { tr("Lucia and Jason are as the game has them", "Lucia 和 Jason 恢復遊戲預設外觀") } else { tr("On", "開") }.into(),
        Item::Lang => tr("The menu's language: Traditional Chinese or English", "選單語言：繁體中文或英文").into(),
        Item::Quick => {
            if settings::quick_all() {
                tr("Left/Right on \"plays as\" steps through every character, not only the main cast", "在「扮演」列用左右鍵快轉所有角色，不限主要角色").into()
            } else {
                tr("Left/Right on \"plays as\" steps through the lead and the main cast only", "在「扮演」列用左右鍵只輪換本人和主要角色").into()
            }
        }
        Item::Key => tr(
            "The key that opens and closes this menu; the change is immediate",
            "開啟和關閉本選單的按鍵；即時生效",
        ).into(),
    }
}

/// Left (-1) or right (+1) on an item.
fn change(item: Item, step: i32) {
    match item {
        Item::Plays(lead) => {
            // The lead and the main cast only, or everyone when the quick-cycle switch is on;
            // from anyone else (switch off), to the lead.
            let n = if settings::quick_all() { settings::roster(lead).len() } else { settings::quick(lead) } as i32;
            let at = settings::character_index(lead) as i32;
            let to = if at >= n { 0 } else { (at + step).rem_euclid(n) };
            settings::set_character(lead, to as usize);
            crate::log(&format!("menu: {} plays as {}", lead_name(lead), settings::character(lead).name));
            toast_change(lead, "changed", "已變更");
        }
        Item::Outfit(lead) => {
            // The character's own number of looks once it is known, else as far as is looked.
            let n = match outfits(lead) {
                0 => 32,
                n => n as i32,
            };
            let look = (settings::look(lead) as i32 + step).rem_euclid(n) as usize;
            settings::set_look(lead, look);
            crate::log(&format!("menu: {}'s look {look}", lead_name(lead)));
            toast_change(lead, "changed", "已變更");
        }
        Item::Wardrobe(lead) => {
            // Lucia's ON is what was AUTO: the wardrobe's things go on, an outfit the game makes
            // for Lucia herself does not.
            let on = if lead == 0 { Wardrobe::Auto } else { Wardrobe::On };
            let w = if settings::wardrobe(lead) == Wardrobe::Off { on } else { Wardrobe::Off };
            settings::set_wardrobe(lead, w);
            crate::log(&format!("menu: {}'s wardrobe {}", lead_name(lead), if w == Wardrobe::Off { "OFF" } else { "ON" }));
        }
        Item::Body(lead) => {
            // Jason also has the experimental Lucia body; Lucia only own/theirs.
            let modes = if lead == 1 { 3 } else { 2 };
            let mode = (i32::from(settings::body_mode(lead)) + step).rem_euclid(modes) as u8;
            settings::set_body(lead, mode);
            crate::log(&format!("menu: {}'s body: {}", lead_name(lead), ["their own", "the character's", "Lucia's (experimental)"][mode as usize]));
            match mode {
                1 => toast_change(lead, "after a load", "讀檔後生效"),
                2 => toast_change(lead, "experimental; swaps live", "實驗性；換角色實時"),
                _ => toast_change(lead, "changed", "已變更"),
            }
        }
        Item::Moves(lead) => {
            settings::set_moves(lead, (i32::from(settings::moves(lead)) + step).rem_euclid(3) as u8);
            crate::log(&format!("menu: {}'s moves: {}", lead_name(lead), ["their own", "the other lead's", "the character's"][settings::moves(lead) as usize]));
            toast_change(lead, "changed", "已變更");
        }
        Item::Places => {
            settings::set_swap_places(!settings::swap_places());
            crate::log(&format!("menu: swap places {}", if settings::swap_places() { "ON" } else { "OFF" }));
        }
        Item::Mod => {
            settings::set_restore(!settings::restore());
            crate::log(&format!("menu: mod {}", if settings::restore() { "OFF" } else { "ON" }));
        }
        Item::Lang => {
            settings::set_lang(!settings::zh());
            crate::log(&format!("menu: language {}", if settings::zh() { "zh-TW" } else { "en" }));
        }
        Item::Quick => {
            settings::set_quick_all(!settings::quick_all());
            crate::log(&format!("menu: quick cycle {}", if settings::quick_all() { "ON" } else { "OFF" }));
        }
        Item::Key => {
            let at = settings::MENU_KEYS.iter().position(|(k, _)| *k == settings::menu_key()).unwrap_or(3) as i32;
            let to = (at + step).rem_euclid(settings::MENU_KEYS.len() as i32) as usize;
            settings::set_menu_key(settings::MENU_KEYS[to].0);
            crate::log(&format!("menu: menu key {}", settings::menu_key_name()));
            toast(if settings::zh() { format!("選單按鍵：{}", settings::menu_key_name()) } else { format!("Menu key: {}", settings::menu_key_name()) });
        }
    }
}

/// A line of the picker: the name of a group, a character (its place in the lead's list), or a
/// favorite (its place and the outfit kept with it).
#[derive(Clone, Copy, PartialEq)]
enum Line {
    Head(&'static str),
    Entry(usize),
    Fav(usize, usize),
}

fn group_name(lead: usize, group: Group) -> &'static str {
    match group {
        Group::Own => "",
        Group::Main => tr("Main cast", "主要角色"),
        Group::Same => [tr("Women", "女性"), tr("Men", "男性")][lead],
        Group::Unknown => tr("Others", "其他"),
        Group::Other => [tr("Men, experimental on Lucia", "男性（Lucia 用，實驗性）"), tr("Women, experimental on Jason", "女性（Jason 用，實驗性）")][lead],
    }
}

/// The picker's lines for what is typed. Nothing typed: the lead, the characters last picked,
/// then everyone by group. Something typed: the characters whose name has a word that begins
/// with it, then those whose name or id holds it, still by group.
fn lines(lead: usize, typed: &str) -> Vec<Line> {
    let roster = settings::roster(lead);
    let q = typed.to_lowercase();
    let mut out = Vec::new();
    let found: Vec<usize> = if q.is_empty() {
        (0..roster.len()).collect()
    } else {
        let (mut begins, mut holds) = (Vec::new(), Vec::new());
        for (i, c) in roster.iter().enumerate() {
            let name = c.name.to_lowercase();
            if name.split(' ').any(|word| word.starts_with(&q)) {
                begins.push(i);
            } else if name.contains(&q) || c.id.contains(&q) {
                holds.push(i);
            }
        }
        begins.extend(holds);
        begins
    };
    if q.is_empty() {
        out.push(Line::Entry(0));
    } else if found.contains(&0) {
        out.push(Line::Entry(0));
    }
    // The favorites, with the outfit kept with each, before the recent and the groups.
    let favs: Vec<(usize, usize)> = settings::favorites(lead).into_iter().filter(|(i, _)| found.contains(i)).collect();
    if !favs.is_empty() {
        out.push(Line::Head(tr("Favorites", "我的最愛")));
        out.extend(favs.into_iter().map(|(i, look)| Line::Fav(i, look)));
    }
    if q.is_empty() {
        let recent: Vec<usize> = settings::recent(lead);
        if !recent.is_empty() {
            out.push(Line::Head(tr("Recent", "最近使用")));
            out.extend(recent.into_iter().map(Line::Entry));
        }
    }
    for group in [Group::Main, Group::Same, Group::Unknown, Group::Other] {
        let of: Vec<usize> = found.iter().copied().filter(|&i| settings::group(lead, i) == group).collect();
        if !of.is_empty() {
            out.push(Line::Head(group_name(lead, group)));
            out.extend(of.into_iter().map(Line::Entry));
        }
    }
    out
}

/// The lines that are characters: (the line's number, the character's place in the list).
fn entries(lines: &[Line]) -> Vec<(usize, usize)> {
    lines.iter().enumerate().filter_map(|(n, l)| match l { Line::Entry(i) | Line::Fav(i, _) => Some((n, *i)), Line::Head(_) => None }).collect()
}

fn query() -> String {
    QUERY.lock().map(|q| q.clone()).unwrap_or_default()
}

/// Opens the picker for a lead, at the character the lead has now.
fn open_picker(lead: usize) {
    if let Ok(mut q) = QUERY.lock() {
        q.clear();
    }
    let now = settings::character_index(lead);
    let all = lines(lead, "");
    let at = entries(&all).iter().position(|e| e.1 == now).unwrap_or(0);
    PICK_AT.store(at, Relaxed);
    WHEEL.store(0, Relaxed);
    SEARCH_ON.store(false, Relaxed);
    PICK.store(lead + 1, Relaxed);
}

/// Opens the outfit picker for a lead, at the look they wear now; the jump digits start empty.
fn open_outfit_picker(lead: usize) {
    if let Ok(mut j) = JUMP.lock() {
        j.clear();
    }
    OPICK_AT.store(settings::look(lead), Relaxed);
    WHEEL.store(0, Relaxed);
    OPICK.store(lead + 1, Relaxed);
}

fn jump() -> String {
    JUMP.lock().map(|j| j.clone()).unwrap_or_default()
}

/// Where text sits in the width given to it.
#[derive(Clone, Copy, PartialEq)]
enum At {
    Left,
    Right,
    Middle,
}

/// What the menu is drawn with: the place to draw, and its fonts. Segoe UI throughout; the two
/// names in Bahnschrift, which ships with Windows 10 and later (without it Windows picks its own).
struct Draw {
    dc: HDC,
    name: *mut core::ffi::c_void,
    normal: *mut core::ffi::c_void,
    note: *mut core::ffi::c_void,
    small: *mut core::ffi::c_void,
    key: *mut core::ffi::c_void,
}

impl Draw {
    fn fill(&self, r: RECT, color: u32) {
        // SAFETY: plain drawing on the window's own DC, between BeginPaint and EndPaint.
        unsafe {
            let b = CreateSolidBrush(color);
            FillRect(self.dc, &r, b);
            DeleteObject(b);
        }
    }

    /// A rectangle with round corners, filled, with an edge of one pixel if one is given.
    fn round(&self, r: RECT, radius: i32, color: u32, edge: Option<u32>) {
        // SAFETY: as above; the brush and pen are ours and put back before they are deleted.
        unsafe {
            let (brush, pen) = (CreateSolidBrush(color), CreatePen(PS_SOLID, 1, edge.unwrap_or(color)));
            let (b0, p0) = (SelectObject(self.dc, brush), SelectObject(self.dc, pen));
            RoundRect(self.dc, r.left, r.top, r.right, r.bottom, radius * 2, radius * 2);
            SelectObject(self.dc, b0);
            SelectObject(self.dc, p0);
            DeleteObject(brush);
            DeleteObject(pen);
        }
    }

    fn size(&self, s: &str, font: *mut core::ffi::c_void) -> (i32, i32) {
        let w = wide(s);
        let mut size = SIZE { cx: 0, cy: 0 };
        // SAFETY: as above.
        unsafe {
            SelectObject(self.dc, font);
            GetTextExtentPoint32W(self.dc, w.as_ptr(), w.len() as i32, &mut size);
        }
        (size.cx, size.cy)
    }

    /// Text in the middle of a box's height, at its left, its right or its middle. Returns the
    /// text's width.
    fn text(&self, r: RECT, at: At, s: &str, color: u32, font: *mut core::ffi::c_void) -> i32 {
        let (cx, cy) = self.size(s, font);
        let x = match at {
            At::Left => r.left,
            At::Right => r.right - cx,
            At::Middle => r.left + (r.right - r.left - cx) / 2,
        };
        let w = wide(s);
        // SAFETY: as above.
        unsafe {
            SetTextColor(self.dc, color);
            TextOutW(self.dc, x, r.top + (r.bottom - r.top - cy) / 2, w.as_ptr(), w.len() as i32);
        }
        cx
    }

    /// The place chosen: a raised surface with a lighter top edge, and the accent's tick.
    fn chosen(&self, r: RECT) {
        self.round(r, 4, RAISED, None);
        self.fill(RECT { left: r.left + 3, top: r.top, right: r.right - 3, bottom: r.top + 1 }, SHINE);
        let mid = (r.top + r.bottom) / 2;
        self.fill(RECT { left: r.left, top: mid - 8, right: r.left + 2, bottom: mid + 8 }, ACCENT);
    }

    fn key_width(&self, label: &str) -> i32 {
        (self.size(label, self.key).0 + 12).max(20)
    }

    /// A keycap with its top left at `x`, `y`. Returns the place after it.
    fn keycap(&self, x: i32, y: i32, label: &str) -> i32 {
        let w = self.key_width(label);
        let r = RECT { left: x, top: y, right: x + w, bottom: y + 20 };
        self.round(r, 4, RAISED, Some(HAIR));
        self.text(r, At::Middle, label, SECOND, self.key);
        x + w
    }

    /// Keycaps and what they do, from `x` on. Returns the place after it, 16 px further.
    fn hint(&self, x: i32, y: i32, keys: &[&str], what: &str) -> i32 {
        let mut x = x;
        for (n, key) in keys.iter().enumerate() {
            x = self.keycap(x + if n == 0 { 0 } else { 2 }, y, key);
        }
        x += 6;
        x + self.text(RECT { left: x, top: y, right: WIDTH, bottom: y + 20 }, At::Left, what, MUTED, self.small) + 16
    }

    /// The same, ending at `right`.
    fn hint_right(&self, right: i32, y: i32, keys: &[&str], what: &str) {
        let width: i32 = keys.iter().map(|k| self.key_width(k)).sum::<i32>() + 2 * (keys.len() as i32 - 1) + 6 + self.size(what, self.small).0;
        self.hint(right - width, y, keys, what);
    }

    /// A row: its name at the left, what it is set to at the right, dots between; chosen, with
    /// the steps at either side of what it is set to.
    fn row(&self, r: RECT, name: &str, value: &str, here: bool) {
        if here {
            self.chosen(r);
        }
        let inner = RECT { left: r.left + 12, top: r.top, right: r.right - 12, bottom: r.bottom };
        let left = inner.left + self.text(inner, At::Left, name, if here { TEXT } else { SECOND }, self.normal);
        let mut right = inner.right;
        if here {
            right -= self.text(RECT { right, ..inner }, At::Right, "\u{203A}", MUTED, self.normal) + 8;
        }
        right -= self.text(RECT { right, ..inner }, At::Right, value, if here { TEXT } else { SECOND }, self.normal);
        if here {
            right -= self.text(RECT { right: right - 8, ..inner }, At::Right, "\u{2039}", MUTED, self.normal) + 8;
        }
        let y = (r.top + r.bottom) / 2 + 4;
        let mut x = left + 12;
        while x < right - 12 {
            // SAFETY: as above.
            unsafe { SetPixelV(self.dc, x, y, DOTS) };
            x += 3;
        }
    }
}

unsafe fn paint(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
    let screen = unsafe { BeginPaint(hwnd, &mut ps) };
    // Drawn into a picture of our own and put on the window in one piece. Drawn straight onto the
    // window, each repaint (twice a second, and at every key) showed for a moment with only its
    // ground and cards on it: a slight flicker, seen with the redrawn menu on 2026-12-07.
    let dc = unsafe { CreateCompatibleDC(screen) };
    let picture = unsafe { CreateCompatibleBitmap(screen, WIDTH, MOST_HEIGHT) };
    let before = unsafe { SelectObject(dc, picture) };
    let font = |face: &str, size: i32, weight: i32| {
        let face = wide(&format!("{face}\0"));
        // SAFETY: a font of our own, deleted at the end of this routine. A height below zero is
        // the size of the letters in pixels.
        unsafe { CreateFontW(-size, 0, 0, 0, weight, 0, 0, 0, 0, 0, 0, 5, 0, face.as_ptr()) }
    };
    // Traditional Chinese needs a face with CJK glyphs: Microsoft JhengHei UI, on every Windows
    // since 7. English keeps Segoe UI and Bahnschrift.
    let zh = settings::zh();
    let face = if zh { "Microsoft JhengHei UI" } else { "Segoe UI" };
    let d = Draw {
        dc,
        name: font(if zh { face } else { "Bahnschrift SemiCondensed" }, 28, 600),
        normal: font(face, 14, 400),
        note: font(face, 13, 400),
        small: font(face, 12, 400),
        key: font(face, 11, 400),
    };
    let title = font(face, 14, 600);
    unsafe { SetBkMode(dc, TRANSPARENT as i32) };
    let pad = PAD.load(Relaxed);
    let h = height();
    d.fill(RECT { left: 0, top: 0, right: WIDTH, bottom: MOST_HEIGHT }, PAGE);
    d.round(RECT { left: 0, top: 0, right: WIDTH, bottom: h }, 16, PAGE, Some(HAIR));
    d.fill(RECT { left: 1, top: HEAD_H - 1, right: WIDTH - 1, bottom: HEAD_H }, HAIR);
    let head = RECT { left: EDGE, top: 0, right: WIDTH - EDGE, bottom: HEAD_H };

    let pick = PICK.load(Relaxed);
    let opick = OPICK.load(Relaxed);
    if opick != 0 {
        // The outfit picker: every look of the lead's character, numbered; digits quick-jump.
        let lead = opick - 1;
        let n = outfits(lead);
        let typed = jump();
        d.text(head, At::Left, &format!("{} {}", lead_name(lead), tr("outfits", "服裝")), TEXT, title);
        d.hint_right(WIDTH - EDGE, 14, &[if pad { "B" } else { "Esc" }], tr("Back", "返回"));
        let search = RECT { left: 12, top: HEAD_H + 12, right: WIDTH - 12, bottom: HEAD_H + 48 };
        d.round(search, 8, RAISED, Some(HAIR));
        let inner = RECT { left: search.left + 12, top: search.top, right: search.right - 12, bottom: search.bottom };
        let caret = inner.left + if typed.is_empty() { 0 } else { d.text(inner, At::Left, &typed, TEXT, d.normal) + 1 };
        d.fill(RECT { left: caret, top: search.top + 10, right: caret + 1, bottom: search.bottom - 10 }, ACCENT);
        if typed.is_empty() {
            d.text(RECT { left: caret + 4, ..inner }, At::Left, tr("Type a number to jump", "輸入數字快跳"), MUTED, d.normal);
        }
        d.text(inner, At::Right, &n.to_string(), MUTED, d.small);
        let at = OPICK_AT.load(Relaxed).min(n.saturating_sub(1));
        let first = at.saturating_sub(PICK_ROWS / 2).min(n.saturating_sub(PICK_ROWS));
        let own = crate::wears::looks(lead);
        for (row, i) in (first..n).take(PICK_ROWS).enumerate() {
            let y = PICK_TOP + row as i32 * ROW_H;
            let r = RECT { left: 12, top: y, right: WIDTH - 20, bottom: y + ROW_H };
            let inner = RECT { left: r.left + 12, top: r.top, right: r.right - 12, bottom: r.bottom };
            let is_here = i == at && n > 0;
            if is_here {
                d.chosen(r);
            }
            d.text(RECT { left: inner.left, top: inner.top, right: inner.left + 24, bottom: inner.bottom }, At::Right, &i.to_string(), MUTED, d.small);
            let label = if i == 0 { tr("Default look", "預設服裝") } else if own > 0 && i >= own { tr("Base skin", "基礎皮膚") } else { "" };
            d.text(RECT { left: inner.left + 32, ..inner }, At::Left, label, if is_here { TEXT } else { SECOND }, d.normal);
            let meta = if i == settings::look(lead) { tr("Wearing now", "目前穿著") } else { "" };
            d.text(inner, At::Right, meta, MUTED, d.small);
        }
        if n == 0 {
            d.text(RECT { left: 24, top: PICK_TOP, right: WIDTH, bottom: PICK_TOP + ROW_H }, At::Left, tr("Not read yet", "尚未讀到服裝"), SECOND, d.normal);
        }
        if n > PICK_ROWS {
            let (top, bottom) = (PICK_TOP + 4, PICK_TOP + PICK_ROWS as i32 * ROW_H - 4);
            d.round(RECT { left: WIDTH - 12, top, right: WIDTH - 8, bottom }, 2, CARD, None);
            let span = bottom - top;
            let size = (span * PICK_ROWS as i32 / n as i32).max(16);
            let offset = (span - size) * first as i32 / (n - PICK_ROWS) as i32;
            d.round(RECT { left: WIDTH - 12, top: top + offset, right: WIDTH - 8, bottom: top + offset + size }, 2, RAISED, None);
        }
        let y = PICK_HEIGHT - 36;
        if let Some(s) = toast_now() {
            d.text(RECT { left: EDGE, top: y, right: WIDTH - EDGE, bottom: y + 20 }, At::Left, &s, ACCENT, d.note);
        } else {
            let mut x = EDGE;
            if pad {
                x = d.hint(x, y, &["D-pad"], tr("Move", "移動"));
                d.hint(x, y, &["A"], tr("Choose", "選擇"));
            } else {
                x = d.hint(x, y, &["0\u{2013}9"], tr("Jump", "快跳"));
                x = d.hint(x, y, &["\u{2191}", "\u{2193}"], tr("Move", "移動"));
                d.hint(x, y, &["Enter"], tr("Choose", "選擇"));
            }
        }
    } else if pick != 0 {
        let lead = pick - 1;
        let (roster, typed) = (settings::roster(lead), query());
        let all = lines(lead, &typed);
        let list = entries(&all);
        let at = PICK_AT.load(Relaxed).min(list.len().saturating_sub(1));
        d.text(head, At::Left, [tr("Lucia plays as", "Lucia 扮演"), tr("Jason plays as", "Jason 扮演")][lead], TEXT, title);
        d.hint_right(WIDTH - EDGE, 14, &[if pad { "B" } else { "Esc" }], tr("Back", "返回"));
        // The search: what is typed and the accent's caret, or the one word that says what it is.
        let search = RECT { left: 12, top: HEAD_H + 12, right: WIDTH - 12, bottom: HEAD_H + 48 };
        d.round(search, 8, RAISED, Some(HAIR));
        let inner = RECT { left: search.left + 12, top: search.top, right: search.right - 12, bottom: search.bottom };
        let searching = SEARCH_ON.load(Relaxed);
        let caret = inner.left + if typed.is_empty() { 0 } else { d.text(inner, At::Left, &typed, TEXT, d.normal) + 1 };
        if searching {
            d.fill(RECT { left: caret, top: search.top + 10, right: caret + 1, bottom: search.bottom - 10 }, ACCENT);
        }
        if typed.is_empty() {
            let ph = if searching { tr("Type a name…", "搜尋中（輸入英文名字）") } else { tr("Press Tab to search", "按 Tab 輸入搜尋") };
            d.text(RECT { left: caret + 4, ..inner }, At::Left, ph, MUTED, d.normal);
        }
        let total = roster.len() - 1;
        let count = if typed.is_empty() { total.to_string() } else if zh { format!("{}/{total}", list.len()) } else { format!("{} of {total}", list.len()) };
        d.text(inner, At::Right, &count, MUTED, d.small);
        let here = list.get(at).map_or(0, |e| e.0);
        let first = here.saturating_sub(PICK_ROWS / 2).min(all.len().saturating_sub(PICK_ROWS));
        for (n, line) in all.iter().enumerate().skip(first).take(PICK_ROWS) {
            let y = PICK_TOP + (n - first) as i32 * ROW_H;
            let r = RECT { left: 12, top: y, right: WIDTH - 20, bottom: y + ROW_H };
            let inner = RECT { left: r.left + 12, top: r.top, right: r.right - 12, bottom: r.bottom };
            match line {
                // A group's name sits nearer to its own characters than to those above it.
                Line::Head(name) => {
                    d.text(RECT { top: r.top + 8, ..inner }, At::Left, name, MUTED, d.small);
                }
                Line::Entry(i) => {
                    let is_here = n == here && !list.is_empty();
                    if is_here {
                        d.chosen(r);
                    }
                    let ord = list.iter().position(|&(ln, _)| ln == n).map_or(0, |p| p + 1);
                    d.text(RECT { left: inner.left, top: inner.top, right: inner.left + 24, bottom: inner.bottom }, At::Right, &ord.to_string(), MUTED, d.small);
                    let name = if *i == 0 { [tr("Herself", "本人"), tr("Himself", "本人")][lead] } else { roster[*i].name };
                    d.text(RECT { left: inner.left + 32, ..inner }, At::Left, name, if is_here { TEXT } else { SECOND }, d.normal);
                    let meta = if *i == settings::character_index(lead) {
                        tr("Playing now", "目前扮演")
                    } else if settings::other_kind(lead, *i) && settings::group(lead, *i) != Group::Other {
                        tr("Experimental", "實驗性")
                    } else {
                        ""
                    };
                    d.text(inner, At::Right, meta, MUTED, d.small);
                }
                Line::Fav(i, look) => {
                    let is_here = n == here && !list.is_empty();
                    if is_here {
                        d.chosen(r);
                    }
                    let ord = list.iter().position(|&(ln, _)| ln == n).map_or(0, |p| p + 1);
                    d.text(RECT { left: inner.left, top: inner.top, right: inner.left + 24, bottom: inner.bottom }, At::Right, &ord.to_string(), MUTED, d.small);
                    d.text(RECT { left: inner.left + 32, ..inner }, At::Left, roster[*i].name, if is_here { TEXT } else { SECOND }, d.normal);
                    let meta = if zh { format!("服裝 {look}") } else { format!("Outfit {look}") };
                    d.text(inner, At::Right, &meta, MUTED, d.small);
                }
            }
        }
        if list.is_empty() {
            d.text(RECT { left: 24, top: PICK_TOP, right: WIDTH, bottom: PICK_TOP + ROW_H }, At::Left, tr("Nobody by that name", "找不到符合的名字"), SECOND, d.normal);
        }
        // Where in the list this is: a thin track with the part shown marked on it.
        if all.len() > PICK_ROWS {
            let (top, bottom) = (PICK_TOP + 4, PICK_TOP + PICK_ROWS as i32 * ROW_H - 4);
            d.round(RECT { left: WIDTH - 12, top, right: WIDTH - 8, bottom }, 2, CARD, None);
            let span = bottom - top;
            let size = (span * PICK_ROWS as i32 / all.len() as i32).max(16);
            let offset = (span - size) * first as i32 / (all.len() - PICK_ROWS) as i32;
            d.round(RECT { left: WIDTH - 12, top: top + offset, right: WIDTH - 8, bottom: top + offset + size }, 2, RAISED, None);
        }
        let y = PICK_HEIGHT - 36;
        if let Some(s) = toast_now() {
            d.text(RECT { left: EDGE, top: y, right: WIDTH - EDGE, bottom: y + 20 }, At::Left, &s, ACCENT, d.note);
        } else {
            let mut x = EDGE;
            if pad {
                x = d.hint(x, y, &["D-pad"], tr("Move", "移動"));
                x = d.hint(x, y, &["X", "Y"], tr("Group", "分組"));
                d.hint(x, y, &["A"], tr("Choose", "選擇"));
            } else {
                if searching {
                    x = d.hint(x, y, &["A\u{2013}Z"], tr("Typing", "輸入中"));
                    x = d.hint(x, y, &["Tab"], tr("Done", "完成"));
                } else {
                    x = d.hint(x, y, &["Tab"], tr("Search", "搜尋"));
                }
                x = d.hint(x, y, &["\u{2191}", "\u{2193}"], tr("Move", "移動"));
                x = d.hint(x, y, &["Enter"], tr("Choose", "選擇"));
                if !searching && list.get(at).is_some_and(|&(n, _)| matches!(all[n], Line::Fav(..))) {
                    d.hint(x, y, &["D"], tr("Remove", "刪除最愛"));
                }
            }
        }
    } else {
        let (places, cards, _) = layout();
        d.text(head, At::Left, tr("Protagonist Swap", "主角替換"), TEXT, title);
        if pad {
            d.hint_right(WIDTH - EDGE, 14, &["RB", "\u{2192}"], tr("Close", "關閉"));
        } else {
            d.hint_right(WIDTH - EDGE, 14, &[settings::menu_key_name()], tr("Close", "關閉"));
        }
        for card in &cards {
            d.round(*card, 8, CARD, None);
        }
        let at = ROW.load(Relaxed).min(places.len() - 1);
        for (n, (item, r)) in places.iter().enumerate() {
            let here = n == at;
            let (name, value) = item_text(*item);
            match item {
                Item::Plays(lead) => {
                    if here {
                        d.chosen(*r);
                    }
                    let inner = RECT { left: r.left + 12, top: r.top, right: r.right - 12, bottom: r.bottom };
                    d.text(RECT { top: r.top + 12, bottom: r.top + 28, ..inner }, At::Left, name, MUTED, d.small);
                    d.text(RECT { top: r.top + 32, bottom: r.top + 64, ..inner }, At::Left, &value, TEXT, d.name);
                    // At the right, on the name's line: what there is to say of the character,
                    // or, when this is the place chosen, how to change it.
                    let side = RECT { top: r.top + 40, bottom: r.top + 60, ..inner };
                    let note = plays_note(*lead);
                    if !note.is_empty() {
                        d.text(side, At::Right, note, CAUTION, d.small);
                    } else if here {
                        d.hint_right(side.right, side.top, &[if pad { "A" } else { "Enter" }], tr("All characters", "所有角色"));
                    }
                }
                _ => d.row(*r, name, &value, here),
            }
        }
        let top = places.last().map_or(HEAD_H, |p| p.1.bottom) + 4 + 8;
        let (help, help_color) = match toast_now() {
            Some(s) => (s, ACCENT),
            None => (item_help(places[at].0), SECOND),
        };
        d.text(RECT { left: EDGE, top, right: WIDTH - EDGE, bottom: top + 20 }, At::Left, &help, help_color, d.note);
        let y = top + 32;
        let mut x = EDGE;
        x = d.hint(x, y, &if pad { vec!["D-pad"] } else { vec!["\u{2191}", "\u{2193}"] }, tr("Move", "移動"));
        let cycle = if settings::quick_all() { tr("All characters", "所有角色") } else { tr("Main cast", "主要角色") };
        match places[at].0 {
            Item::Plays(_) if pad => {
                x = d.hint(x, y, &["\u{2190}", "\u{2192}"], cycle);
            }
            Item::Plays(_) => {
                x = d.hint(x, y, &["\u{2190}", "\u{2192}"], cycle);
                x = d.hint(x, y, &["Enter"], if settings::quick_all() { tr("Search", "搜尋") } else { tr("All characters", "所有角色") });
            }
            Item::Outfit(_) if !pad => {
                x = d.hint(x, y, &["\u{2190}", "\u{2192}"], tr("Change", "變更"));
                x = d.hint(x, y, &["Enter"], tr("Outfit list", "服裝列表"));
            }
            _ => {
                x = d.hint(x, y, &["\u{2190}", "\u{2192}"], tr("Change", "變更"));
            }
        }
        let fav_lead = match places[at].0 {
            Item::Plays(l) | Item::Outfit(l) | Item::Wardrobe(l) | Item::Body(l) | Item::Moves(l) => Some(l),
            _ => None,
        };
        if !pad && fav_lead.is_some_and(|l| settings::character(l).key != 0) {
            d.hint(x, y, &["F"], tr("Favorite", "我的最愛"));
        }
        d.text(RECT { left: WIDTH - EDGE - 220, top: y, right: WIDTH - EDGE, bottom: y + 20 }, At::Right, CREDIT, SECOND, d.small);
    }
    unsafe {
        for f in [d.name, d.normal, d.note, d.small, d.key, title] {
            DeleteObject(f);
        }
        BitBlt(screen, 0, 0, WIDTH, MOST_HEIGHT, dc, 0, 0, SRCCOPY);
        SelectObject(dc, before);
        DeleteObject(picture);
        DeleteDC(dc);
        EndPaint(hwnd, &ps);
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_PAINT {
        unsafe { paint(hwnd) };
        return 0;
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// While the picker is open the mouse wheel moves in its list, and the game does not get it
/// (it would change the weapon). Placed only for as long as the picker is open.
unsafe extern "system" fn mouse_seen(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && wparam as u32 == WM_MOUSEWHEEL && picking() && foreground_is_ours() {
        let info = unsafe { &*(lparam as *const MSLLHOOKSTRUCT) };
        WHEEL.fetch_add(i32::from((info.mouseData >> 16) as i16), Relaxed);
        return 1;
    }
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}

/// The game's window: the largest visible top-level window of this process that is not ours.
fn game_window() -> HWND {
    struct Find {
        pid: u32,
        ours: usize,
        best: HWND,
        area: i64,
    }
    unsafe extern "system" fn each(hwnd: HWND, lparam: LPARAM) -> i32 {
        let f = unsafe { &mut *(lparam as *mut Find) };
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        if pid == f.pid && hwnd as usize != f.ours && unsafe { IsWindowVisible(hwnd) } != 0 {
            let mut r: RECT = unsafe { std::mem::zeroed() };
            unsafe { GetClientRect(hwnd, &mut r) };
            let area = i64::from(r.right - r.left) * i64::from(r.bottom - r.top);
            if area > f.area {
                f.area = area;
                f.best = hwnd;
            }
        }
        1
    }
    let mut f = Find { pid: unsafe { GetCurrentProcessId() }, ours: OVERLAY.load(Relaxed), best: std::ptr::null_mut(), area: 0 };
    unsafe { EnumWindows(Some(each), &mut f as *mut Find as LPARAM) };
    f.best
}

fn foreground_is_ours() -> bool {
    let w = unsafe { GetForegroundWindow() };
    if w.is_null() {
        return false;
    }
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(w, &mut pid) };
    pid == unsafe { GetCurrentProcessId() }
}

/// The menu's thread: makes the window, then every 16 ms reads the keys and the pad.
pub fn run() {
    let class = wide("ProtagonistSwapMenu\0");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(wndproc),
        hInstance: unsafe { GetModuleHandleW(std::ptr::null()) },
        lpszClassName: class.as_ptr(),
        ..unsafe { std::mem::zeroed() }
    };
    unsafe { RegisterClassW(&wc) };
    let title = wide("Protagonist Swap\0");
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            0,
            0,
            WIDTH,
            MOST_HEIGHT,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            wc.hInstance,
            std::ptr::null(),
        )
    };
    if hwnd.is_null() {
        crate::log("menu: its window could not be made");
        return;
    }
    OVERLAY.store(hwnd as usize, Relaxed);
    unsafe { SetLayeredWindowAttributes(hwnd, 0, 242, LWA_ALPHA) };
    crate::log(&format!("menu ready: {} (or RB + D-pad Right on an Xbox pad) opens it", settings::menu_key_name()));

    let mut keys_before = [false; 8];
    // The picker's other keys: Escape, Backspace, Page Up, Page Down, Space, then A to Z and 0 to 9.
    let mut more: Vec<u16> = vec![VK_ESCAPE, VK_BACK, VK_PRIOR, VK_NEXT, VK_SPACE];
    more.extend(0x41u16..=0x5A);
    more.extend(0x30u16..=0x39);
    let mut more_before = vec![false; more.len()];
    // D among the picker's letters: on a favorite it removes it instead of typing.
    let d_at = more.iter().position(|&v| v == 0x44).unwrap();
    // The digits among the picker's keys: for the outfit picker's quick-jump.
    let d0 = more.iter().position(|&v| v == 0x30).unwrap();
    // How long Up or Down (key or D-pad) has been held, in frames: a held one moves on.
    let mut held: [u32; 2] = [0, 0];
    let mut pad_before: u16 = 0;
    let mut shown = false;
    let mut had_toast = false;
    let mut frame = 0u64;
    let mut wheel_hook: *mut core::ffi::c_void = std::ptr::null_mut();
    // The height the window's round corners were last cut for.
    let mut cut_for = 0;
    loop {
        frame += 1;
        let mut msg: MSG = unsafe { std::mem::zeroed() };
        while unsafe { PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) } != 0 {
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        let front = foreground_is_ours();
        // The keyboard: edges of the menu key, the arrows and Enter (our own reads, not the hidden ones).
        let vks = [settings::menu_key(), VK_UP, VK_DOWN, VK_LEFT, VK_RIGHT, VK_RETURN, VK_F, VK_TAB];
        let mut pressed = [false; 8];
        for (i, vk) in vks.iter().enumerate() {
            let down = unsafe { GetAsyncKeyState(i32::from(*vk)) } as u16 & 0x8000 != 0;
            pressed[i] = front && down && !keys_before[i];
            keys_before[i] = down;
        }
        let mut more_pressed = vec![false; more.len()];
        for (i, vk) in more.iter().enumerate() {
            let down = unsafe { GetAsyncKeyState(i32::from(*vk)) } as u16 & 0x8000 != 0;
            more_pressed[i] = front && down && !more_before[i];
            more_before[i] = down;
        }
        // The first Xbox pad that answers.
        let mut pad: u16 = 0;
        for user in 0..4 {
            let mut st: XINPUT_STATE = unsafe { std::mem::zeroed() };
            if unsafe { XInputGetState(user, &mut st) } == 0 {
                pad = st.Gamepad.wButtons;
                break;
            }
        }
        let pad_new = pad & !pad_before;
        pad_before = pad;
        let pad_on = |b: u16| front && pad_new & b != 0;
        // Up and Down held: after a third of a second, one step every third frame.
        let up_down = [
            unsafe { GetAsyncKeyState(i32::from(VK_UP)) } as u16 & 0x8000 != 0 || pad & XINPUT_GAMEPAD_DPAD_UP != 0,
            unsafe { GetAsyncKeyState(i32::from(VK_DOWN)) } as u16 & 0x8000 != 0 || pad & XINPUT_GAMEPAD_DPAD_DOWN != 0,
        ];
        let mut again = [false; 2];
        for i in 0..2 {
            held[i] = if front && up_down[i] { held[i] + 1 } else { 0 };
            again[i] = held[i] > 20 && held[i] % 3 == 0;
        }
        let toggle = pressed[0] || (front && pad & XINPUT_GAMEPAD_RIGHT_SHOULDER != 0 && pad_new & XINPUT_GAMEPAD_DPAD_RIGHT != 0);
        let mut dirty = false;
        // Redraw when the one change notice appears or its moment passes.
        let t = toast_on();
        if t != had_toast {
            dirty = true;
            had_toast = t;
        }
        // The hints name the keys of what was used last.
        let by_pad = front && pad_new != 0;
        let by_keys = pressed.iter().any(|p| *p) || more_pressed.iter().any(|p| *p);
        if (by_pad || by_keys) && PAD.swap(by_pad, Relaxed) != by_pad {
            dirty = true;
        }
        if toggle {
            let open = !OPEN.load(Relaxed);
            OPEN.store(open, Relaxed);
            PICK.store(0, Relaxed);
            OPICK.store(0, Relaxed);
            dirty = true;
        } else if outfit_picking() {
            // The outfit picker: arrows / wheel move, digits quick-jump to a look number,
            // Enter or A takes it, Escape or B goes back.
            let lead = OPICK.load(Relaxed) - 1;
            let n = outfits(lead);
            let last = n.saturating_sub(1);
            let at = OPICK_AT.load(Relaxed).min(last);
            let mut to = at as i64;
            let mut moved = false;
            if pressed[1] || pad_on(XINPUT_GAMEPAD_DPAD_UP) || again[0] {
                to -= 1;
                moved = true;
            }
            if pressed[2] || pad_on(XINPUT_GAMEPAD_DPAD_DOWN) || again[1] {
                to += 1;
                moved = true;
            }
            let page = PICK_ROWS as i64 - 2;
            if pressed[3] || more_pressed[2] || pad_on(XINPUT_GAMEPAD_DPAD_LEFT) {
                to -= page;
                moved = true;
            }
            if pressed[4] || more_pressed[3] || pad_on(XINPUT_GAMEPAD_DPAD_RIGHT) {
                to += page;
                moved = true;
            }
            let turned = WHEEL.swap(0, Relaxed);
            to -= i64::from(turned / 40);
            WHEEL.fetch_add(turned % 40, Relaxed);
            if turned != 0 {
                moved = true;
            }
            // Digits accumulate into a number and jump to it (4 then 4 -> 44).
            let mut buf = jump();
            let before_buf = buf.clone();
            for k in 0..10 {
                if more_pressed[d0 + k] && buf.len() < 4 {
                    buf.push((b'0' + k as u8) as char);
                }
            }
            if more_pressed[1] {
                buf.pop();
            }
            if buf != before_buf {
                if let Ok(mut j) = JUMP.lock() {
                    j.clone_from(&buf);
                }
                to = buf.parse::<usize>().unwrap_or(0).min(last) as i64;
                dirty = true;
            } else if moved {
                if let Ok(mut j) = JUMP.lock() {
                    j.clear();
                }
            }
            let to = to.clamp(0, last as i64) as usize;
            if to != at {
                OPICK_AT.store(to, Relaxed);
                dirty = true;
            }
            if pressed[5] || pad_on(XINPUT_GAMEPAD_A) {
                if n > 0 {
                    settings::set_look(lead, to);
                    crate::log(&format!("menu: {}'s look {to} (picked from the outfit list)", lead_name(lead)));
                    toast_change(lead, "changed", "已變更");
                }
                OPICK.store(0, Relaxed);
                if let Ok(mut j) = JUMP.lock() {
                    j.clear();
                }
                dirty = true;
            } else if more_pressed[0] || pad_on(XINPUT_GAMEPAD_B) {
                OPICK.store(0, Relaxed);
                if let Ok(mut j) = JUMP.lock() {
                    j.clear();
                }
                dirty = true;
            }
        } else if picking() {
            // The picker: letters and digits go into the search, the arrows and the wheel move
            // among the characters it leaves, Enter or A takes one, Escape or B goes back.
            let lead = PICK.load(Relaxed) - 1;
            let mut typed = query();
            let before = typed.clone();
            // Tab turns the search on and off; only while it is on do letters go into it.
            if pressed[7] {
                SEARCH_ON.store(!SEARCH_ON.load(Relaxed), Relaxed);
                dirty = true;
            }
            let searching = SEARCH_ON.load(Relaxed);
            // D on the favorite the cursor is on removes it; while searching, D is a letter.
            let mut delete_fav: Option<(usize, usize)> = None;
            if !searching && more_pressed[d_at] {
                let all0 = lines(lead, &typed);
                let list0 = entries(&all0);
                let at0 = PICK_AT.load(Relaxed).min(list0.len().saturating_sub(1));
                if let Some(&(n, i)) = list0.get(at0) {
                    if let Line::Fav(_, look) = all0[n] {
                        delete_fav = Some((i, look));
                    }
                }
            }
            if let Some((i, look)) = delete_fav {
                settings::remove_favorite(lead, i);
                let name = settings::roster(lead)[i].name;
                toast(if settings::zh() { format!("{name}・服裝 {look} 已刪除最愛") } else { format!("{name} · outfit {look} removed from favorites") });
                dirty = true;
            }
            if searching {
                if more_pressed[1] {
                    typed.pop();
                }
                if more_pressed[4] && !typed.is_empty() && typed.len() < 24 {
                    typed.push(' ');
                }
                for (i, vk) in more.iter().enumerate().skip(5) {
                    if more_pressed[i] && typed.len() < 24 {
                        typed.push((*vk as u8 as char).to_ascii_lowercase());
                    }
                }
            }
            if typed != before {
                if let Ok(mut q) = QUERY.lock() {
                    q.clone_from(&typed);
                }
                PICK_AT.store(0, Relaxed);
                dirty = true;
            }
            let all = lines(lead, &typed);
            let list = entries(&all);
            let last = list.len().saturating_sub(1);
            let at = PICK_AT.load(Relaxed).min(last);
            let mut to = at as i64;
            if pressed[1] || pad_on(XINPUT_GAMEPAD_DPAD_UP) || again[0] {
                to -= 1;
            }
            if pressed[2] || pad_on(XINPUT_GAMEPAD_DPAD_DOWN) || again[1] {
                to += 1;
            }
            let page = PICK_ROWS as i64 - 2;
            if pressed[3] || more_pressed[2] || pad_on(XINPUT_GAMEPAD_DPAD_LEFT) {
                to -= page;
            }
            if pressed[4] || more_pressed[3] || pad_on(XINPUT_GAMEPAD_DPAD_RIGHT) {
                to += page;
            }
            // The wheel: three characters a notch.
            let turned = WHEEL.swap(0, Relaxed);
            to -= i64::from(turned / 40);
            WHEEL.fetch_add(turned % 40, Relaxed);
            // X and Y on the pad: to the first character of the group before, or of the next.
            let group_start = |line: usize| (0..=line).rev().find(|&n| matches!(all[n], Line::Head(_))).unwrap_or(0);
            if let Some(&(line, _)) = list.get(at) {
                if pad_on(XINPUT_GAMEPAD_Y) {
                    if let Some(next) = (line + 1..all.len()).find(|&n| matches!(all[n], Line::Head(_))) {
                        to = list.iter().position(|e| e.0 > next).unwrap_or(last) as i64;
                    }
                }
                if pad_on(XINPUT_GAMEPAD_X) {
                    let start = group_start(line);
                    let before_it = if start == 0 { 0 } else { group_start(start - 1) };
                    to = list.iter().position(|e| e.0 >= before_it).unwrap_or(0) as i64;
                }
            }
            let to = to.clamp(0, last as i64) as usize;
            if to != at {
                PICK_AT.store(to, Relaxed);
                dirty = true;
            }
            if pressed[5] || pad_on(XINPUT_GAMEPAD_A) {
                if let Some(&(line, i)) = list.get(to) {
                    settings::set_character(lead, i);
                    // A favorite brings back the outfit kept with it.
                    if let Line::Fav(_, look) = all[line] {
                        settings::set_look(lead, look);
                    }
                    crate::log(&format!("menu: {} plays as {} (picked from the list)", lead_name(lead), settings::character(lead).name));
                    toast_change(lead, "changed", "已變更");
                }
                PICK.store(0, Relaxed);
                dirty = true;
            } else if more_pressed[0] || pad_on(XINPUT_GAMEPAD_B) {
                PICK.store(0, Relaxed);
                dirty = true;
            }
        } else if OPEN.load(Relaxed) {
            let list = items();
            let row = ROW.load(Relaxed).min(list.len() - 1);
            let item = list[row];
            if pressed[1] || pad_on(XINPUT_GAMEPAD_DPAD_UP) || again[0] {
                ROW.store((row + list.len() - 1) % list.len(), Relaxed);
                dirty = true;
            }
            if pressed[2] || pad_on(XINPUT_GAMEPAD_DPAD_DOWN) || again[1] {
                ROW.store((row + 1) % list.len(), Relaxed);
                dirty = true;
            }
            if pressed[3] || pad_on(XINPUT_GAMEPAD_DPAD_LEFT) {
                change(item, -1);
                dirty = true;
            }
            if pressed[4] || pad_on(XINPUT_GAMEPAD_DPAD_RIGHT) {
                change(item, 1);
                dirty = true;
            }
            if pressed[5] || pad_on(XINPUT_GAMEPAD_A) {
                // On "plays as": the picker. On anything else: the same as Right.
                match item {
                    Item::Plays(lead) => open_picker(lead),
                    Item::Outfit(lead) => open_outfit_picker(lead),
                    _ => change(item, 1),
                }
                dirty = true;
            }
            // F: the lead of the row chosen keeps its current character and outfit as a favorite.
            if pressed[6] {
                let lead = match item {
                    Item::Plays(l) | Item::Outfit(l) | Item::Wardrobe(l) | Item::Body(l) | Item::Moves(l) => Some(l),
                    _ => None,
                };
                if let Some(lead) = lead {
                    if settings::character(lead).key != 0 {
                        settings::add_favorite(lead, settings::character_index(lead), settings::look(lead));
                        crate::log(&format!("menu: {} favorite {} look {}", lead_name(lead), settings::character(lead).name, settings::look(lead)));
                        toast_change(lead, "added to favorites", "已加入最愛");
                        dirty = true;
                    }
                }
            }
        }
        // The wheel is ours only while the picker is open.
        if picking() && wheel_hook.is_null() {
            wheel_hook = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_seen), GetModuleHandleW(std::ptr::null()), 0) };
        } else if !picking() && !wheel_hook.is_null() {
            unsafe { UnhookWindowsHookEx(wheel_hook) };
            wheel_hook = std::ptr::null_mut();
        }
        // Shown while open and the game is in front; placed over the game window's top left.
        let want = OPEN.load(Relaxed) && front;
        if want {
            let game = game_window();
            let mut p = POINT { x: 40, y: 40 };
            if !game.is_null() {
                unsafe { ClientToScreen(game, &mut p) };
            }
            let h = height();
            if h != cut_for {
                // The window's own shape: round corners, for the height it has now. The region
                // is the window's from here on.
                unsafe { SetWindowRgn(hwnd, CreateRoundRectRgn(0, 0, WIDTH + 1, h + 1, 32, 32), 1) };
                cut_for = h;
                dirty = true;
            }
            unsafe { SetWindowPos(hwnd, HWND_TOPMOST, p.x, p.y, WIDTH, h, SWP_NOACTIVATE | SWP_SHOWWINDOW) };
            // Also twice a second: what is known of a character (its looks, whether it can be
            // worn) comes in from the game's thread after the choice.
            if dirty || !shown || frame % 30 == 0 {
                unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
            }
        } else if shown {
            unsafe { ShowWindow(hwnd, SW_HIDE) };
        }
        shown = want;
        // Sixteen milliseconds, or less when a message is waiting (the wheel's come as messages
        // to this thread, and the mouse is held up until each is answered).
        unsafe { MsgWaitForMultipleObjects(0, std::ptr::null(), 0, 16, QS_ALLINPUT) };
    }
}
