//! "A lead wears": a lead (Lucia or Jason) stays who they are (model, animations, phone, story
//! state) and is dressed in another character's look. Ported from the Vicky mod's
//! `playermodel.rs` (alpha 3.2), the part the released mod uses, and widened from "Lucia wears
//! cs_vicki" to either lead and any character of `settings::roster`. Game build 1.0.2.1;
//! addresses are offsets from the image's base (RVAs from the preferred base 0x140000000).
//!
//! Wherever a ped of a lead's model is dressed (`+0x2778520` dresses one that exists,
//! `+0xdc3fb0` builds one dressed), the appearance handed over is replaced by the other
//! character's look. The look's files are asked for with `+0x5bafa20`, again in every session.
//! A change of the character, of the look, or of the mod on/off asks the game to dress the
//! player at once through `+0x19e4e60`; that happens on the game's own thread, in the
//! every-frame hook.
//!
//! The wardrobe switch of each lead lets the game's own composed outfits through, but never
//! one with no body in it (the guard in `worn`). Lucia's only, as in the Vicky mod: AUTO (an
//! outfit with her own body is replaced), and the way back when the mod is off (a composed
//! outfit that holds none of her own body is replaced by her own default look). For Jason
//! nothing is done when he wears no character.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};

use crate::guard;
use crate::hook::{self, Patch, Regs};
use crate::mem;
use crate::settings::{self, Wardrobe};

fn say(text: std::fmt::Arguments) {
    crate::log(&text.to_string());
}

/// Where the game keeps its models: a key-to-number map and the models' records.
const MAP_COUNT: usize = 0x076d_5cd4;
const MAP_BUCKETS: usize = 0x076d_5cd8;
const IN_USE: usize = 0x076d_5cc0;
const RECORDS: usize = 0x076d_5c98;
const STRIDE: usize = 0x076d_5ca0;
const BUCKET: usize = 0x58;
const NO_MODEL: u32 = 0x3f_ffff;

const LOCAL_PLAYER: usize = 0x0ab5_6e38;
/// The make-the-player routine: `push rsi; push rdi; push rbx; sub rsp, 0x1c0`.
const CREATE_PLAYER: usize = 0x0267_38d0;
const CREATE_PLAYER_PROLOGUE: [u8; 10] = [0x56, 0x57, 0x53, 0x48, 0x81, 0xEC, 0xC0, 0x01, 0x00, 0x00];
const APPLY_OUTFIT: usize = 0x0277_8520;
const APPLY_OUTFIT_PROLOGUE: [u8; 19] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x08, 0x01, 0x00, 0x00];
const BUILD_PED: usize = 0x00dc_3fb0;
const BUILD_PED_PROLOGUE: [u8; 14] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x60];
/// The call of the dress routine in the game's wrapper `+0x19e4e60`.
const WRAPPER_DRESS_SITE: usize = 0x019e_4ec8;
/// The game's every-frame removal of peds: `call +0xc4ce10` at `+0x21f1fe4`.
const EVERY_FRAME_SITE: usize = 0x021f_1fe4;
const EVERY_FRAME_TARGET: usize = 0x00c4_ce10;
const DEFAULT_LOOK: usize = 0x05b5_6080;
const LOAD_LOOK: usize = 0x05ba_fa20;
const OUTFIT_RECORD_OF: usize = 0x0277_8940;
const DRESS: usize = 0x019e_4e60;
/// Where a model record keeps the hash its outfits are filed under.
const RECORD_WARDROBE: usize = 0x21c;
/// A character has at most this many looks, as far as is looked.
const MOST_LOOKS: usize = 128;

/// Vicki, and her base skin: one look more than the game gives her (number 15, after her 0 to
/// 14), made of her last look without its clothes and without her lipstick layer. The Vicky
/// mod's Darner builds had it in the place of look 14 by a rule on her outfit file as it was
/// read (alpha 1 to 3.2); a DLL cannot sit there, and the user wants look 14 left as the game
/// has it. So the look is put together by the game's own composer, as its wardrobe makes one.
/// The four: the bottoms `5981b546` and `54451fcd`, the mesh shrug `11a1bdcf`, the heels
/// `b9871841`. NOT `4ddc4266`: the Darner builds' rule switched it off too ("her lipstick
/// layer", for a pale patch on the upper lip), and test 1 of 2026-12-06 left it out: the
/// colour on her nipples and between her legs was gone with it (the user; look 14 with the
/// piece, on the same CNF 1.2.0, has the colour and clean lips). It is the colour layer of
/// those places as well as of the lips, as the first reading of 2026-12-02 had it ("the
/// chest's surface"), and the version the user chose then (test E) kept it.
const VICKI_KEY: u64 = 0x6307_3d1e_e4a0_783a;
const BASE_SKIN_OFF: [u32; 4] = [0x5981_b546, 0x5445_1fcd, 0x11a1_bdcf, 0xb987_1841];

const LUCIA_KEY: u64 = 0x6b13_b6b4_3f95_9856;
const JASON_KEY: u64 = 0xfbf1_dae4_1545_b75d;

/// Lucia's own body parts (bodypart components of her wardrobe that cs_vicki's has not).
#[rustfmt::skip]
const LUCIA_BODY: [u32; 28] = [
    0x0156_dbab, 0x06be_d6f8, 0x07d2_7af3, 0x144e_6ee3, 0x1c2a_333b, 0x1da9_07af, 0x202c_c73f, 0x343c_3d48,
    0x4086_335a, 0x492e_ee75, 0x4940_0ca6, 0x5ba5_864b, 0x5ca5_6403, 0x5f68_91a8, 0x6675_a3a8, 0x998d_7603,
    0x9b09_8d4e, 0xa4ee_28a8, 0xabc6_37da, 0xb669_3d58, 0xc4a5_0ff5, 0xc692_bc3f, 0xcd0b_9b15, 0xdc18_0dce,
    0xdd50_0b66, 0xdde9_3772, 0xf058_5a87, 0xf4bb_0664,
];

static BASE: AtomicUsize = AtomicUsize::new(0);
static WEARS_SAID: AtomicU64 = AtomicU64::new(0);
static WEARS_LAST: Mutex<Option<((u64, [u8; 12], u8, u32), std::time::Instant)>> = Mutex::new(None);
static WEARS_SKIPPED: AtomicU64 = AtomicU64::new(0);
const WEARS_RUN: std::time::Duration = std::time::Duration::from_millis(1000);
/// The game insisting on an outfit of its own (`Lead::insists`): for each lead, the outfits
/// (by filed hash) replaced lately, each with when it was last asked for and how many times in
/// a row.
static INSIST: Mutex<[Vec<(u32, std::time::Instant, u32)>; 2]> = Mutex::new([Vec::new(), Vec::new()]);
/// Asked for again within this long, a replaced outfit counts as asked for in a row.
const INSIST_GAP: std::time::Duration = std::time::Duration::from_millis(5000);
/// This many times in a row and the game is taken to insist. Our own games asked for the same
/// outfit three times in a row at most (logs of 2026-12-06 and 07); the reported one never stopped.
const INSIST_TIMES: u32 = 6;
/// Whether an insisted request is answered "done" without the call (test 2). Off: see
/// `dress_called`.
const INSIST_DONE: bool = false;
/// A look's pieces: {component, wardrobe} pairs.
type Pieces = Vec<(u32, u32)>;
/// The pieces of the looks read this session, by look id and filed hash. Emptied when a
/// session starts.
static PIECES_SEEN: Mutex<Vec<((u32, u32), Option<Pieces>)>> = Mutex::new(Vec::new());
/// The game's outfits the guard has replaced this session (id, filed), each said once.
static GUARDED: Mutex<Vec<(u32, u32)>> = Mutex::new(Vec::new());
/// Set while our own code runs on the game's thread in the every-frame hook.
static IN_TICK: AtomicBool = AtomicBool::new(false);
static TICKS: AtomicU64 = AtomicU64::new(0);

/// How it stands with the character a lead is to wear, for the menu.
pub const NOT_YET: usize = 0;
pub const READY: usize = 1;
pub const NO_LOOKS: usize = 2;
pub const NOT_FOUND: usize = 3;

/// One of the two leads, and what is known of the character they wear.
pub struct Lead {
    index: usize,
    name: &'static str,
    key: u64,
    /// The lead's own model: its record and number, and its own default look (16 bytes of
    /// ours); 0 until the game's model map has it.
    record: AtomicUsize,
    number: AtomicUsize,
    own_look: AtomicUsize,
    /// How many looks the lead's own model has (0 until known): for choosing their own outfit.
    own_count: AtomicUsize,
    /// The 16 bytes of ours that hold the other character's look, handed to the game.
    look: AtomicUsize,
    /// The character those bytes are of (its model key; 0: none taken yet), the hash its looks
    /// are filed under, how many looks it has, and how it stands ([`READY`], ...).
    other: AtomicU64,
    /// That character's own model (number and record), for "swap places": peds of it are
    /// dressed as the lead. `NO_MODEL` and 0 while no character is taken.
    other_number: AtomicUsize,
    other_record: AtomicUsize,
    /// Cleared when a session starts: the lead's own look's files are then asked for again
    /// for the character's model.
    stand_in_asked: AtomicBool,
    /// Cleared when a session starts: "body: theirs" then asks for the look's files again.
    body_asked: AtomicBool,
    filed: AtomicUsize,
    looks: AtomicUsize,
    status: AtomicUsize,
    busy: AtomicBool,
    /// Cleared when a session starts: the look's files are then asked for again.
    loaded: AtomicBool,
    /// The pieces of the look the lead wears now (the other character's body and clothes), for
    /// the guard against outfits with no body. Empty: not known.
    wearing_pieces: Mutex<Pieces>,
    /// The pieces of the character's default look (look 0): the whole body the game's wardrobe
    /// composes from, which a revealing worn look lists only part of. Empty: not known.
    default_pieces: Mutex<Pieces>,
    /// The composer's base state of this lead's wardrobe (0: not seen yet). The game keeps one
    /// per lead and never refreshes it when the mod swaps characters, so it is how a stale base
    /// is told apart from another lead's.
    base_id: AtomicUsize,
    /// The base skin (see [`BASE_SKIN_OFF`]): the composer's state the look lives in (0: none
    /// yet), the 16 bytes of ours that hold the character's last look (its files are the base
    /// skin's), whether the base skin is what the lead wears now, whether it has been made in
    /// this session, whether the state is of a session before, and whether the player is still
    /// to be dressed in it.
    skin_state: AtomicUsize,
    skin_files: AtomicUsize,
    skin_worn: AtomicBool,
    skin_made: AtomicBool,
    skin_stale: AtomicBool,
    skin_retry: AtomicUsize,
    /// What the every-frame hook last acted on: the character's key, the look, whether off.
    seen: Mutex<Option<(u64, usize, bool)>>,
}

impl Lead {
    const fn new(index: usize, name: &'static str, key: u64) -> Lead {
        Lead {
            index,
            name,
            key,
            record: AtomicUsize::new(0),
            number: AtomicUsize::new(NO_MODEL as usize),
            own_look: AtomicUsize::new(0),
            own_count: AtomicUsize::new(0),
            look: AtomicUsize::new(0),
            other: AtomicU64::new(0),
            other_number: AtomicUsize::new(NO_MODEL as usize),
            other_record: AtomicUsize::new(0),
            stand_in_asked: AtomicBool::new(false),
            body_asked: AtomicBool::new(false),
            filed: AtomicUsize::new(0),
            looks: AtomicUsize::new(0),
            status: AtomicUsize::new(NOT_YET),
            busy: AtomicBool::new(false),
            loaded: AtomicBool::new(true),
            wearing_pieces: Mutex::new(Vec::new()),
            default_pieces: Mutex::new(Vec::new()),
            base_id: AtomicUsize::new(0),
            skin_state: AtomicUsize::new(0),
            skin_files: AtomicUsize::new(0),
            skin_worn: AtomicBool::new(false),
            skin_made: AtomicBool::new(false),
            skin_stale: AtomicBool::new(false),
            skin_retry: AtomicUsize::new(0),
            seen: Mutex::new(None),
        }
    }
}

static LEADS: [Lead; settings::LEADS] = [Lead::new(0, "Lucia", LUCIA_KEY), Lead::new(1, "Jason", JASON_KEY)];

/// For the menu: how many looks the character a lead wears has (0: not known yet).
pub fn looks(lead: usize) -> usize {
    let l = &LEADS[lead];
    let key = settings::character(lead).key;
    if key == 0 {
        return l.own_count.load(Relaxed);
    }
    if l.other.load(Relaxed) == key { l.looks.load(Relaxed) } else { 0 }
}

/// How many looks the mod adds to those of the character a lead is to wear: Vicki's base skin.
pub fn extra_looks(lead: usize) -> usize {
    usize::from(settings::character(lead).key == VICKI_KEY)
}

/// For the menu: how it stands with the character a lead is to wear.
pub fn status(lead: usize) -> usize {
    let l = &LEADS[lead];
    let key = settings::character(lead).key;
    if key == 0 {
        return if l.own_count.load(Relaxed) > 0 { READY } else if l.record.load(Relaxed) != 0 { NO_LOOKS } else { NOT_YET };
    }
    if l.other.load(Relaxed) == key { l.status.load(Relaxed) } else { NOT_YET }
}

fn at(rva: usize) -> usize {
    BASE.load(Relaxed) + rva
}

/// A call of one of the game's routines through the crash guard: `None` when it faulted inside
/// the game and was left out (see `guard`).
fn gcall(f: usize, args: [u64; 6], what: &str) -> Option<u64> {
    unsafe { guard::call(f, args, what) }
}

#[derive(Clone, Copy)]
struct Model {
    number: u32,
    record: usize,
}

fn record_of(number: u32) -> Option<usize> {
    if number == NO_MODEL {
        return None;
    }
    let in_use = mem::u64(at(IN_USE))? as usize;
    if mem::u8(in_use + (number >> 3) as usize)? >> (number & 7) & 1 == 0 {
        return None;
    }
    let records = mem::u64(at(RECORDS))? as usize;
    let stride = mem::u32(at(STRIDE))? as usize;
    if records == 0 {
        return None;
    }
    let record = mem::u64(records + number as usize * stride)? as usize;
    (record != 0).then_some(record)
}

/// The model of `key`, the way the game's own lookup goes through its map.
fn lookup(key: u64) -> Option<Model> {
    let buckets = u64::from(mem::u32(at(MAP_COUNT))?);
    if key == 0 || buckets == 0 {
        return None;
    }
    let bucket = at(MAP_BUCKETS) + (key % buckets) as usize * BUCKET;
    let entries = (mem::u32(bucket + 4)? as usize).min(1 << 20);
    let (keys, numbers) = (mem::u64(bucket + 8)? as usize, mem::u64(bucket + 0x18)? as usize);
    let i = (0..entries).find(|&i| mem::u64(keys + i * 8) == Some(key))?;
    let number = mem::u32(numbers + i * 4)? & NO_MODEL;
    Some(Model { number, record: record_of(number)? })
}

fn local_player() -> u64 {
    mem::u64(at(LOCAL_PLAYER)).unwrap_or(0)
}

/// A model's look of that number, as the game's routine fills it (12 bytes of the 16), and the
/// hash it is filed under. `None`: the call faulted inside the game (a character not fully
/// loaded) and was left out by the crash guard.
fn look_of(number: u32, index: usize) -> Option<([u8; 16], u32)> {
    let mut look = [0u8; 16];
    // SAFETY: the game's routine that fills a model's default appearance, 16 bytes of ours,
    // through the crash guard.
    unsafe { guard::call(at(DEFAULT_LOOK), [look.as_mut_ptr() as u64, u64::from(number), index as u64, 0, 0, 0], "the default-look routine (game+0x5b56080)") }?;
    Some((look, u32::from_le_bytes([look[4], look[5], look[6], look[7]])))
}

/// Has the game load a look's files for a model, as its make-the-player routine does. A fault
/// inside the loader is left out by the crash guard (the look may then not show).
fn ask_files(number: u32, look: usize) {
    let out: &'static mut [u8; 0x40] = Box::leak(Box::new([0u8; 0x40]));
    // SAFETY: the game's loader with the arguments its make-the-player routine gives it.
    unsafe { guard::call(at(LOAD_LOOK), [out.as_mut_ptr() as u64, u64::from(number), look as u64, 1, 0, 0], "the look-file loader (game+0x5bafa20)") };
}

impl Lead {
    /// The lead's own model, once the game's model map has it: its record, its number, and
    /// its own default look.
    fn known(&self) -> bool {
        if self.record.load(Relaxed) != 0 {
            return true;
        }
        let Some(own) = lookup(self.key) else {
            return false;
        };
        if self.busy.swap(true, Relaxed) {
            return false;
        }
        if self.record.load(Relaxed) == 0 {
            let Some((own_look, _)) = look_of(own.number, 0) else {
                self.busy.store(false, Relaxed);
                return false;
            };
            let look: &'static mut [u8; 16] = Box::leak(Box::new(own_look));
            self.own_look.store(look.as_ptr() as usize, Relaxed);
            self.number.store(own.number as usize, Relaxed);
            self.record.store(own.record, Relaxed);
            // The lead's own looks, counted the way `take` counts a character's: for as long as
            // the look is filed under the model's own hash and is not the first one again.
            let filed = mem::u32(own.record + RECORD_WARDROBE).unwrap_or(0);
            let (mut count, mut first) = (0usize, 0u32);
            while filed != 0 && count < MOST_LOOKS {
                let Some((look, under)) = look_of(own.number, count) else { break };
                let id = u32::from_le_bytes([look[0], look[1], look[2], look[3]]);
                if under != filed || (count > 0 && id == first) {
                    break;
                }
                if count == 0 {
                    first = id;
                }
                count += 1;
            }
            self.own_count.store(count, Relaxed);
        }
        self.busy.store(false, Relaxed);
        true
    }

    /// Whether the lead is to wear another character now, and that character's look is taken.
    fn wearing(&self) -> bool {
        if settings::restore() || !self.known() {
            return false;
        }
        let key = settings::character(self.index).key;
        // Themselves: their own model is worn only when a look other than the default is picked;
        // at the default (0) the game's own outfit is left as it is.
        let key = if key == 0 {
            if settings::look(self.index) == 0 {
                return false;
            }
            self.key
        } else {
            key
        };
        if self.other.load(Relaxed) == key {
            return self.status.load(Relaxed) == READY;
        }
        if self.busy.swap(true, Relaxed) {
            return false;
        }
        let taken = self.take(key);
        self.busy.store(false, Relaxed);
        taken
    }

    /// Takes the character of `key`: counts its looks, takes the one asked for into our 16
    /// bytes, and has the game load that look's files for the lead's model.
    fn take(&self, key: u64) -> bool {
        let who = settings::character(self.index).name;
        self.other_number.store(NO_MODEL as usize, Relaxed);
        self.other_record.store(0, Relaxed);
        let Some(other) = lookup(key) else {
            self.looks.store(0, Relaxed);
            self.status.store(NOT_FOUND, Relaxed);
            self.other.store(key, Relaxed);
            say(format_args!("{} wears: {who} (key {key:#018x}) is not among the game's models: left as the game has them", self.name));
            return false;
        };
        let filed = mem::u32(other.record + RECORD_WARDROBE).unwrap_or(0);
        say(format_args!("{} wears: reading {who}'s looks (model {}, filed {filed:#010x})", self.name, other.number));
        // The character's looks: numbers from 0 for as long as the look is filed under the
        // character's own hash and is not the first one again.
        let mut count = 0;
        let mut first = 0u32;
        while filed != 0 && count < MOST_LOOKS {
            let Some((look, under)) = look_of(other.number, count) else {
                // The game faulted reading this look. The first one: the character cannot be
                // worn (not tried again until it is picked anew). A later one: the looks read
                // so far are kept, as if the list ended here.
                if count == 0 {
                    self.looks.store(0, Relaxed);
                    self.status.store(NO_LOOKS, Relaxed);
                    self.other.store(key, Relaxed);
                    say(format_args!("{} wears: {who} (model {}): the game faulted reading its first look: cannot be worn, left as the game has them", self.name, other.number));
                    return false;
                }
                say(format_args!("{} wears: {who}: the game faulted reading look {count}: the {count} looks read so far are kept", self.name));
                break;
            };
            let id = u32::from_le_bytes([look[0], look[1], look[2], look[3]]);
            if under != filed || (count > 0 && id == first) {
                break;
            }
            if count == 0 {
                first = id;
            }
            count += 1;
        }
        if count == 0 {
            self.looks.store(0, Relaxed);
            self.status.store(NO_LOOKS, Relaxed);
            self.other.store(key, Relaxed);
            say(format_args!(
                "{} wears: {who} (model {}) has no looks of its own (filed under {filed:#010x}): cannot be worn, left as the game has them",
                self.name, other.number
            ));
            return false;
        }
        // The whole body the game's wardrobe composes from: the default look's pieces.
        if let Some((zero, _)) = look_of(other.number, 0) {
            if let Some(p) = look_pieces(zero.as_ptr() as u64) {
                if let Ok(mut d) = self.default_pieces.lock() {
                    *d = p;
                }
            }
        }
        // The look asked for: one of the character's own, or the one the mod adds after them
        // (Vicki's base skin); if that cannot be made, her last look.
        let asked = settings::look(self.index).min(count - 1 + extra_looks(self.index));
        let skin = if asked == count { self.base_skin(other.number, count, filed) } else { None };
        let index = if skin.is_some() { count } else { asked.min(count - 1) };
        let new = match skin {
            Some(made) => made,
            None => match look_of(other.number, index) {
                Some((look, _)) => look,
                None => {
                    self.looks.store(0, Relaxed);
                    self.status.store(NO_LOOKS, Relaxed);
                    self.other.store(key, Relaxed);
                    say(format_args!("{} wears: {who}: the game faulted reading look {index} again: cannot be worn, left as the game has them", self.name));
                    return false;
                }
            },
        };
        let look = match self.look.load(Relaxed) {
            0 => {
                let fresh: &'static mut [u8; 16] = Box::leak(Box::new([0u8; 16]));
                self.look.store(fresh.as_ptr() as usize, Relaxed);
                fresh.as_ptr() as usize
            }
            there => there,
        };
        // SAFETY: the 16 bytes of ours for this lead's look, written on the game's own thread.
        unsafe { std::ptr::copy_nonoverlapping(new.as_ptr(), look as *mut u8, 12) };
        self.skin_worn.store(skin.is_some(), Relaxed);
        if skin.is_none() {
            ask_files(self.files_model(), look);
            self.note_pieces(look, who);
        }
        self.filed.store(filed as usize, Relaxed);
        self.looks.store(count, Relaxed);
        // `loaded` is left as it is: the files are asked for again when the lead's ped is
        // built this session, as the built-in mod and alpha 4.0 did.
        self.other_number.store(other.number as usize, Relaxed);
        self.other_record.store(other.record, Relaxed);
        self.stand_in_asked.store(false, Relaxed);
        self.status.store(READY, Relaxed);
        self.other.store(key, Relaxed);
        say(format_args!(
            "{} wears: peds of {}'s model {} (record {:#x}) are dressed as {who} in {:02x?} (model {}, look {index} of {count}); its files were asked for",
            self.name,
            self.name,
            self.number.load(Relaxed),
            self.record.load(Relaxed),
            &new[..12],
            other.number
        ));
        true
    }

    /// Asks the game to dress the player (if a ped of this lead's model) in `look` at once.
    fn dress_player(&self, look: usize, what: &str) -> bool {
        let player = local_player();
        let model = mem::u64(player as usize + 0x20);
        // The body mode's model is this lead's ped even while the mod is OFF (restoring): the
        // setting, not the live `body_lucia`/`body_theirs` (both false while restoring), decides,
        // so the switch back dresses the ped at once instead of at the game's next dress.
        let theirs = settings::body_theirs(self.index) && model == Some(self.other_record.load(Relaxed) as u64)
            || settings::body_lucia(self.index) && model == Some(LEADS[0].record.load(Relaxed) as u64);
        if player == 0 || (model != Some(self.record.load(Relaxed) as u64) && !theirs) {
            say(format_args!("  the player is not {} now: it shows when the game next dresses them", self.name));
            return true;
        }
        // SAFETY: two of the game's routines with the arguments its own code gives them,
        // through the crash guard, on the game's own thread.
        let record = unsafe { guard::call(at(OUTFIT_RECORD_OF), [look as u64, 0, 0, 0, 0, 0], "the outfit-record routine (game+0x2778940)") }.unwrap_or(0) as usize;
        let Some(token) = mem::u64(record + 0x3d8).filter(|_| record >= 0x1_0000) else {
            say(format_args!("  the outfit record of {what} was not found: it shows when the game next dresses them"));
            return false;
        };
        let blocks = [[0u8; 32]; 2];
        // SAFETY: as above; the blocks are ours and empty.
        let done = unsafe { guard::call(at(DRESS), [player, look as u64, 2, token, blocks[0].as_ptr() as u64, blocks[1].as_ptr() as u64], "the dress routine (game+0x19e4e60)") }.unwrap_or(0);
        say(format_args!("  the game was asked to dress the player's ped at {player:#x} in {what}: {}", if done != 0 { "taken" } else { "refused" }));
        done != 0
    }

    /// After a change of the character or of the look, or the mod turned on: the look asked
    /// for is taken into the same 16 bytes, its files asked for, and the player dressed in it.
    fn put_on(&self) {
        if !self.wearing() {
            return;
        }
        let Some(other) = lookup(self.other.load(Relaxed)) else {
            return;
        };
        let count = self.looks.load(Relaxed).max(1);
        let asked = settings::look(self.index).min(count - 1 + extra_looks(self.index));
        let skin = if asked == count { self.base_skin(other.number, count, self.filed.load(Relaxed) as u32) } else { None };
        let index = if skin.is_some() { count } else { asked.min(count - 1) };
        let new = match skin {
            Some(made) => made,
            None => {
                let Some((new, under)) = look_of(other.number, index) else {
                    say(format_args!("{} wears: {}'s look {index} could not be read: the look stays as it is", self.name, settings::character(self.index).name));
                    return;
                };
                if under as usize != self.filed.load(Relaxed) {
                    say(format_args!("{} wears: {} has no look {index}: the look stays as it is", self.name, settings::character(self.index).name));
                    return;
                }
                new
            }
        };
        let look = self.look.load(Relaxed);
        // SAFETY: the 16 bytes of ours for this lead's look, written on the game's own thread.
        unsafe { std::ptr::copy_nonoverlapping(new.as_ptr(), look as *mut u8, 12) };
        self.skin_worn.store(skin.is_some(), Relaxed);
        if skin.is_none() {
            ask_files(self.files_model(), look);
            self.note_pieces(look, settings::character(self.index).name);
        }
        say(format_args!(
            "{} wears: the look is now {:02x?} ({}, look {index}{})",
            self.name,
            &new[..12],
            settings::character(self.index).name,
            if skin.is_some() { ", the base skin" } else { "" }
        ));
        // A look just made is at times not taken in the same frame: asked again for a while.
        let dressed = self.dress_player(look, if skin.is_some() { "the base skin" } else { "the other look" });
        self.skin_retry.store(if skin.is_some() && !dressed { 60 } else { 0 }, Relaxed);
    }

    /// The look whose files the worn look needs: itself, or for the base skin the character's
    /// last look (the base skin is that look with pieces left out).
    fn files_look(&self) -> usize {
        if self.skin_worn.load(Relaxed) { self.skin_files.load(Relaxed) } else { self.look.load(Relaxed) }
    }

    /// Vicki's base skin (see [`BASE_SKIN_OFF`]): her last look's pieces without the five, put
    /// together by the game's composer in a state of ours, which the look lives in until it is
    /// made again. `None`: it could not be made now.
    fn base_skin(&self, number: u32, count: usize, filed: u32) -> Option<[u8; 16]> {
        let who = settings::character(self.index).name;
        let Some((last, _)) = look_of(number, count - 1) else {
            say(format_args!("{} wears: {who}'s base skin: the last look could not be read: not made", self.name));
            return None;
        };
        let files = match self.skin_files.load(Relaxed) {
            0 => {
                let fresh: &'static mut [u8; 16] = Box::leak(Box::new([0u8; 16]));
                self.skin_files.store(fresh.as_ptr() as usize, Relaxed);
                fresh.as_ptr() as usize
            }
            there => there,
        };
        // SAFETY: 16 bytes of ours, written on the game's own thread.
        unsafe { std::ptr::copy_nonoverlapping(last.as_ptr(), files as *mut u8, 12) };
        ask_files(self.number.load(Relaxed) as u32, files);
        let Some(whole) = look_pieces(files as u64).filter(|p| !p.is_empty()) else {
            say(format_args!("{} wears: {who}'s base skin: the pieces of look {} could not be read: not made", self.name, count - 1));
            return None;
        };
        let pieces: Pieces = whole.iter().filter(|p| !BASE_SKIN_OFF.contains(&p.0)).copied().collect();
        let c = composer();
        let mut out = Sixteen([0; 16]);
        let (place, blocks) = (Sixteen([0; 16]), [[0u8; 32]; 2]);
        let stale = self.skin_stale.swap(false, Relaxed);
        let mut made = false;
        // SAFETY: on the game's own thread, under the game's lock for its composer, with a state
        // that is ours; the routines get the arguments the game's own composer gives them (as
        // the test builds 0.5.3 to 0.5.6 did). Each call goes through the crash guard; on a
        // fault the state is given back and the lock left as the game's composer needs it.
        unsafe {
            let locked = gcall(c.lock as usize, [c.the_lock as u64, 0, 0, 0, 0, 0], "the composer lock").is_some();
            let mut state = self.skin_state.load(Relaxed) as u32;
            if locked && state != 0 && stale {
                // The state of the session before is given back first.
                let _ = gcall(c.clear as usize, [u64::from(state), 0, 0, 0, 0, 0], "the composer's clear");
                let _ = gcall(c.release as usize, [u64::from(state), 0, 0, 0, 0, 0], "the composer's release");
                state = 0;
            }
            if locked && state == 0 {
                let (mut fresh, mut reused) = (0u32, 0u8);
                if gcall(c.alloc as usize, [&mut fresh as *mut u32 as u64, &mut reused as *mut u8 as u64, 1, 0, 0, 0], "the composer's allocator").is_some()
                    && fresh != 0
                    && fresh != u32::MAX
                {
                    state = fresh;
                }
                self.skin_state.store(state as usize, Relaxed);
            }
            if locked && state != 0 {
                let mut ok = gcall(c.clear as usize, [u64::from(state), 0, 0, 0, 0, 0], "the composer's clear").is_some();
                for piece in &pieces {
                    if !ok {
                        break;
                    }
                    let pair = [piece.0, piece.1];
                    ok = gcall(c.add as usize, [pair.as_ptr() as u64, u64::from(state), 0, 0, 0, 0], "the composer's add").is_some();
                }
                let entry = if ok { gcall(c.entry_of as usize, [u64::from(state), 0, 0, 0, 0, 0], "the composer's entry reader").unwrap_or(0) as usize } else { 0 };
                if entry >= 0x1_0000 && mem::u32(entry + 4).is_some() {
                    if mem::u32(entry + 4) == Some(0) {
                        ((entry + 4) as *mut u32).write_unaligned(filed ^ 0x5a5a_0015);
                    }
                    let _ = gcall(c.recompute as usize, [entry as u64, 0, 0, 0, 0, 0], "the composer's recompute");
                    if gcall(c.make as usize, [out.0.as_mut_ptr() as u64, entry as u64, 1, place.0.as_ptr() as u64, blocks[0].as_ptr() as u64, blocks[1].as_ptr() as u64], "the composer's make").is_some() {
                        made = out.0[..8] != [0u8; 8];
                    }
                }
            }
            if locked {
                let _ = gcall(c.unlock as usize, [c.the_lock as u64, 0, 0, 0, 0, 0], "the composer unlock");
            }
        }
        say(format_args!(
            "{} wears: {who}'s base skin: look {} has {} pieces, {} left out, {} put together: {}",
            self.name,
            count - 1,
            whole.len(),
            whole.len() - pieces.len(),
            pieces.len(),
            if made { format!("the look made is {:02x?}", &out.0[..12]) } else { "no look came of it".to_string() }
        ));
        if !made {
            return None;
        }
        if let Ok(mut held) = self.wearing_pieces.lock() {
            *held = pieces;
        }
        self.skin_made.store(true, Relaxed);
        Some(out.0)
    }

    /// In a new session the base skin's look is gone with the session before: made again at
    /// the first request to dress or build a ped, into the same 16 bytes.
    fn skin_again(&self) {
        if !self.skin_worn.load(Relaxed) || self.skin_made.load(Relaxed) {
            return;
        }
        let key = settings::character(self.index).key;
        if key == 0 || settings::restore() || self.other.load(Relaxed) != key || self.status.load(Relaxed) != READY {
            return;
        }
        let (Some(other), look) = (lookup(key), self.look.load(Relaxed)) else {
            return;
        };
        // Tried once a session: if it cannot be made, the look of the session before stays in
        // the 16 bytes and the guard decides.
        self.skin_made.store(true, Relaxed);
        if let Some(made) = self.base_skin(other.number, self.looks.load(Relaxed).max(1), self.filed.load(Relaxed) as u32) {
            // SAFETY: the 16 bytes of ours for this lead's look, written on the game's own thread.
            unsafe { std::ptr::copy_nonoverlapping(made.as_ptr(), look as *mut u8, 12) };
        }
    }

    /// The lead as the game has them again, at once: dressed in their own default look.
    fn take_off(&self) {
        let own = self.own_look.load(Relaxed);
        if !self.known() || own == 0 {
            return;
        }
        // The ped may still be the body mode's model (Lucia's, the character's): the own look's
        // files are asked for that model, so the switch back is immediate, not at the next load.
        let model = mem::u64(local_player() as usize + 0x20);
        let number = if settings::body_lucia(self.index) && model == Some(LEADS[0].record.load(Relaxed) as u64) {
            LEADS[0].number.load(Relaxed)
        } else if settings::body_theirs(self.index) && model == Some(self.other_record.load(Relaxed) as u64) {
            self.other_number.load(Relaxed)
        } else {
            self.number.load(Relaxed)
        };
        ask_files(number as u32, own);
        self.dress_player(own, "their own default look");
    }

    /// Has the game load the look's files for the lead's model if this session has not yet.
    fn files_this_session(&self, look: u64) {
        if self.loaded.swap(true, Relaxed) || look == 0 {
            return;
        }
        let files = if look as usize == self.look.load(Relaxed) { self.files_look() } else { look as usize };
        ask_files(self.number.load(Relaxed) as u32, files);
        say(format_args!("{} wears: a new session: the look's files were asked for again", self.name));
    }

    /// The look to put on in place of `appearance`, if any.
    fn worn(&self, appearance: u64) -> Option<u64> {
        self.worn_under(appearance, settings::wardrobe(self.index))
    }

    /// How many times in a row the game has now asked for the outfit at `appearance`, which is
    /// about to be replaced because the wardrobe is OFF; 0 for a request that does not count.
    /// From `INSIST_TIMES` on the game is taken to insist (`dress_called` then answers "done").
    ///
    /// Reported 2026-12-07 (alpha 1.4 on another build of the runtime, Lucia as Vicki, wardrobe
    /// OFF, some way into the story): the game asked to dress the lead in an outfit it had put
    /// together itself about twice a second without end, 2,802 times in half an hour, one outfit
    /// every 460 ms or two in turn. Each was answered with the look picked in F5, so the lead was
    /// dressed anew twice a second: a constant flicker. With the wardrobe ON the same outfit was
    /// left alone and the game stopped asking after a few more. So the game asks again for as
    /// long as the lead does not wear what it asked for; why it does so there and not in our own
    /// games is not known.
    ///
    /// Only an outfit the wardrobe ON would leave alone counts: one with a body to show that is
    /// not Lucia's own. Such an outfit asked for `INSIST_TIMES` times, each within `INSIST_GAP`
    /// of the time before and each replaced, is the game insisting.
    ///
    /// Test 1 (2026-12-07) switched the wardrobe ON at that point: the flicker stopped 9 times of
    /// 9, and the lead then wore the game's outfit, which was the look picked in F5 with one to
    /// three pieces exchanged, one of them the same every time (c3a087dc:69b66474, "back to
    /// orange bikini"): the game puts one clothing piece onto whatever the lead wears and asks
    /// until the lead wears it.
    fn insisted(&self, appearance: u64) -> u32 {
        if !self.wearing() || settings::wardrobe(self.index) != Wardrobe::Off || !mem::u8(appearance as usize + 8).is_some_and(|k| k & 0xf == 3) {
            return 0;
        }
        let Some(filed) = mem::u32(appearance as usize + 4) else {
            return 0;
        };
        // What the menu's ON is for this lead.
        let on = if self.index == 0 { Wardrobe::Auto } else { Wardrobe::On };
        if self.worn_under(appearance, on).is_some() {
            return 0;
        }
        let now = std::time::Instant::now();
        let Ok(mut all) = INSIST.lock() else {
            return 0;
        };
        let seen = &mut all[self.index];
        seen.retain(|(_, when, _)| now.duration_since(*when) < INSIST_GAP);
        match seen.iter_mut().find(|(f, _, _)| *f == filed) {
            Some(entry) => {
                entry.1 = now;
                entry.2 = entry.2.saturating_add(1);
                entry.2
            }
            None => {
                if seen.len() < 16 {
                    seen.push((filed, now, 1));
                }
                1
            }
        }
    }

    /// What the outfit at `appearance` has that the worn look has not, and the other way round:
    /// for the log, when the game insists on it.
    fn against_worn(&self, appearance: u64) -> String {
        let text = |list: Vec<&(u32, u32)>| list.iter().map(|(c, w)| format!("{c:08x}:{w:08x}")).collect::<Vec<_>>().join(" ");
        match (look_pieces(appearance), look_pieces(self.look.load(Relaxed) as u64)) {
            (Some(theirs), Some(ours)) => format!(
                "it has, and the outfit picked in F5 has not: [{}]; the outfit picked in F5 has, and it has not: [{}]",
                text(theirs.iter().filter(|p| !ours.contains(p)).collect()),
                text(ours.iter().filter(|p| !theirs.contains(p)).collect())
            ),
            _ => "its pieces could not be read".to_string(),
        }
    }

    /// `worn` with the wardrobe as `mode`.
    fn worn_under(&self, appearance: u64, mode: Wardrobe) -> Option<u64> {
        if appearance < 0x1_0000 {
            return None;
        }
        let filed = mem::u32(appearance as usize + 4)?;
        let composed = mem::u8(appearance as usize + 8).is_some_and(|k| k & 0xf == 3);
        if !self.wearing() {
            // The way back. Lucia's: a composed outfit that holds none of her own body (made
            // while she wore another character) is replaced by her own default look.
            //
            // Only once the lead has played as someone else (`settings::swapped`). Until then
            // nothing is read and nothing replaced: the game also makes outfits of Lucia's own
            // with only her head in them (20 of the 39 pieces of the whole one in the report of
            // 2026-12-06), and those hold none of the body parts either. And never one whose
            // pieces are all part of an outfit of hers seen this session with her body in it.
            //
            // Jason's (since alpha 1.4): he had none, and a save made while he played as Raul,
            // loaded with Jason as himself, showed him invisible (2026-12-06: the outfit on
            // record no longer fits him). There is no list of his body parts, so the outfit is
            // weighed against his own default look.
            let own = self.own_look.load(Relaxed) as u64;
            if !composed || own == 0 || !settings::swapped(self.index) {
                return None;
            }
            let pieces = look_pieces(appearance)?;
            if self.index == 0 {
                if lucias_body(&pieces) || part_of_hers(&pieces) {
                    return None;
                }
                return Some(own);
            }
            // Seen 2026-12-06 on the save itself: the outfit the game puts together for Jason
            // as himself after he played as Raul holds 13 pieces, 7 of the 37 of his own default
            // look: his hair and clothes with no body under them. The same guard as for a worn
            // look: under two thirds of his own look's pieces, and his own default look is put
            // on in its place.
            let whole = look_pieces(own)?;
            let held = whole.iter().filter(|p| pieces.contains(p)).count();
            let bodiless = !whole.is_empty() && held * 3 < whole.len() * 2;
            let id = mem::u32(appearance as usize).unwrap_or(0);
            if let Ok(mut said) = GUARDED.lock() {
                if !said.contains(&(id, filed)) && said.len() < 4096 {
                    said.push((id, filed));
                    say(format_args!(
                        "{} wears: the game's outfit id {id:#010x} filed {filed:#010x} ({} pieces) holds {held} of his own default look's {}: {}",
                        self.name,
                        pieces.len(),
                        whole.len(),
                        if bodiless { "no body in it, his own default look is put on in its place" } else { "left as it is" }
                    ));
                }
            }
            return bodiless.then_some(own);
        }
        // The worn look itself, asked for again (the game copies a ped's look to another ped,
        // and the base skin is a composed look of our own): never replaced.
        let ours = self.look.load(Relaxed);
        if ours != 0 && mem::u64(appearance as usize).is_some() && mem::u64(appearance as usize) == mem::u64(ours) {
            return None;
        }
        // Test 12: an outfit of the game's with exactly the pieces of the look the lead wears is
        // that look, put together by the game itself (a state finished with only its base):
        // left as it is, also with the wardrobe OFF.
        // Test 16: "exactly" was one piece too strict. For looks 13 and 14 the game's own
        // outfit held every piece of the worn look and one more, 18cd978d, which the game adds
        // by itself (it goes with the heels b9871841: their neighbour in the outfit's records)
        // and which the look as the wardrobe file lists it does not name. So: every piece of
        // the worn look, and at most four more.
        //
        // Test 17: back to "exactly". The one more piece was Lucia's own tank top (18cd978d,
        // tanktops/garment in our table of her wardrobe): the game covers a bare chest by
        // itself, and with "at most four more" allowed, looks 13, 14 and the base skin came out
        // dressed. Such pieces are now kept out of the state as it is put together
        // (`piece_added`, `KEPT_STATE`), so the game's outfit is the worn look to the piece.
        if composed && mode == Wardrobe::Off {
            if let Some(pieces) = look_pieces(appearance) {
                let (held, of) = self.of_worn(&pieces);
                if of > 0 && held == of && pieces.len() == of {
                    return None;
                }
            }
        }
        if composed {
            if mode != Wardrobe::Off {
                let pieces = look_pieces(appearance);
                // Lucia's own body in it: put together from nothing for Lucia herself.
                let hers = self.index == 0 && pieces.as_ref().is_some_and(|p| lucias_body(p));
                // The guard: an outfit of the game's that holds neither Lucia's own body nor
                // at least half of the pieces of the look the lead wears has no body to show
                // (seen 2026-12-05: 20 to 23 pieces, drawn as floating clothes). It is not let
                // through; the worn look is put on in its place.
                let (held, of) = pieces.as_ref().map_or((0, 0), |p| self.of_worn(p));
                // Two thirds since alpha 1.1 (0.6.2 had three quarters, 0.5.1 a half). Every
                // outfit seen without a body held 60% of the worn look's pieces or fewer (21 of
                // Vicki's 35, 15 of Raul's 26), every whole one 77% or more (27 of 35, with the
                // save's clothes in place of some of hers): two thirds leaves room both ways.
                // With the files asked for early (`ready_early`) the game should no longer
                // hand such an outfit over at a load at all; this stays for what is left.
                // An outfit that holds most of the default look's body is not bodiless even
                // when the worn look is a revealing one that lists only part of that body
                // (`has_default_body`): the wardrobe composes from the whole body.
                let bodiless = pieces.is_some() && of > 0 && !hers && held * 3 < of * 2 && !self.has_default_body(pieces.as_ref());
                let through = match mode {
                    Wardrobe::On => !bodiless,
                    _ => !hers && !bodiless,
                };
                if through {
                    return None;
                }
                if bodiless {
                    let id = mem::u32(appearance as usize).unwrap_or(0);
                    if let Ok(mut said) = GUARDED.lock() {
                        if !said.contains(&(id, filed)) && said.len() < 4096 {
                            said.push((id, filed));
                            say(format_args!(
                                "{} wears: the game's outfit id {id:#010x} filed {filed:#010x} holds no body ({held} of the worn look's {of} pieces): the worn look is put on in its place",
                                self.name
                            ));
                        }
                    }
                }
            }
        }
        // A look of kind 1 is one piece the game adds on top of what the ped wears, not an
        // outfit: its id and filed hash are the piece's component and variant (read on
        // 2026-12-06: c23382aa:79928467 and ee2e4ae4:79928467 while a stash bag was carried,
        // asked for some ten times a second; b991af9e:44e21c90 after a grenade, 2026-12-02).
        // It is left to the game. Every version up to alpha 1.1 put the whole worn look in its
        // place: the bag's straps did not show, and a lead in an outfit of the game's wardrobe
        // was back in the character's plain look and hair ("picking up a bag or using
        // parachute/body armour causes the clothes to change back", reported 2026-12-06).
        if mem::u8(appearance as usize + 8).is_some_and(|k| k & 0xf == 1) {
            let id = mem::u32(appearance as usize).unwrap_or(0);
            if let Ok(mut said) = GUARDED.lock() {
                if !said.contains(&(id, filed)) && said.len() < 4096 {
                    said.push((id, filed));
                    say(format_args!("{} wears: a piece the game adds by itself ({id:08x}:{filed:08x}, a look of kind 1) is left to the game", self.name));
                }
            }
            return None;
        }
        (filed as usize != self.filed.load(Relaxed)).then(|| self.look.load(Relaxed) as u64)
    }

    /// EXPERIMENTAL (alpha 1.5), "body: theirs": whether this lead is to be built from the
    /// character's own model, skeleton and all, where otherwise the lead keeps their own model
    /// and wears the character's look. Asked for the other kind (a man for Lucia, a woman for
    /// Jason): on the lead's own skeleton such a look has stretched hands (2026-12-07). What it
    /// costs is not known yet; expected: the game's wardrobe does not fit (every outfit it
    /// puts together is replaced by the look picked), and what the game does by the lead's
    /// model may not happen. Takes effect when the ped is next built (a load). No side effects.
    fn body_theirs(&self) -> bool {
        let key = settings::character(self.index).key;
        settings::body_theirs(self.index)
            && key != 0
            // Never the other lead's model: a ped of it is that lead's.
            && !settings::LEAD_KEYS.contains(&key)
            && !settings::restore()
            && self.other.load(Relaxed) == key
            && self.status.load(Relaxed) == READY
            && self.other_number.load(Relaxed) != NO_MODEL as usize
    }

    /// "Body: Lucia's" (experimental, Jason only): the ped is built from Lucia's model in the
    /// character's look. The body never changes with the character picked, so swaps stay live;
    /// Lucia's identity is left as it is, so the voice is Lucia's (female).
    fn body_lucia(&self) -> bool {
        let key = settings::character(self.index).key;
        settings::body_lucia(self.index)
            && key != 0
            && !settings::restore()
            && self.other.load(Relaxed) == key
            && self.status.load(Relaxed) == READY
    }

    /// The model whose files the picked look is asked for: Lucia's while her body is lent.
    fn files_model(&self) -> u32 {
        if settings::body_lucia(self.index) && settings::character(self.index).key != 0 && !settings::restore() {
            LEADS[0].number.load(Relaxed) as u32
        } else {
            self.number.load(Relaxed) as u32
        }
    }

    /// "Body: theirs": the look to put on a ped of the character's model in place of
    /// `appearance`: the look picked, unless what is asked for is that look, one of the
    /// character's own ordinary looks (the game's own ped of that character keeps its looks),
    /// or a single piece the game adds.
    fn body_worn(&self, appearance: u64) -> Option<u64> {
        let look = self.look.load(Relaxed) as u64;
        if look == 0 || appearance < 0x1_0000 {
            return None;
        }
        if mem::u64(appearance as usize) == mem::u64(look as usize) {
            return None;
        }
        let kind = mem::u8(appearance as usize + 8)? & 0xf;
        let filed = mem::u32(appearance as usize + 4)?;
        if kind == 1 || (kind == 4 && filed as usize == self.filed.load(Relaxed)) {
            return None;
        }
        // Test 26 (2026-12-09): a story script that re-dresses the lead over and over (the pendant
        // loop) made the lead flicker with Body: Theirs, with the wardrobe on or off: this path
        // replaced every outfit. Now as on the lead's own body: with the wardrobe on, the game's
        // composed outfits go on; with it off, an outfit the game composed that already is the
        // picked look piece for piece (what test 18's fit at the merge makes of it) is left alone.
        // Test 29: the wardrobe setting is not followed here any more: the game's own wardrobe
        // outfits are made of the lead's clothing, which does not fit another model (the user saw
        // Jason on Raul's body invisible with the wardrobe on, 2026-12-09). On a character's own
        // body the lead always wears the character's outfits; only the no-flicker rule stays.
        if kind == 3 {
            if let Some(pieces) = look_pieces(appearance) {
                let (held, of) = self.of_worn(&pieces);
                if of > 0 && held == of && pieces.len() == of {
                    return None;
                }
            }
        }
        Some(look)
    }

    /// "Body: theirs": has the game load the look's files for the character's own model, once
    /// a session.
    fn body_files(&self) {
        if self.body_asked.swap(true, Relaxed) {
            return;
        }
        ask_files(self.other_number.load(Relaxed) as u32, self.files_look());
        say(format_args!(
            "{} wears: body: theirs (experimental): the look's files were asked for, for {}'s own model {}",
            self.name,
            settings::character(self.index).name,
            self.other_number.load(Relaxed)
        ));
    }
    /// "Body: Lucia's": the picked look's files asked for Lucia's model, once a session.
    fn lucia_files(&self) {
        if self.body_asked.swap(true, Relaxed) {
            return;
        }
        ask_files(LEADS[0].number.load(Relaxed) as u32, self.files_look());
        say(format_args!(
            "{} wears: body: Lucia's (experimental): the look's files were asked for, for Lucia's model {}",
            self.name,
            LEADS[0].number.load(Relaxed)
        ));
    }

    /// "Swap places" (alpha 1.3): whether peds of the character this lead plays as are to be
    /// shown as the lead. No side effects: the character is taken elsewhere. Seen working on
    /// 2026-12-06 for Vicki (chapter 2) and Mandy (chapter 1), also while Jason was played:
    /// the game built and dressed the character's ped in one of its ordinary looks, and with
    /// the lead's own default look in its place the ped showed as Lucia.
    fn played(&self) -> bool {
        let key = settings::character(self.index).key;
        settings::swap_places() && !settings::body_theirs(self.index) && key != 0 && !settings::restore() && self.other.load(Relaxed) == key && self.status.load(Relaxed) == READY
    }

    /// "Swap places": the look to put on a ped of the character this lead plays as, in place of
    /// `appearance`: the lead's own default look. Only one of a model's ordinary looks (kind 4)
    /// is replaced, and never the lead's own look again; an outfit the game composed (kind 3)
    /// and a single piece it adds (kind 1) are left as they are.
    fn stand_in(&self, appearance: u64) -> Option<u64> {
        let own = self.own_look.load(Relaxed) as u64;
        if own == 0 || appearance < 0x1_0000 {
            return None;
        }
        if mem::u8(appearance as usize + 8)? & 0xf != 4 || mem::u32(appearance as usize + 4)? == mem::u32(own as usize + 4)? {
            return None;
        }
        Some(own)
    }

    /// "Swap places": has the game load the lead's own look's files for the character's model,
    /// once a session.
    fn stand_in_files(&self) {
        let (number, own) = (self.other_number.load(Relaxed), self.own_look.load(Relaxed));
        if number == NO_MODEL as usize || own == 0 || self.stand_in_asked.swap(true, Relaxed) {
            return;
        }
        ask_files(number as u32, own);
        say(format_args!(
            "swap places: {}'s own look's files were asked for, for {}'s model {number}",
            self.name,
            settings::character(self.index).name
        ));
    }

    /// How many pieces of the look the lead wears `pieces` holds, and how many that look has.
    fn of_worn(&self, pieces: &[(u32, u32)]) -> (usize, usize) {
        match self.wearing_pieces.lock() {
            Ok(worn) => (worn.iter().filter(|p| pieces.contains(p)).count(), worn.len()),
            Err(_) => (0, 0),
        }
    }

    /// The character's whole default body (look 0's pieces), read again if the take came before
    /// the look's files were loaded and got none (seen 2026-12-13: Vicki, kind 0xff030404, 0).
    fn default_body(&self) -> Option<Pieces> {
        if let Ok(d) = self.default_pieces.lock() {
            if !d.is_empty() {
                return Some(d.clone());
            }
        }
        let number = self.other_number.load(Relaxed) as u32;
        let (zero, _) = look_of(number, 0)?;
        let p = look_pieces(zero.as_ptr() as u64)?;
        if p.is_empty() {
            return None;
        }
        if let Ok(mut d) = self.default_pieces.lock() {
            *d = p.clone();
        }
        Some(p)
    }

    /// The body the lead's ped renders right now, read with the game's own fill-a-state-from-a-ped
    /// routine into a state of ours and given back. Some characters' look 0 never composes
    /// (Vicki, kind 0xff030404, 0 pieces), so the look's data cannot always name the body; the
    /// ped can. `None`: the player's ped is not this lead's, or the fill faulted.
    fn ped_body(&self) -> Option<Pieces> {
        let ped = local_player();
        let model = mem::u64(ped as usize + 0x20)?;
        let mine = model == self.record.load(Relaxed) as u64
            || self.body_lucia() && model == LEADS[0].record.load(Relaxed) as u64
            || self.body_theirs() && model == self.other_record.load(Relaxed) as u64;
        if ped == 0 || !mine {
            return None;
        }
        let c = composer();
        let (mut state, mut reused) = (0u32, 0u8);
        gcall(c.alloc as usize, [&mut state as *mut u32 as u64, &mut reused as *mut u8 as u64, 1, 0, 0, 0], "the composer's allocator")?;
        let filled = gcall(at(0x01ad_8e10), [ped, u64::from(state), 0, 0, 0, 0], "fill a state from a ped (body)");
        let pieces = if filled.is_some() { items_of_state(state) } else { Vec::new() };
        let _ = gcall(c.release as usize, [u64::from(state), 0, 0, 0, 0, 0], "the composer's release");
        if pieces.is_empty() { None } else { Some(pieces) }
    }

    /// Whether the outfit holds most of the body the game composes from: the default look's
    /// pieces (the character's, or the lead's own when they wear themselves). A revealing worn
    /// look lists only part of that body, so the worn-look fraction alone would call such an
    /// outfit bodiless (seen 2026-12-13: Kat's look 2, 13 of 28, every wardrobe outfit replaced).
    fn has_default_body(&self, pieces: Option<&Pieces>) -> bool {
        let Some(pieces) = pieces else { return false };
        let full = if settings::character(self.index).key == 0 {
            look_pieces(self.own_look.load(Relaxed) as u64)
        } else {
            self.default_body()
        };
        match full {
            Some(d) => !d.is_empty() && d.iter().filter(|p| pieces.contains(p)).count() * 3 >= d.len() * 2,
            None => false,
        }
    }

    /// Reads the pieces of the look the lead now wears, for the guard, and writes them down.
    fn note_pieces(&self, look: usize, _who: &str) {
        let pieces = look_pieces(look as u64).unwrap_or_default();
        if let Ok(mut held) = self.wearing_pieces.lock() {
            *held = pieces;
        }
    }
}
/// The lead whose model record is `record`, if the game's map has that lead yet.
fn lead_of_record(record: u64, ped: u64) -> Option<&'static Lead> {
    // "Body: Lucia's": Jason's ped carries Lucia's record. The player's ped is Jason's; any
    // other ped of that record is Lucia herself.
    if record != 0 && record == LEADS[0].record.load(Relaxed) as u64 && LEADS[1].body_lucia() && ped != 0 && ped == local_player() {
        return Some(&LEADS[1]);
    }
    LEADS.iter().find(|l| l.known() && l.record.load(Relaxed) as u64 == record)
}

static PLACES_SAID: AtomicU64 = AtomicU64::new(0);

/// "Swap places": a ped of the character a lead plays as is dressed (`ped` its address) or built
/// (`ped` 0): the appearance in `rdx` is replaced by the lead's own default look where
/// [`Lead::stand_in`] says so. Every request is written down, the first 3000 of a run.
fn swap_in(lead: &Lead, regs: &mut Regs, what: &str, ped: u64) {
    let appearance = regs.rdx;
    let stand_in = lead.stand_in(appearance);
    if stand_in.is_some() {
        lead.stand_in_files();
    }
    if PLACES_SAID.fetch_add(1, Relaxed) < 3000 {
        let who = settings::character(lead.index).name;
        if appearance < 0x1_0000 {
            say(format_args!("swap places: a ped of {who}'s model is {what} with no look given: left as it is (ped {ped:#x})"));
        } else {
            say(format_args!(
                "swap places: a ped of {who}'s model is {what} {} (look id {:#010x} filed {:#010x} kind {:#010x}; ped {ped:#x}; asked from game+{:#x})",
                if stand_in.is_some() { format!("as {}, in {}'s own default look", lead.name, lead.name) } else { "in a look left as it is".to_string() },
                mem::u32(appearance as usize).unwrap_or(0),
                mem::u32(appearance as usize + 4).unwrap_or(0),
                mem::u32(appearance as usize + 8).unwrap_or(0),
                regs.ret.wrapping_sub(BASE.load(Relaxed) as u64)
            ));
        }
    }
    if let Some(own) = stand_in {
        regs.rdx = own;
    }
}

/// Whether `pieces` hold one of Lucia's own body parts.
fn lucias_body(pieces: &[(u32, u32)]) -> bool {
    pieces.iter().any(|(component, _)| LUCIA_BODY.contains(component))
}

/// Whether every one of `pieces` is in an outfit read this session that holds Lucia's own body:
/// a part of her own outfit (her head alone, for one), not an outfit made as someone else.
fn part_of_hers(pieces: &[(u32, u32)]) -> bool {
    let Ok(seen) = PIECES_SEEN.lock() else {
        return false;
    };
    seen.iter().any(|(_, whole)| whole.as_ref().is_some_and(|w| lucias_body(w) && pieces.iter().all(|p| w.contains(p))))
}

/// A look's pieces as text for the log: `component:wardrobe` in hex.
fn shown(pieces: &[(u32, u32)]) -> String {
    pieces.iter().map(|(c, w)| format!("{c:08x}:{w:08x}")).collect::<Vec<_>>().join(" ")
}

/// The pieces of the look at `asked` ({component, wardrobe} pairs), opened with the game's own
/// composer under its lock: a state of our own, emptied, the look added, its entry read (the
/// count at `+0x4c`, the pairs behind `+0x50`), the state emptied and given back. Kept for the
/// session by look id and filed hash, and written to the log the first time. `None`: the look
/// could not be read.
fn look_pieces(asked: u64) -> Option<Pieces> {
    let (Some(id), Some(filed)) = (mem::u32(asked as usize), mem::u32(asked as usize + 4)) else {
        return None;
    };
    if let Ok(seen) = PIECES_SEEN.lock() {
        if let Some((_, pieces)) = seen.iter().find(|s| s.0 == (id, filed)) {
            return pieces.clone();
        }
    }
    // The game's composer routines (see playermodel.rs), called through the crash guard with
    // the arguments read for them.
    let (alloc, release, clear, add_look, get, lock, unlock) = (
        at(0x01ad_8d40),
        at(0x01ad_8a70),
        at(0x0277_50b0),
        at(0x0277_5560),
        at(0x0277_2490),
        at(0x0000_4b40),
        at(0x04d9_dab0),
    );
    let the_lock = at(0x0789_5ab8);
    let (mut state, mut reused) = (0u32, 0u8);
    let mut pieces: Option<Pieces> = None;
    // On the game's own thread, at a request to dress a lead; the lock is taken and left as
    // the game's composing routine does, and the state is ours until given back. On a fault
    // inside a call the state is given back and the lock left, so the game goes on.
    {
        let locked = gcall(lock, [the_lock as u64, 0, 0, 0, 0, 0], "the composer lock").is_some();
        if locked
            && gcall(alloc, [&mut state as *mut u32 as u64, &mut reused as *mut u8 as u64, 1, 0, 0, 0], "the composer's allocator").is_some()
            && state != 0
            && state != u32::MAX
        {
            let ok = gcall(clear, [u64::from(state), 0, 0, 0, 0, 0], "the composer's clear").is_some()
                && gcall(add_look, [u64::from(state), asked, 0, 0, 0, 0], "the composer's add-look").is_some();
            let entry = if ok { gcall(get, [u64::from(state), 0, 0, 0, 0, 0], "the composer's entry reader").unwrap_or(0) as usize } else { 0 };
            if entry >= 0x1_0000 {
                if let (Some(count), Some(pairs)) = (mem::u32(entry + 0x4c).filter(|n| *n <= 128), mem::u64(entry + 0x50)) {
                    pieces = (0..count as usize)
                        .map(|i| Some((mem::u32(pairs as usize + i * 8)?, mem::u32(pairs as usize + i * 8 + 4)?)))
                        .collect();
                }
            }
            let _ = gcall(clear, [u64::from(state), 0, 0, 0, 0, 0], "the composer's clear");
            let _ = gcall(release, [u64::from(state), 0, 0, 0, 0, 0], "the composer's release");
        }
        if locked {
            let _ = gcall(unlock, [the_lock as u64, 0, 0, 0, 0, 0], "the composer unlock");
        }
    }
    say(format_args!(
        "pieces of look id {id:#010x} filed {filed:#010x} kind {:#010x}: {}",
        mem::u32(asked as usize + 8).unwrap_or(0),
        match &pieces {
            Some(p) => format!("{} (Lucia's own body among them: {}): {}", p.len(), lucias_body(p), shown(p)),
            None => "could not be read".to_string(),
        }
    ));
    if let Ok(mut seen) = PIECES_SEEN.lock() {
        if seen.len() < 4096 {
            seen.push(((id, filed), pieces.clone()));
        }
    }
    pieces
}
/// The game's composer, as the base skin calls it (addresses read on 2026-12-02 and 03; the
/// test builds 0.5.3 to 0.5.6 made looks with it): a state is given (`alloc`) and given back
/// (`release`), emptied (`clear`), has one piece added (`add`); its entry (`entry_of`: the
/// look's 12 bytes at `+0`, the count of pieces at `+0x4c`, the pairs behind `+0x50`) is
/// recomputed (`recompute`) and made into a look (`make`). All under the game's lock for it.
struct Composer {
    alloc: unsafe extern "C" fn(*mut u32, *mut u8, u8),
    release: unsafe extern "C" fn(u32),
    clear: unsafe extern "C" fn(u32),
    add: unsafe extern "C" fn(*const u32, u32, u8, u8) -> u8,
    entry_of: unsafe extern "C" fn(u32) -> u64,
    recompute: unsafe extern "C" fn(u64),
    make: unsafe extern "C" fn(*mut u8, u64, u8, *const u8, *const u8, *const u8),
    lock: unsafe extern "C" fn(usize),
    unlock: unsafe extern "C" fn(usize),
    the_lock: usize,
}

fn composer() -> Composer {
    // SAFETY: the game's routines named above, each with the signature read for it.
    unsafe {
        Composer {
            alloc: std::mem::transmute(at(0x01ad_8d40)),
            release: std::mem::transmute(at(0x01ad_8a70)),
            clear: std::mem::transmute(at(0x0277_50b0)),
            add: std::mem::transmute(at(0x01d8_e120)),
            entry_of: std::mem::transmute(at(0x0277_2490)),
            recompute: std::mem::transmute(at(0x0277_43b0)),
            make: std::mem::transmute(at(0x007a_0e80)),
            lock: std::mem::transmute(at(0x0000_4b40)),
            unlock: std::mem::transmute(at(0x04d9_dab0)),
            the_lock: at(0x0789_5ab8),
        }
    }
}

#[repr(C, align(16))]
struct Sixteen([u8; 16]);

fn wears_said(lead: &Lead, what: &str, appearance: u64, ped: u64, asker: u64) {
    let n = WEARS_SAID.fetch_add(1, Relaxed);
    if n >= 20_000 {
        return;
    }
    say(format_args!(
        "{} wears: {what} (look id {:#010x} filed {:#010x} kind {:#010x}; ped {ped:#x}; asked from game+{:#x}; time {})",
        lead.name,
        mem::u32(appearance as usize).unwrap_or(0),
        mem::u32(appearance as usize + 4).unwrap_or(0),
        mem::u32(appearance as usize + 8).unwrap_or(0),
        asker.wrapping_sub(BASE.load(Relaxed) as u64),
        n + 1
    ));
}

/// The characters the leads wear are taken, and their looks' files asked for, at the first
/// request to dress or build ANY ped, not only one of a lead's own model. The built-in mod and
/// alpha 4.0 did so (their `wears_ready` ran before the ped was looked at); 0.5.0 to alpha 1.0
/// took a character when the lead's own ped was first built, and the game then put the save's
/// outfit together half a second later from a look not loaded yet: 13, then 20 of Vicki's 35
/// pieces, no body, the wardrobe's things lost (own tests of 2026-12-05: the same save gave 37
/// pieces under the built-in mod and alpha 4.0, 22 under alpha 1.0).
fn ready_early() {
    if settings::restore() {
        return;
    }
    for lead in &LEADS {
        let key = settings::character(lead.index).key;
        // Themselves with a look picked: their own model is readied the same way.
        let key = if key == 0 { if settings::look(lead.index) == 0 { 0 } else { lead.key } } else { key };
        // Only once both models are in the game's map: `take` gives a character up for good
        // when it is not found.
        if key != 0 && lead.other.load(Relaxed) != key && lead.known() && lookup(key).is_some() {
            let _ = lead.wearing();
        }
        lead.skin_again();
    }
}

/// Entry of the routine that dresses a ped that exists: `rcx` the ped, `rdx` the appearance.
unsafe extern "C" fn outfit_entered(regs: *mut Regs) {
    let regs = unsafe { &mut *regs };
    if regs.rcx < 0x1_0000 {
        return;
    }
    ready_early();
    let record = mem::u64(regs.rcx as usize + 0x20);
    let Some(lead) = record.and_then(|r| lead_of_record(r, regs.rcx)) else {
        // "Body: theirs": a ped of the character's own model, which the lead is built from.
        if let Some(lead) = record.and_then(|r| LEADS.iter().find(|l| l.body_theirs() && r != 0 && l.other_record.load(Relaxed) as u64 == r)) {
            if let Some(look) = lead.body_worn(regs.rdx) {
                lead.body_files();
                wears_said(lead, "body: theirs: dressed in the look picked", regs.rdx, regs.rcx, regs.ret);
                regs.rdx = look;
            }
            return;
        }
        // "Swap places": a ped of the character a lead plays as.
        if let Some(lead) = record.and_then(|r| LEADS.iter().find(|l| l.played() && r != 0 && l.other_record.load(Relaxed) as u64 == r)) {
            let ped = regs.rcx;
            swap_in(lead, regs, "dressed", ped);
        }
        return;
    };
    let wearing = lead.wearing();
    let wardrobe_pick = WARDROBE_DRESS
        .lock()
        .ok()
        .and_then(|mut w| w.iter().position(|(p, _)| *p == regs.rcx).map(|i| w.remove(i)))
        .is_some();
    game_view_at_dress(lead, regs.rdx);
    match lead.worn(regs.rdx) {
        Some(look) => {
            if wardrobe_pick && wearing && settings::wardrobe(lead.index) == Wardrobe::Auto {
                wears_said(lead, "dressed in the wardrobe's pick (Auto: let through)", regs.rdx, regs.rcx, regs.ret);
            } else {
                lead.files_this_session(look);
                wears_said(lead, if wearing { "dressed in the other look" } else { "dressed in their own default look" }, regs.rdx, regs.rcx, regs.ret);
                regs.rdx = look;
            }
        }
        None if wearing => wears_said(lead, "dressed in a look left as it is", regs.rdx, regs.rcx, regs.ret),
        None => {}
    }
}

/// RESEARCH (test 3, 2026-12-07; only writes to the log): who in the game asked for a lead to be
/// dressed. The wrapper that holds our call site (`game+0x19e4e60`) is called from 18 places;
/// its own return address stands 0xa8 above the stack pointer it has at the site (three pushes
/// and `sub rsp, 0x90`), and that stack pointer is the address just above `Regs::ret`. Each
/// caller is named with the first request it makes, and again at its 2nd, 6th, 50th and 500th.
///
/// Test 5: two steps further. Seen 2026-12-07: everything the in-game wardrobe did came from
/// `game+0x2778386`, in `0x27782f0` ("dress this ped in what a wardrobe state holds": five
/// pushes and `sub rsp, 0x80`, so its return address stands 0xa8 above its stack pointer).
/// `0x27782f0` is called from 12 places, most of them reached only through pointers; each one's
/// own return address stands `APPLIERS[..].1` above its stack pointer (pushes and `sub rsp`
/// read from the code).
static WATCHED: Mutex<Vec<([u64; 3], u8, u32)>> = Mutex::new(Vec::new());
/// The return addresses into the 12 callers of `0x27782f0`, each with the size of its frame.
const APPLIERS: [(u64, usize); 12] = [
    (0x277_2214, 0x88),
    (0x279_92a8, 0x68),
    (0x27c_5a31, 0x98),
    (0x27c_5bf8, 0x88),
    (0x27c_5f0a, 0x88),
    (0x384_fe08, 0x88),
    (0x385_057a, 0xa8),
    (0x385_088c, 0xa8),
    (0x3c4_3c98, 0x68),
    (0x3eb_92a7, 0xe8),
    (0x4ae_e90b, 0x88),
    (0x5b9_52ed, 0x78),
];

fn watch(lead: &Lead, regs: &Regs) {
    let base = BASE.load(Relaxed) as u64;
    // The wrapper's stack pointer at our site, and its own return address.
    let frame = std::ptr::from_ref(regs) as usize + std::mem::size_of::<Regs>();
    let Some(first) = mem::u64(frame + 0xa8).map(|a| a.wrapping_sub(base)) else {
        return;
    };
    let mut from = [first, 0, 0];
    if first == 0x277_8386 {
        // The stack pointer of 0x27782f0 at its call of the wrapper, then of its caller.
        let second = frame + 0xa8 + 8;
        if let Some(back) = mem::u64(second + 0xa8).map(|a| a.wrapping_sub(base)) {
            from[1] = back;
            if let Some((_, size)) = APPLIERS.iter().find(|(ret, _)| *ret == back) {
                from[2] = mem::u64(second + 0xa8 + 8 + size).map_or(0, |a| a.wrapping_sub(base));
            }
        }
    }
    let kind = mem::u8(regs.rdx as usize + 8).unwrap_or(0) & 0xf;
    let Ok(mut seen) = WATCHED.lock() else {
        return;
    };
    let times = match seen.iter_mut().find(|(f, k, _)| *f == from && *k == kind) {
        Some(entry) => {
            entry.2 = entry.2.saturating_add(1);
            entry.2
        }
        None => {
            if seen.len() >= 256 {
                return;
            }
            seen.push((from, kind, 1));
            1
        }
    };
    if matches!(times, 1 | 2 | 6 | 50 | 500) {
        let name = |a: u64| if a < 0x1000_0000 { format!("game+{a:#x}") } else { "outside the game (the mod itself: an outfit picked in F5)".to_string() };
        let mut who = name(from[0]);
        for further in &from[1..] {
            if *further != 0 {
                who.push_str(" <- ");
                who.push_str(&name(*further));
            }
        }
        say(format_args!(
            "watch: {} is to be dressed, asked by {who}: a look of kind {kind}, id {:#010x} filed {:#010x}, mode {}; time {times} this way",
            lead.name,
            mem::u32(regs.rdx as usize).unwrap_or(0),
            mem::u32(regs.rdx as usize + 4).unwrap_or(0),
            regs.r8 as u8
        ));
    }
}

/// RESEARCH (test 6, 2026-12-07; only writes to the log): the composer's "add a piece"
/// (`rcx` -> {component, variant}, `edx` the state's handle). Seen the same day: the in-game
/// wardrobe is script code, which dresses a ped through the script command `game+0x3e829c0`;
/// two more script commands next to it (`0x3e82810`, `0x3e82870`) add pieces through
/// `0x3eb9560` and `0x3eb94c0`. Every piece a script adds is written down (800 at most, anew
/// each session); the other callers (the game's own outfits for everybody) are only counted.
const ADD_PIECE: usize = 0x01d8_e120;
const ADD_PIECE_PROLOGUE: [u8; 16] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x28];
/// Test 17: the state the game is putting together for a lead whose outfit the mod has just
/// set to the look picked in F5 (`states_merged`): the handle in the low half, the lead's index
/// plus one above it; 0 for none. While a piece is added to that state that the worn look
/// does not hold (the game's own cover for a bare chest, a piece linked to another), the add
/// is given `NEUTRAL` in its place: a piece the look does hold, which changes nothing.
static KEPT_STATE: AtomicU64 = AtomicU64::new(0);
static NEUTRAL: [std::sync::atomic::AtomicU32; 2] = [std::sync::atomic::AtomicU32::new(0), std::sync::atomic::AtomicU32::new(0)];
static KEPT_OUT_SAID: AtomicU64 = AtomicU64::new(0);
/// Lines written this session, and how often each caller added a piece.
static ADDED: Mutex<(u32, Vec<(u64, u32)>)> = Mutex::new((0, Vec::new()));

unsafe extern "C" fn piece_added(regs: *mut Regs) {
    let regs = unsafe { &mut *regs };
    let from = regs.ret.wrapping_sub(BASE.load(Relaxed) as u64);
    let piece = (mem::u32(regs.rcx as usize).unwrap_or(0), mem::u32(regs.rcx as usize + 4).unwrap_or(0));
    // Test 17: a piece for the guarded state that the worn look does not hold is kept out.
    let guarded = KEPT_STATE.load(Relaxed);
    if guarded != 0 && regs.rdx as u32 == guarded as u32 && NEUTRAL[0].load(Relaxed) != 0 {
        let lead = &LEADS[((guarded >> 32) as usize).saturating_sub(1).min(LEADS.len() - 1)];
        let held = lead.wearing_pieces.lock().map(|worn| worn.contains(&piece)).unwrap_or(true);
        if !held {
            if KEPT_OUT_SAID.fetch_add(1, Relaxed) < 60 {
                say(format_args!(
                    "{} wears: the game adds {:08x}:{:08x} by itself to the outfit it is putting together (state {:#x}, from game+{from:#x}); the look picked in F5 does not hold it and the wardrobe is OFF: kept out",
                    lead.name, piece.0, piece.1, regs.rdx as u32
                ));
            }
            regs.rcx = NEUTRAL.as_ptr() as u64;
            return;
        }
    }
    let Ok(mut added) = ADDED.lock() else {
        return;
    };
    let times = match added.1.iter_mut().find(|(f, _)| *f == from) {
        Some(entry) => {
            entry.1 = entry.1.saturating_add(1);
            entry.1
        }
        None => {
            if added.1.len() >= 128 {
                return;
            }
            added.1.push((from, 1));
            1
        }
    };
    let script = (0x03e8_0000..0x03ec_0000).contains(&from);
    if script && added.0 < 800 {
        added.0 += 1;
        drop(added);
        say(format_args!(
            "watch: a script adds the piece {:08x}:{:08x} to state {:#x} (through game+{from:#x}; r8 {}, r9 {}; read from {:#x})",
            piece.0, piece.1, regs.rdx as u32, regs.r8 as u8, regs.r9 as u8, regs.rcx
        ));
    } else if matches!(times, 1 | 100 | 10_000) {
        drop(added);
        let who = if from < 0x1000_0000 { format!("game+{from:#x}") } else { "the mod itself".to_string() };
        say(format_args!(
            "watch: pieces are added by {who}: {times} so far (this one {:08x}:{:08x} to state {:#x})",
            piece.0, piece.1, regs.rdx as u32
        ));
    }
}

/// TEST 12 (2026-12-07 night): the game's "finish a state" (`game+0x2773c10`: `ecx` the state's
/// handle, `rdx` a list of 32-bit ids, `r8` a list of 12-byte records, both with the count at
/// `+4` and the pointer at `+8`). Read from the code the same evening: a script makes a state,
/// adds its few items, FINISHES it (this routine adds the base pieces and composes; after it
/// the state cannot be changed: `CLEAR_STATE` only empties a state whose `+0x7c` is still 0),
/// then dresses the ped from it (`game+0x27782f0`). The 12-byte records are taken to be looks
/// (id, filed, kind): the base the items are laid over.
///
/// Written down, 300 times a session at most: the handle, the ids, the looks, the items the
/// state holds so far, its three marks.
///
/// And the fix tried here: for a lead who plays as a character with the wardrobe OFF, a state
/// whose base is the look that lead wears (the very look picked in F5, or one with the same
/// pieces) has the script's items taken out before it is finished. The game then composes
/// and puts on its own state, which is the look picked in F5: nothing is refused and nothing
/// answered falsely. `Lead::worn` leaves such an outfit alone (same pieces as the worn look).
const FINISH_STATE: usize = 0x0277_3c10;
const FINISH_STATE_PROLOGUE: [u8; 19] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0xA8, 0x00, 0x00, 0x00];
const FROM_STATE: usize = 0x0277_82f0;
const FROM_STATE_PROLOGUE: [u8; 13] = [0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x80, 0x00, 0x00, 0x00];
static FINISHES_SAID: AtomicU64 = AtomicU64::new(0);
static FROM_STATE_SAID: AtomicU64 = AtomicU64::new(0);

/// The items a state holds now: the pairs behind `+0x50` of its entry, `+0x4c` of them.
fn state_items(entry: usize) -> Pieces {
    let (Some(count), Some(pairs)) = (mem::u32(entry + 0x4c).filter(|n| *n <= 255), mem::u64(entry + 0x50)) else {
        return Vec::new();
    };
    (0..count as usize).filter_map(|i| Some((mem::u32(pairs as usize + i * 8)?, mem::u32(pairs as usize + i * 8 + 4)?))).collect()
}

unsafe extern "C" fn state_finished(regs: *mut Regs) {
    let regs = unsafe { &*regs };
    let handle = regs.rcx as u32;
    let c = composer();
    // The game's own getter for a state's entry, under the game's lock for its composer,
    // through the crash guard.
    let entry = if gcall(c.lock as usize, [c.the_lock as u64, 0, 0, 0, 0, 0], "the composer lock").is_some() {
        let entry = gcall(c.entry_of as usize, [u64::from(handle), 0, 0, 0, 0, 0], "the composer's entry reader").unwrap_or(0) as usize;
        let _ = gcall(c.unlock as usize, [c.the_lock as u64, 0, 0, 0, 0, 0], "the composer unlock");
        entry
    } else {
        0
    };
    if entry < 0x1_0000 {
        return;
    }
    let items = state_items(entry);
    let list = |at: u64| (mem::u32(at as usize + 4).unwrap_or(0).min(8) as usize, mem::u64(at as usize + 8).unwrap_or(0) as usize);
    let (ids, ids_at) = list(regs.rdx);
    let (looks, looks_at) = list(regs.r8);
    let said = FINISHES_SAID.fetch_add(1, Relaxed) < 300;
    if said {
        let ids_text: Vec<String> = (0..ids).map(|i| format!("{:#x}", mem::u32(ids_at + i * 4).unwrap_or(0))).collect();
        let looks_text: Vec<String> = (0..looks)
            .map(|i| format!("{:08x}/{:08x}/{:08x}", mem::u32(looks_at + i * 12).unwrap_or(0), mem::u32(looks_at + i * 12 + 4).unwrap_or(0), mem::u32(looks_at + i * 12 + 8).unwrap_or(0)))
            .collect();
        say(format_args!(
            "finish: state {handle:#x} is finished (asked from game+{:#x}; r9 {:#x}): ids [{}], looks [{}], marks {:?}/{:?}/{:?}, {} items so far: {}",
            regs.ret.wrapping_sub(BASE.load(Relaxed) as u64),
            regs.r9 as u32,
            ids_text.join(", "),
            looks_text.join(", "),
            mem::u8(entry + 0x7b),
            mem::u8(entry + 0x7c),
            mem::u8(entry + 0x7d),
            items.len(),
            shown(&items)
        ));
    }
    // Test 18: with look 14 loaded, the reported save's script dresses the lead through this
    // routine as well as through the merge (the ids are states: seen [0x150046, 0x70047]), and
    // Lucia's tank top came in here. The listed states get the same treatment as there.
    let listed: Vec<u32> = (0..ids).filter_map(|i| mem::u32(ids_at + i * 4)).collect();
    fit_states(handle, regs.ret, &listed, "finish");
}

/// TEST 13 (2026-12-07 night). Test 12 showed the fight in the reported save does not go
/// through "finish a state" at all: every 0.4 s a script makes an item state holding ONE piece
/// (Lucia's pendant, c3a087dc:69b66474), has `game+0x27a4e60` put a new state together from
/// a list of states (`rdx`: the count at `+4`, the handles behind `+8`), and dresses Lucia
/// from the new one. Read from the code: `0x27a50f0` empties the new state and copies every
/// listed state's pieces into it, the first one as it is (the base: what the ped has on), the
/// others as items laid over it.
///
/// Here, before the game does so: if the base state holds exactly the pieces of the look a
/// lead wears as a character with the wardrobe OFF, the other listed states are emptied
/// (`CLEAR_STATE`, which the game allows on a state not yet composed). The new state then
/// comes out as the look picked in F5, and the game puts on its own state. Written down, 300
/// times a session at most.
const MERGE_STATES: usize = 0x027a_4e60;
static MERGES_SAID: AtomicU64 = AtomicU64::new(0);

unsafe extern "C" fn states_merged(regs: *mut Regs) {
    let regs = unsafe { &*regs };
    let count = mem::u32(regs.rdx as usize + 4).unwrap_or(0).min(8) as usize;
    let at = mem::u64(regs.rdx as usize + 8).unwrap_or(0) as usize;
    let ids: Vec<u32> = (0..count).filter_map(|i| mem::u32(at + i * 4)).collect();
    fit_states(regs.rcx as u32, regs.ret, &ids, "merge");
}

/// TEST 20 (2026-12-08): the root of the fight, as the watch of test 19 showed it on the
/// reported save. A script keeps a lead's outfit in order by asking the game what the PED wears
/// (`0x1ad8e10`, "fill a state from a ped": the body's pieces, the clothes, or both), adding
/// what it wants on top (there: Lucia's pendant), dressing the lead, and asking again. The mod
/// draws the character's look in place of what the game put on, so the answer never held the
/// pendant and the script went round without end, 2.5 times a second.
///
/// The fix tried here: the game is told what it put on. For a lead who wears a character with
/// the wardrobe OFF, the outfit the game last dressed them in is kept (`GAME_VIEW`: the body's
/// pieces and the clothes), and when the game fills a state from that lead's ped, the state is
/// given that outfit in place of the drawn one. The game's own states are no longer touched.
const TEST_20: bool = false;
/// Per lead: what the game last dressed them in, as (the body's pieces, the clothes).
static GAME_VIEW: Mutex<[Option<(Pieces, Pieces)>; 2]> = Mutex::new([None, None]);
/// The base (body) pieces a state was put together from, by the new state's handle.
static COMPOSED_FROM: Mutex<Vec<(u32, Pieces)>> = Mutex::new(Vec::new());
/// The base state a new state was put together from, by the new state's handle: when the game
/// dresses a lead from it, the lead's wardrobe base is known (`Lead::base_id`).
static BASE_OF: Mutex<Vec<(u32, u32)>> = Mutex::new(Vec::new());
/// The pieces the game has put together since the last character change: a base that differs
/// from the ped's body only by such pieces is a barber's hair edit, not a stale body left by a
/// swap (seen 2026-12-25: rewriting it gave the old hair back and locked every salon pick).
static COMPOSED_SEEN: Mutex<Vec<(u32, u32)>> = Mutex::new(Vec::new());
/// Whether a lead has changed character LIVE this session (set in `tick`, cleared at a session
/// start). A stale base of another character only exists after such a swap; right after a load
/// the base comes from the save and IS the current character's body, so its salon hair edit need
/// not be in COMPOSED_SEEN (which a load clears) to be kept (seen 2026-12-27: a loaded save's
/// Lucia hair, 1 foreign of 35, was rewritten back to the default hair because the whitelist had
/// just been cleared and the saved hair had not been composed again yet).
static SWAPPED_THIS_SESSION: AtomicBool = AtomicBool::new(false);
/// Per lead: the body's pieces of the state the game is about to dress them from.
static PENDING_BODY: Mutex<[Option<Pieces>; 2]> = Mutex::new([None, None]);
/// A fill of a state from a ped that has begun: (OS thread, ped, state, mode).
static FILLS: Mutex<Vec<(u32, u64, u32, u8)>> = Mutex::new(Vec::new());
static VIEW_SAID: AtomicU64 = AtomicU64::new(0);
/// The barber's hair decisions, logged on their own budget so a salon visit still shows after
/// the merge log's 300 have been spent (Jason's salon spent them before Lucia's, 2026-12-27).
static HAIR_SAID: AtomicU64 = AtomicU64::new(0);
/// The fill routine's way out: its pops before the `ret` (the result is in `al` by then).
/// Kept as alpha 2.1 has them: the hook on the way out is not placed (`TEST_20` is off).
#[allow(dead_code)]
const FILL_EXIT: usize = 0x01ad_9133;
#[allow(dead_code)]
const FILL_EXIT_BYTES: [u8; 6] = [0x5B, 0x5D, 0x5F, 0x5E, 0x41, 0x5C];

/// The pieces of the state `handle` as it stands (none when it names no state).
fn items_of_state(handle: u32) -> Pieces {
    let c = composer();
    // The game's own getter for a state's entry, under the game's lock for its composer,
    // through the crash guard.
    let entry = if gcall(c.lock as usize, [c.the_lock as u64, 0, 0, 0, 0, 0], "the composer lock").is_some() {
        let entry = gcall(c.entry_of as usize, [u64::from(handle), 0, 0, 0, 0, 0], "the composer's entry reader").unwrap_or(0) as usize;
        let _ = gcall(c.unlock as usize, [c.the_lock as u64, 0, 0, 0, 0, 0], "the composer unlock");
        entry
    } else {
        0
    };
    if entry < 0x1_0000 { Vec::new() } else { state_items(entry) }
}

/// The game is about to dress `lead` from the state `handle`: which of its pieces are the
/// body's is kept for the dress that follows.
fn game_view_pending(lead: &Lead, handle: u32) {
    let base = COMPOSED_FROM.lock().ok().and_then(|mut from| from.iter().position(|f| f.0 == handle).map(|i| from.remove(i).1));
    if let Ok(mut pending) = PENDING_BODY.lock() {
        pending[lead.index] = base;
    }
}

/// The game dresses `lead` in the look at `appearance`: that is the game's view of what they
/// wear from now on. A look that was not put together from pieces, or of which it is not known
/// which pieces are the body's, leaves no view (the game is then told what is drawn, as before).
fn game_view_at_dress(lead: &Lead, appearance: u64) {
    // The mod's own dressing of the lead (a look picked in the menu) is not the game's doing.
    if IN_TICK.load(Relaxed) || appearance == lead.look.load(Relaxed) as u64 {
        return;
    }
    let composed = mem::u8(appearance as usize + 8).is_some_and(|k| k & 0xf == 3);
    let pieces = if composed { look_pieces(appearance) } else { None };
    let pending = PENDING_BODY.lock().ok().and_then(|mut p| p[lead.index].take());
    let Ok(mut view) = GAME_VIEW.lock() else { return };
    let body = pending.or_else(|| view[lead.index].as_ref().map(|v| v.0.clone()));
    view[lead.index] = match (pieces, body) {
        (Some(pieces), Some(body)) => {
            let flagged: Pieces = pieces.iter().filter(|p| body.contains(p)).copied().collect();
            let clothes: Pieces = pieces.iter().filter(|p| !body.contains(p)).copied().collect();
            if VIEW_SAID.fetch_add(1, Relaxed) < 60 {
                say(format_args!("{}: what the game has put on them is kept: {} body pieces, clothes: {}", lead.name, flagged.len(), shown(&clothes)));
            }
            Some((flagged, clothes))
        }
        _ => None,
    };
}

/// From the watch's hook at the entry of "fill a state from a ped": kept for the way out.
/// Called by `watch::routine_entered`; the watch's hooks are not placed in this build (as in
/// alpha 2.1), so the call chain stands unused.
#[allow(dead_code)]
pub fn fill_entered(ped: u64, state: u32, mode: u8) {
    // SAFETY: no arguments.
    let me = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
    if let Ok(mut fills) = FILLS.lock() {
        fills.retain(|f| f.0 != me);
        if fills.len() < 32 {
            fills.push((me, ped, state, mode));
        }
    }
}

/// At the way out of "fill a state from a ped": for a lead who wears a character with the
/// wardrobe OFF, the state is given what the game last put on the lead, in place of what the
/// mod draws (mode 0: the body's pieces, 1: the clothes, 2: both). Kept as alpha 2.1 has it:
/// the hook at `FILL_EXIT` is not placed (`TEST_20` is off).
#[allow(dead_code)]
unsafe extern "C" fn fill_left(regs: *mut Regs) {
    let regs = unsafe { &*regs };
    // SAFETY: no arguments.
    let me = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
    let Some((_, ped, state, mode)) = FILLS.lock().ok().and_then(|mut fills| fills.iter().position(|f| f.0 == me).map(|i| fills.swap_remove(i))) else {
        return;
    };
    if !TEST_20 || regs.rax & 0xff == 0 || ped < 0x1_0000 || settings::restore() {
        return;
    }
    let Some(lead) = mem::u64(ped as usize + 0x20).and_then(|r| lead_of_record(r, ped)) else { return };
    if !lead.known() || !lead.wearing() || settings::wardrobe(lead.index) != Wardrobe::Off {
        return;
    }
    let Some((body, clothes)) = GAME_VIEW.lock().ok().and_then(|v| v[lead.index].clone()) else { return };
    let want: Pieces = match mode {
        0 => body,
        1 => clothes,
        _ => body.into_iter().chain(clothes).collect(),
    };
    let drawn = items_of_state(state);
    if drawn.len() == want.len() && drawn.iter().all(|p| want.contains(p)) {
        return;
    }
    let c = composer();
    // The game's own routines to empty a state and to add a piece to it, through the crash
    // guard; the state is one the game has just emptied and filled itself, so it is open for
    // both.
    {
        let _ = gcall(c.clear as usize, [u64::from(state), 0, 0, 0, 0, 0], "the composer's clear");
        for piece in &want {
            let pair = [piece.0, piece.1];
            let _ = gcall(c.add as usize, [pair.as_ptr() as u64, u64::from(state), 0, 0, 0, 0], "the composer's add");
        }
    }
    let n = VIEW_SAID.fetch_add(1, Relaxed);
    if n < 60 || n % 1000 == 0 {
        let now = items_of_state(state);
        say(format_args!(
            "{}: the game asks what they wear (mode {mode}, state {state:#x}): told what the game put on them, {} pieces, in place of the {} drawn; not drawn: [{}]; drawn and not told: [{}]",
            lead.name,
            now.len(),
            drawn.len(),
            shown(&now.iter().filter(|p| !drawn.contains(p)).copied().collect::<Pieces>()),
            shown(&drawn.iter().filter(|p| !now.contains(p)).copied().collect::<Pieces>())
        ));
    }
}

/// The states the game is about to put the state `new` together from (`ids`: the first is the
/// base, the others are laid over it), made to give the look a lead wears with the wardrobe
/// OFF; see `states_merged`. `what` names the routine in the log, `ret` its caller.
fn fit_states(new: u32, ret: u64, ids: &[u32], what: &str) {
    if ids.is_empty() {
        return;
    }
    let c = composer();
    let items_of = |id: u32| -> Pieces {
        // The game's own getter for a state's entry, under the game's lock for its composer,
        // through the crash guard.
        let entry = if gcall(c.lock as usize, [c.the_lock as u64, 0, 0, 0, 0, 0], "the composer lock").is_some() {
            let entry = gcall(c.entry_of as usize, [u64::from(id), 0, 0, 0, 0, 0], "the composer's entry reader").unwrap_or(0) as usize;
            let _ = gcall(c.unlock as usize, [c.the_lock as u64, 0, 0, 0, 0, 0], "the composer unlock");
            entry
        } else {
            0
        };
        if entry < 0x1_0000 { Vec::new() } else { state_items(entry) }
    };
    let base = items_of(ids[0]);
    let said = MERGES_SAID.fetch_add(1, Relaxed) < 300;
    if said {
        let others: Vec<String> = ids[1..].iter().map(|id| format!("{id:#x} [{}]", shown(&items_of(*id)))).collect();
        say(format_args!(
            "{what}: state {new:#x} is put together (asked from game+{:#x}) from the base {:#x} ({} pieces) and {} more: {}",
            ret.wrapping_sub(BASE.load(Relaxed) as u64),
            ids[0],
            base.len(),
            ids.len() - 1,
            others.join(", ")
        ));
    }
    if settings::restore() || base.is_empty() {
        return;
    }
    // TEST 20: which pieces of the state being put together are the body's (the base's).
    if let Ok(mut from) = COMPOSED_FROM.lock() {
        from.retain(|f| f.0 != new);
        if from.len() >= 16 {
            from.remove(0);
        }
        from.push((new, base.clone()));
    }
    if TEST_20 {
        // The states are left as the game has them (tests 12 to 18 rewrote them here).
        return;
    }
    if let Ok(mut m) = BASE_OF.lock() {
        m.retain(|f| f.0 != new);
        m.push((new, ids[0]));
        if m.len() > 64 {
            m.remove(0);
        }
    }
    // The wardrobe ON: the game's base is the whole body the ped renders, cached per lead and
    // never refreshed when the mod swaps characters. After a swap it still holds the previous
    // character's body, whose files may even be unloaded: the composed outfit then shows that
    // head, or nothing at all under the clothes, or the guard calls it bodiless and replaces
    // every wardrobe outfit (seen 2026-12-13: Mandy's body under Vicki's and Kat's clothes; a
    // Vicki-era base left the ped invisible as Mandy). Give the base the body the ped renders
    // now (read from the ped itself; the character's default look as fallback), so the
    // character's own body renders under the wardrobe's clothes; the overlays are kept.
    for lead in &LEADS {
        if !lead.known() || !lead.wearing() || settings::wardrobe(lead.index) == Wardrobe::Off || lead.body_theirs() {
            continue;
        }
        let Some(want) = lead.ped_body().or_else(|| lead.default_body()) else { continue };
        let held = base.iter().filter(|p| want.contains(p)).count();
        let outsiders: Pieces = base.iter().filter(|p| !want.contains(p)).copied().collect();
        // The base holds the whole current body: remember it for the next swap. Two characters
        // of the same sex share most of it, so a fraction alone would pass the previous
        // character's base (seen 2026-12-13: A's body under B's wardrobe clothes).
        if held == want.len() && outsiders.len() * 3 <= base.len() {
            lead.base_id.store(ids[0] as usize, Relaxed);
            continue;
        }
        // The game keeps the lead's OWN body in their wardrobe base (Lucia's 0x10025) even while
        // they wear a character, so the base differs from the ped's rendered body by the whole
        // body swap (seen 2026-12-27: Lucia as Mandy, 7 pieces, every salon pick rewritten back
        // to the old hair). When the base is the lead's own body with a small hair edit, give it
        // the character's body WITH that hair: the wardrobe shows the salon pick, and Lucia's
        // Auto (which refuses an outfit of her own body) lets it through.
        let own = look_pieces(lead.own_look.load(Relaxed) as u64).unwrap_or_default();
        if !own.is_empty() {
            let gone: Pieces = own.iter().filter(|p| !base.contains(p)).copied().collect();
            let added: Pieces = base.iter().filter(|p| !own.contains(p)).copied().collect();
            // Only the ADDED hair must be recent (the salon pick composed since the last
            // character change); the removed old hair is the lead's own and need not be — it is
            // often their default hair, composed before the swap, so requiring it recent never
            // fired.
            let own_hair = (!gone.is_empty() || !added.is_empty())
                && gone.len() <= 3
                && added.len() <= 3
                && COMPOSED_SEEN
                    .lock()
                    .map(|s| added.iter().all(|p| s.contains(p)))
                    .unwrap_or(false);
            if own_hair {
                // Replace in the character's body every piece of a hair component the edit added
                // (the old hair variant) by the new one: exactly one hair, character body.
                let comps: Vec<u32> = added.iter().map(|p| p.0).collect();
                let fixed: Pieces = want.iter().filter(|p| !comps.contains(&p.0)).copied().chain(added.iter().copied()).collect();
                let _ = gcall(c.clear as usize, [u64::from(ids[0]), 0, 0, 0, 0, 0], "the composer's clear");
                for piece in &fixed {
                    let pair = [piece.0, piece.1];
                    let _ = gcall(c.add as usize, [pair.as_ptr() as u64, u64::from(ids[0]), 0, 0, 0, 0], "the composer's add");
                }
                lead.base_id.store(ids[0] as usize, Relaxed);
                let n = HAIR_SAID.fetch_add(1, Relaxed);
                if n < 120 || n % 500 == 0 {
                    say(format_args!(
                        "{}: the base {:#x} is their own body ({} pieces) with a hair edit ({} removed, {} added, the new hair composed since the last character change): given the character's body with the new hair, {} pieces (the barber's hair)",
                        lead.name,
                        ids[0],
                        own.len(),
                        gone.len(),
                        added.len(),
                        fixed.len()
                    ));
                }
                continue;
            }
        }
        // Right after a load (no live character swap yet this session) the base comes from the
        // save and IS the current character's body, so a salon hair edit saved with it need not
        // be in COMPOSED_SEEN, which the load just cleared (seen 2026-12-27: a loaded Lucia hair,
        // 1 foreign of 35, was rewritten back to the default hair because the saved hair had not
        // been composed again yet). Keep a base that holds almost the whole current body with
        // only a few foreign pieces. After a live swap this is disabled and the recency guard
        // below catches a stale same-sex base instead.
        if !SWAPPED_THIS_SESSION.load(Relaxed)
            && held + 3 >= want.len()
            && outsiders.len() <= 12
        {
            lead.base_id.store(ids[0] as usize, Relaxed);
            if !outsiders.is_empty() {
                let n = HAIR_SAID.fetch_add(1, Relaxed);
                if n < 120 || n % 500 == 0 {
                    say(format_args!(
                        "{}: the base {:#x} holds the current body with {} foreign pieces on a fresh load (no swap yet): left as the game has it (the saved barber's hair)",
                        lead.name,
                        ids[0],
                        outsiders.len()
                    ));
                }
            }
            continue;
        }
        // The base legitimately LACKS body pieces that the overlays, the salon cape or the script
        // supply, so counting missing pieces is brittle (seen 2026-12-27: Jason as Raul, the base
        // holds the 18-piece core while an overlay carries 8 more of the ped's 26; on a shared
        // date the salon chair ped wears a 32-piece cape look, and the missing cape/overlay pieces
        // rewrote every salon pick back to the old hair). What marks a STALE base is FOREIGN
        // pieces of another character, not missing ones: the barber writes the new look into the
        // base while the ped still renders the old one, adding foreign pieces all composed since
        // the last character change. A hair edit adds only a few; a BEARD style/colour edit changes
        // several pieces at once (seen up to 9 foreign of a 23-piece base), so the cap must allow
        // multi-piece salon edits. Keep such a base as the game has it, as long as it still holds
        // at least half of the ped's current body (guards against a degenerate or wrong body).
        let recent = outsiders.len() <= 12
            && COMPOSED_SEEN
                .lock()
                .map(|s| outsiders.iter().all(|p| s.contains(p)))
                .unwrap_or(false);
        if recent && held * 2 >= want.len() {
            lead.base_id.store(ids[0] as usize, Relaxed);
            if !outsiders.is_empty() {
                let n = HAIR_SAID.fetch_add(1, Relaxed);
                if n < 120 || n % 500 == 0 {
                    say(format_args!(
                        "{}: the base {:#x} holds the current body with {} foreign pieces, all composed since the last character change (the barber's hair/beard): left as the game has it",
                        lead.name,
                        ids[0],
                        outsiders.len()
                    ));
                }
            }
            continue;
        }
        // Only a base known to be this lead's: the other lead's base (Lucia's 0x10025 while
        // Jason wears someone) must never be rewritten, or the story's outfit on that lead
        // fights the rewrite (seen 2026-12-13: flicker after a checkpoint restart).
        if lead.base_id.load(Relaxed) != ids[0] as usize {
            continue;
        }
        if LEADS.iter().any(|l| l.index != lead.index && l.base_id.load(Relaxed) == ids[0] as usize) {
            continue;
        }
        // The ped's rendered body (ped_body) counts head accessories the current outfit supplies
        // as "body" too, so writing it whole bakes a hat into the permanent base where the
        // wardrobe's clothes overlay can never remove it (seen 2026-12-27: Lucia's base given
        // f7b47268:0ca9532a, a hat that survived every underwear pick). Keep only pieces of a
        // component the character's default body composes: the body and the salon hair (both
        // body-component pieces) stay, outfit hats go. When the default body cannot be read, or
        // the filter would gut the body, fall back to the whole rendered body.
        let target: Pieces = match lead.default_body() {
            Some(d) if !d.is_empty() => {
                let comps: Vec<u32> = d.iter().map(|p| p.0).collect();
                let kept: Pieces = want.iter().filter(|p| comps.contains(&p.0)).copied().collect();
                if kept.len() * 2 >= want.len() { kept } else { want.clone() }
            }
            _ => want.clone(),
        };
        let dropped = want.len() - target.len();
        let _ = gcall(c.clear as usize, [u64::from(ids[0]), 0, 0, 0, 0, 0], "the composer's clear");
        for piece in &target {
            let pair = [piece.0, piece.1];
            let _ = gcall(c.add as usize, [pair.as_ptr() as u64, u64::from(ids[0]), 0, 0, 0, 0], "the composer's add");
        }
        let now = items_of(ids[0]);
        if said {
            say(format_args!(
                "{}: the wardrobe is ON but the base {:#x} held another body ({} of its {} pieces are the ped's body, {} foreign): given the ped's {} body pieces ({} outfit accessories dropped), {} now; the overlays are kept",
                lead.name,
                ids[0],
                held,
                base.len(),
                outsiders.len(),
                target.len(),
                dropped,
                now.len()
            ));
        }
        break;
    }
    // Remembered only after the decision above: the base's own pieces must not vouch for
    // themselves as a hair edit at the very merge that carries them.
    if let Ok(mut seen) = COMPOSED_SEEN.lock() {
        for piece in &base {
            if seen.len() >= 4096 {
                break;
            }
            if !seen.contains(piece) {
                seen.push(*piece);
            }
        }
    }
    // Where the worn look's pieces go that the base lacks: the first state laid over it, or
    // the base itself when it is the only one.
    let over = *ids.get(1).unwrap_or(&ids[0]);
    // Test 14: test 13 never acted. The base in the reported save is one fixed state of 28
    // pieces (the body: all of them pieces of the worn look), and the other state holds the
    // clothes she has on plus what the script added (Lucia's pendant where Vicki's was). So:
    // when every piece of the base is a piece of the look a lead wears with the wardrobe OFF,
    // the other states are emptied and the first of them is given the worn look's remaining
    // pieces. Base and items together are then the look picked in F5, piece for piece.
    for lead in &LEADS {
        if !lead.known() || !lead.wearing() || (settings::wardrobe(lead.index) != Wardrobe::Off && !lead.body_theirs()) {
            continue;
        }
        let worn: Pieces = lead.wearing_pieces.lock().map(|p| p.clone()).unwrap_or_default();
        // Test 15: test 14 held for the look the save was loaded in and no other: the base is
        // the body AND hair of that look (after look 1 was picked it still held look 0's bun
        // 49ac91c5 and 4ddc4266, which look 1 has not), so it was no longer part of the worn
        // look. Now: a base of which two thirds or more are pieces of the worn look is this
        // lead's. If it is not part of the worn look, the base state itself is emptied and
        // given the whole worn look (the game lets a state that is not composed be changed);
        // the other states are emptied; the first of them gets what the base then still lacks.
        let held = base.iter().filter(|p| worn.contains(p)).count();
        if worn.is_empty() || held * 3 < base.len() * 2 {
            continue;
        }
        let before: Vec<usize> = ids[1..].iter().map(|id| items_of(*id).len()).collect();
        let stale = held != base.len();
        // Test 17: from here until the next such state, pieces the game adds to the new state
        // by itself are kept to those of the worn look (`piece_added`).
        NEUTRAL[0].store(worn[0].0, Relaxed);
        NEUTRAL[1].store(worn[0].1, Relaxed);
        KEPT_STATE.store(u64::from(new) | ((lead.index as u64 + 1) << 32), Relaxed);
        // The game's own routines to empty a state and to add a piece to it, as the
        // base skin uses them, through the crash guard; each takes the composer's lock itself.
        // A state already composed is left as it is by both (seen in the counts written below).
        let base_now = {
            if stale {
                let _ = gcall(c.clear as usize, [u64::from(ids[0]), 0, 0, 0, 0, 0], "the composer's clear");
                for piece in &worn {
                    let pair = [piece.0, piece.1];
                    let _ = gcall(c.add as usize, [pair.as_ptr() as u64, u64::from(ids[0]), 0, 0, 0, 0], "the composer's add");
                }
            }
            for id in &ids[1..] {
                let _ = gcall(c.clear as usize, [u64::from(*id), 0, 0, 0, 0, 0], "the composer's clear");
            }
            let base_now = items_of(ids[0]);
            for piece in worn.iter().filter(|p| !base_now.contains(p)) {
                let pair = [piece.0, piece.1];
                let _ = gcall(c.add as usize, [pair.as_ptr() as u64, u64::from(over), 0, 0, 0, 0], "the composer's add");
            }
            base_now
        };
        if said {
            let after = items_of(over);
            let odd: Pieces = base_now.iter().filter(|p| !worn.contains(p)).copied().collect();
            say(format_args!(
                "{} wears: the wardrobe is OFF and this is their body ({held} of the base's {} pieces are the worn look's){}: the base {:#x} now holds {} pieces ({} of them not the worn look's: {}); state {:#x} held {:?} items and now holds {}: {}",
                lead.name,
                base.len(),
                if stale { "; the base was of another look and is given the worn one" } else { "" },
                ids[0],
                base_now.len(),
                odd.len(),
                shown(&odd),
                over,
                before,
                after.len(),
                shown(&after)
            ));
        }
        break;
    }
}

/// The wardrobe's dress-from-state applier (`game+0x3eb92a7`, the script "dress a ped from a
/// state" command). A dress requested through it is the player's wardrobe pick, composed on the
/// ped's own body. With Body: Own that body is Lucia's, so Auto's `hers` rule would take every
/// pick for an outfit made for Lucia herself and snap it back to the look picked in F5 (the user,
/// 2026-12-18: the wardrobe could not change Andrea's clothes, always the same red jumpsuit).
/// Such a dress is let through in Auto; mission outfits come through other appliers and are still
/// guarded.
const WARDROBE_APPLIER: u64 = 0x03eb_92a7;
/// A wardrobe dress just requested: the ped and when. `state_put_on` (the dress-from-state hook)
/// fires before `outfit_entered` (the dress hook) in the same call chain, so the flag is set there
/// and consumed here for the same ped.
static WARDROBE_DRESS: Mutex<Vec<(u64, std::time::Instant)>> = Mutex::new(Vec::new());

/// TEST 12: the game dresses a ped from a state (`rcx` the ped, `edx` the state's handle): which
/// state goes onto which lead, written down (200 times a session at most).
unsafe extern "C" fn state_put_on(regs: *mut Regs) {
    let regs = unsafe { &*regs };
    if regs.rcx < 0x1_0000 {
        return;
    }
    let Some(lead) = mem::u64(regs.rcx as usize + 0x20).and_then(|r| lead_of_record(r, regs.rcx)) else {
        return;
    };
    if regs.ret.wrapping_sub(BASE.load(Relaxed) as u64) == WARDROBE_APPLIER {
        if let Ok(mut w) = WARDROBE_DRESS.lock() {
            let now = std::time::Instant::now();
            w.retain(|(_, t)| now.duration_since(*t) < std::time::Duration::from_secs(2));
            if w.len() < 32 {
                w.push((regs.rcx, now));
            }
        }
    }
    game_view_pending(lead, regs.rdx as u32);
    if let Ok(mut m) = BASE_OF.lock() {
        if let Some(i) = m.iter().position(|f| f.0 == regs.rdx as u32) {
            lead.base_id.store(m.remove(i).1 as usize, Relaxed);
        }
    }
    if FROM_STATE_SAID.load(Relaxed) >= 200 {
        return;
    }
    FROM_STATE_SAID.fetch_add(1, Relaxed);
    say(format_args!(
        "finish: state {:#x} is put on {}'s ped {:#x} (asked from game+{:#x})",
        regs.rdx as u32,
        lead.name,
        regs.rcx,
        regs.ret.wrapping_sub(BASE.load(Relaxed) as u64)
    ));
}

/// Before the dress call in the game's wrapper: a repeat of the last replaced request for the
/// same ped within a second is answered "done" (`rax` = 1) and left out.
unsafe extern "C" fn dress_called(regs: *mut Regs) {
    let regs = unsafe { &mut *regs };
    regs.rax = 0;
    if regs.rcx < 0x1_0000 {
        return;
    }
    let Some(lead) = mem::u64(regs.rcx as usize + 0x20).and_then(|r| lead_of_record(r, regs.rcx)) else {
        return;
    };
    watch(lead, regs);
    if lead.worn(regs.rdx).is_none() {
        return;
    }
    let mut look = [0u8; 12];
    if !mem::bytes(regs.rdx as usize, &mut look) {
        return;
    }
    let asked = (regs.rcx, look, regs.r8 as u8, regs.r9 as u32);
    let now = std::time::Instant::now();
    let Ok(mut last) = WEARS_LAST.lock() else {
        return;
    };
    // Never an outfit the game put together itself (kind 3: the wardrobe's, a shop's, a
    // save's). The filter was made for a look of kind 1 asked for 14 times a second without
    // end (after a grenade, 2026-12-02). Answered "done" without the call, the game waits for
    // an outfit that never comes: on 2026-12-05 one such answer in the wardrobe (as Mandy,
    // 22:36:22) was followed by a load that never finished, and the same answer given on
    // purpose in 0.5.6 left the quick menu dead.
    let composed = look[8] & 0xf == 3;
    // Test 2 (2026-12-07): the one case in which an outfit of kind 3 is answered "done" after
    // all. The game has asked for this very outfit `INSIST_TIMES` times in a row and was given
    // the look picked in F5 each time (`Lead::insisted`): the lead wears that look already, and
    // dressing them in it once more is only the flicker. The game goes on asking; nothing is
    // dressed. Six in a row is twice the most our own games have asked (3), so the wardrobe's
    // and the menus' requests, where a "done" without the call did harm, stay as they are.
    //
    // WITHDRAWN the same evening (`INSIST_DONE` false). It held the look and ended the asking,
    // here and in the reporter's game; but with it he could load no save but the autosave, on
    // two builds of the runtime: a loading screen without end. The load waits for the outfit it
    // asked for, as on 2026-12-05. The count and the log line stay; the request is dressed.
    if composed {
        let times = lead.insisted(regs.rdx);
        if times >= INSIST_TIMES && !INSIST_DONE {
            if times == INSIST_TIMES {
                say(format_args!(
                    "{} wears: the game asked {times} times in a row for an outfit of its own (filed {:#010x}) and was given the outfit picked in F5 each time (only noted: it is dressed again each time); {}",
                    lead.name,
                    u32::from_le_bytes([look[4], look[5], look[6], look[7]]),
                    lead.against_worn(regs.rdx)
                ));
            }
        } else if times >= INSIST_TIMES {
            regs.rax = 1;
            if times == INSIST_TIMES {
                say(format_args!(
                    "{} wears: the game asked {times} times in a row for an outfit of its own (filed {:#010x}) and was given the outfit picked in F5 each time: from now on this request is answered \"done\" and nobody is dressed again; {}",
                    lead.name,
                    u32::from_le_bytes([look[4], look[5], look[6], look[7]]),
                    lead.against_worn(regs.rdx)
                ));
            } else if times % 200 == 0 {
                say(format_args!("{} wears: the game still asks for that outfit (filed {:#010x}): {times} times in a row so far, answered \"done\"", lead.name, u32::from_le_bytes([look[4], look[5], look[6], look[7]])));
            }
            return;
        }
    }
    if let Some((before, when)) = last.as_ref() {
        if !composed && *before == asked && now.duration_since(*when) < WEARS_RUN {
            regs.rax = 1;
            let n = WEARS_SKIPPED.fetch_add(1, Relaxed) + 1;
            if n == 1 || n % 1000 == 0 {
                say(format_args!("{} wears: a repeat of the last request for the same ped was left out ({n} so far)", lead.name));
            }
        }
    }
    *last = Some((asked, now));
}

/// TEST 22 (2026-12-08), "body: theirs" with the lead's own identity and a choice of moves.
/// A lead built from a character's own model had no voice or subtitles, no punches or kicks
/// and an odd health bar (the user, 2026-12-07). A lead tried here, from notes the user was
/// given by someone building on this mod (not yet seen in a run of ours): the game reads two
/// words of a model's record only while it builds a ped of it, `+0x174` (who this is: the hash
/// of `player_lucia` / `player_jason` for a lead; it is also the key the game files a lead's
/// outfits under) and `+0x25c` (the brawling style). So, just before the game builds the lead
/// from the character's model, the lead's own identity and the moves chosen (the lead's own,
/// the other lead's, or the character's) are written into the character's record, and the
/// character's own two words are put back a few seconds later (`body_give_back`, from the
/// mod's own thread), so the game's own peds of that character stay as they were.
const RECORD_IDENTITY: usize = 0x174;
const RECORD_BRAWL: usize = 0x25c;
/// The identity each lead's own record must hold: checked before anything is written.
const LEAD_IDENTITY: [u32; 2] = [0xd058_819f, 0x072b_3ff4];
/// Test 24: was 3 s. The user saw (2026-12-09) the lead switched TO after a load come up with a red
/// health bar and no voice, while the lead played at the load was right: the game reads the record
/// again when a lead becomes the player, long after 3 s. So the words stay lent while the lead is
/// built from that model; they go back when the lead is built otherwise (`build_entered`).
const LENT_FOR: std::time::Duration = std::time::Duration::from_secs(60 * 60 * 24 * 365);

/// A character's record with a lead's words in it: the record, the character's own two words
/// (to be put back), and when they were replaced.
struct Lent {
    record: usize,
    identity: u32,
    brawl: u32,
    /// Test 25: the further words lent (`lend_extra` in the ini): each offset with the
    /// character's own word, to be put back.
    extra: Vec<(usize, u32)>,
    when: std::time::Instant,
}

/// Puts back everything `l` lent.
fn give_back_words(l: &Lent) -> bool {
    let mut done = mem::write_u32(l.record + RECORD_IDENTITY, l.identity) && mem::write_u32(l.record + RECORD_BRAWL, l.brawl);
    for (off, v) in &l.extra {
        done &= mem::write_u32(l.record + off, *v);
    }
    done
}

/// Per lead: what that lead has lent to a character's record and not yet taken back.
static LENT: Mutex<[Option<Lent>; 2]> = Mutex::new([None, None]);

/// The lead is about to be built from the character's own model: see above.
fn body_lend(lead: &Lead) {
    let (own, other) = (lead.record.load(Relaxed), lead.other_record.load(Relaxed));
    if own < 0x1_0000 || other < 0x1_0000 || own == other {
        return;
    }
    let Ok(mut lent) = LENT.lock() else { return };
    // What this lead lent before goes back first (a load right after a load).
    if let Some(l) = lent[lead.index].take() {
        give_back_words(&l);
    }
    let (Some(own_identity), Some(own_brawl)) = (mem::u32(own + RECORD_IDENTITY), mem::u32(own + RECORD_BRAWL)) else { return };
    // The character's own words: as the other lead kept them, if that lead has lent to the same
    // record and not taken back yet; else as they stand.
    let kept = lent[1 - lead.index].as_ref().filter(|l| l.record == other).map(|l| (l.identity, l.brawl));
    let Some((their_identity, their_brawl)) = kept.or_else(|| Some((mem::u32(other + RECORD_IDENTITY)?, mem::u32(other + RECORD_BRAWL)?))) else { return };
    if own_identity != LEAD_IDENTITY[lead.index] {
        say(format_args!(
            "{}: body: theirs: nothing lent: the lead's record holds {own_identity:08x} at +0x174, not {:08x} (another game build?)",
            lead.name,
            LEAD_IDENTITY[lead.index]
        ));
        return;
    }
    let (brawl, whose) = match settings::moves(lead.index) {
        1 => match Some(LEADS[1 - lead.index].record.load(Relaxed)).filter(|r| *r >= 0x1_0000).and_then(|r| mem::u32(r + RECORD_BRAWL)) {
            Some(b) => (b, "the other lead's"),
            None => (own_brawl, "the lead's own (the other lead's model is not known yet)"),
        },
        2 => (their_brawl, "the character's own"),
        _ => (own_brawl, "the lead's own"),
    };
    let done = mem::write_u32(other + RECORD_IDENTITY, own_identity) && mem::write_u32(other + RECORD_BRAWL, brawl);
    say(format_args!(
        "{}: body: theirs: the character's record gets the lead's identity {own_identity:08x} (was {their_identity:08x}) and the moves {brawl:08x}, {whose} (was {their_brawl:08x}; the lead's own {own_brawl:08x}): {}",
        lead.name,
        if done { "written, kept while the lead is built from that model" } else { "COULD NOT BE WRITTEN" }
    ));
    // TEST 25: the further words the ini names (`lend_extra`), from the lead's record too.
    let other_kept: Vec<(usize, u32)> = lent[1 - lead.index].as_ref().filter(|l| l.record == other).map(|l| l.extra.clone()).unwrap_or_default();
    let mut extra = Vec::new();
    let mut said = Vec::new();
    for off in settings::lend_extra() {
        if off == RECORD_IDENTITY || off == RECORD_BRAWL || off >= 0x2a0 || off % 4 != 0 {
            continue;
        }
        let Some(mine) = mem::u32(own + off) else { continue };
        let theirs = other_kept.iter().find(|e| e.0 == off).map(|e| e.1).or_else(|| mem::u32(other + off));
        let Some(theirs) = theirs else { continue };
        if mem::write_u32(other + off, mine) {
            extra.push((off, theirs));
            said.push(format!("+{off:#x} {theirs:08x}->{mine:08x}"));
        }
    }
    say(format_args!("{}: body: theirs: test 25: {} further words lent: {}", lead.name, said.len(), if said.is_empty() { "none (lend_extra is empty)".to_string() } else { said.join(" ") }));
    lent[lead.index] = Some(Lent { record: other, identity: their_identity, brawl: their_brawl, extra, when: std::time::Instant::now() });
}

/// Puts a character's own two words back into its record: for `lead` only, or for both;
/// with `only_due`, only what was lent `LENT_FOR` ago or longer. Touches memory and the log
/// only (it is called from the mod's own thread too, where no game routine may be run).
pub fn body_give_back(lead: Option<usize>, only_due: bool) {
    let Ok(mut lent) = LENT.lock() else { return };
    for (index, slot) in lent.iter_mut().enumerate() {
        if lead.is_some_and(|l| l != index) || !slot.as_ref().is_some_and(|l| !only_due || l.when.elapsed() >= LENT_FOR) {
            continue;
        }
        if let Some(l) = slot.take() {
            let done = give_back_words(&l);
            say(format_args!(
                "{}: body: theirs: the character's own identity {:08x}, moves {:08x} and {} further words are back in its record{}",
                LEADS[index].name,
                l.identity,
                l.brawl,
                l.extra.len(),
                if done { "" } else { " (COULD NOT BE WRITTEN)" }
            ));
        }
    }
}

/// Alpha 2.1: the Moves choice on a lead's OWN body too (Jason fighting like Lucia, and the other
/// way round, with the wardrobe still working). The lead's own record gets the chosen brawling
/// style just before the lead is built; the original is kept and written back when the choice
/// is the lead's own again or the lead is built from a character's model.
static OWN_MOVES: Mutex<[Option<u32>; 2]> = Mutex::new([None, None]);

fn own_moves(lead: &Lead, active: bool) {
    let own = lead.record.load(Relaxed);
    if own < 0x1_0000 {
        return;
    }
    let Ok(mut kept) = OWN_MOVES.lock() else { return };
    let original = |i: usize, kept: &[Option<u32>; 2]| -> Option<u32> {
        kept[i].or_else(|| Some(LEADS[i].record.load(Relaxed)).filter(|r| *r >= 0x1_0000).and_then(|r| mem::u32(r + RECORD_BRAWL)))
    };
    let Some(mine) = original(lead.index, &kept) else { return };
    let want = if !active {
        mine
    } else {
        match settings::moves(lead.index) {
            1 => original(1 - lead.index, &kept).unwrap_or(mine),
            2 => Some(lead.other_record.load(Relaxed)).filter(|r| *r >= 0x1_0000 && settings::character(lead.index).key != 0).and_then(|r| mem::u32(r + RECORD_BRAWL)).unwrap_or(mine),
            _ => mine,
        }
    };
    if want == mine {
        if kept[lead.index].take().is_some() {
            mem::write_u32(own + RECORD_BRAWL, mine);
            say(format_args!("{}: moves: their own again", lead.name));
        }
        return;
    }
    // Already lent and still in place: the every-frame call writes nothing.
    if kept[lead.index] == Some(mine) && mem::u32(own + RECORD_BRAWL) == Some(want) {
        return;
    }
    kept[lead.index] = Some(mine);
    if mem::write_u32(own + RECORD_BRAWL, want) {
        say(format_args!("{}: moves: {want:08x} on their own body (their own {mine:08x})", lead.name));
    }
}

static LUCIA_MOVES: Mutex<Option<u32>> = Mutex::new(None);

/// "Body: Lucia's": the brawl word on Lucia's record while Jason wears her body. Her identity
/// is never touched, so the voice stays Lucia's. 0 Jason's own moves, 1 Lucia's, 2 the character's.
fn lucia_moves(lead: &Lead, active: bool) {
    let rec = LEADS[0].record.load(Relaxed);
    if rec < 0x1_0000 {
        return;
    }
    let Ok(mut kept) = LUCIA_MOVES.lock() else { return };
    let Some(mine) = kept.or_else(|| mem::u32(rec + RECORD_BRAWL)) else { return };
    let want = if !active {
        mine
    } else {
        match settings::moves(lead.index) {
            2 => Some(lead.other_record.load(Relaxed)).filter(|r| *r >= 0x1_0000 && settings::character(lead.index).key != 0).and_then(|r| mem::u32(r + RECORD_BRAWL)).unwrap_or(mine),
            1 => mine,
            _ => Some(LEADS[1].record.load(Relaxed)).filter(|r| *r >= 0x1_0000).and_then(|r| mem::u32(r + RECORD_BRAWL)).unwrap_or(mine),
        }
    };
    if want == mine {
        if kept.take().is_some() {
            mem::write_u32(rec + RECORD_BRAWL, mine);
            say(format_args!("Lucia's record: moves: her own again (Jason's body lent)"));
        }
        return;
    }
    if *kept == Some(mine) && mem::u32(rec + RECORD_BRAWL) == Some(want) {
        return;
    }
    *kept = Some(mine);
    if mem::write_u32(rec + RECORD_BRAWL, want) {
        say(format_args!("Lucia's record: moves: {want:08x} while Jason wears her body (her own {mine:08x})"));
    }
}

/// Entry of the routine that builds a ped dressed: `ecx` the model number, `rdx` the appearance.
unsafe extern "C" fn build_entered(regs: *mut Regs) {
    let regs = unsafe { &mut *regs };
    ready_early();
    let number = (regs.rcx as u32 & NO_MODEL) as usize;
    // Two leads can share a model number ("Body: Lucia's"): the look the game asks for names
    // which lead's ped is being built (their own default look).
    let asked_id = mem::u32(regs.rdx as usize).unwrap_or(0);
    let mut match_lead = None;
    for l in LEADS.iter().filter(|l| l.known() && l.number.load(Relaxed) == number) {
        let own_id = mem::u32(l.own_look.load(Relaxed) as usize).unwrap_or(0);
        if own_id != 0 && own_id == asked_id {
            match_lead = Some(l);
            break;
        }
        if match_lead.is_none() {
            match_lead = Some(l);
        }
    }
    let Some(lead) = match_lead else {
        // "Swap places": a ped of the character a lead plays as.
        if let Some(lead) = LEADS.iter().find(|l| l.played() && number != NO_MODEL as usize && l.other_number.load(Relaxed) == number) {
            swap_in(lead, regs, "built", 0);
        }
        return;
    };
    let wearing = lead.wearing();
    if !(wearing && (lead.body_theirs() || lead.body_lucia())) {
        // Built as themselves, or in a look on their own model: nothing of theirs stays lent.
        body_give_back(Some(lead.index), false);
    }
    own_moves(lead, !(wearing && (lead.body_theirs() || lead.body_lucia())) && !settings::restore());
    lucia_moves(lead, wearing && lead.body_lucia());
    if wearing && lead.body_lucia() {
        // "Body: Lucia's": Lucia's model in the look picked; her identity (and voice) stays.
        lead.lucia_files();
        wears_said(lead, "body: Lucia's (experimental): built from Lucia's model in the look picked, Lucia's voice", regs.rdx, 0, regs.ret);
        regs.rcx = (regs.rcx & !u64::from(NO_MODEL)) | LEADS[0].number.load(Relaxed) as u64;
        let look = lead.look.load(Relaxed) as u64;
        if look != 0 {
            regs.rdx = look;
        }
        return;
    }
    if wearing && lead.body_theirs() {
        // "Body: theirs": the model's number is the character's, the look the one picked.
        let (other, look) = (lead.other_number.load(Relaxed) as u64, lead.look.load(Relaxed) as u64);
        lead.body_files();
        body_lend(lead);
        wears_said(lead, "body: theirs (experimental): built from the character's own model, in the look picked", regs.rdx, 0, regs.ret);
        regs.rcx = (regs.rcx & !u64::from(NO_MODEL)) | other;
        if look != 0 {
            regs.rdx = look;
        }
        return;
    }
    if let Some(look) = lead.worn(regs.rdx) {
        lead.files_this_session(look);
        wears_said(lead, if wearing { "built in the other look" } else { "built in their own default look" }, regs.rdx, 0, regs.ret);
        regs.rdx = look;
    }
}

/// Entry of the make-the-player routine (a session starts): the looks' files are asked for anew.
unsafe extern "C" fn create_entered(_regs: *mut Regs) {
    if IN_TICK.load(Relaxed) {
        return;
    }
    // The watch on add-a-piece writes its lines anew in each session.
    if let Ok(mut added) = ADDED.lock() {
        added.0 = 0;
    }
    FINISHES_SAID.store(0, Relaxed);
    FROM_STATE_SAID.store(0, Relaxed);
    MERGES_SAID.store(0, Relaxed);
    KEPT_OUT_SAID.store(0, Relaxed);
    KEPT_STATE.store(0, Relaxed);
    // Test 20: what the game put on the leads went with the session before.
    if let Ok(mut view) = GAME_VIEW.lock() {
        *view = [None, None];
    }
    if let Ok(mut pending) = PENDING_BODY.lock() {
        *pending = [None, None];
    }
    if let Ok(mut from) = COMPOSED_FROM.lock() {
        from.clear();
    }
    if let Ok(mut m) = BASE_OF.lock() {
        m.clear();
    }
    if let Ok(mut seen) = COMPOSED_SEEN.lock() {
        seen.clear();
    }
    SWAPPED_THIS_SESSION.store(false, Relaxed);
    VIEW_SAID.store(0, Relaxed);
    HAIR_SAID.store(0, Relaxed);
    for lead in &LEADS {
        // Asked for at once, and again when the lead's ped is built (`files_this_session`):
        // the game puts the save's outfit together from what is loaded by then.
        if lead.wearing() {
            ask_files(lead.number.load(Relaxed) as u32, lead.files_look());
            say(format_args!("{} wears: a session starts: the look's files are asked for", lead.name));
        } else if settings::swapped(lead.index) && !settings::restore() && lead.known() && lead.own_look.load(Relaxed) != 0 {
            // A lead who is themselves again after playing as someone else: their own look's
            // files, asked for as early as a worn look's are, so that the game has them when it
            // puts the save's outfit together.
            ask_files(lead.number.load(Relaxed) as u32, lead.own_look.load(Relaxed));
            say(format_args!("{} is themselves again: a session starts: their own look's files are asked for", lead.name));
        }
        lead.loaded.store(false, Relaxed);
        lead.base_id.store(0, Relaxed);
        // The base skin's look went with the session before: made again at the first request.
        lead.skin_made.store(false, Relaxed);
        lead.skin_stale.store(true, Relaxed);
        // "Swap places": the lead's own look for the character's model, asked for at once too.
        lead.stand_in_asked.store(false, Relaxed);
        lead.body_asked.store(false, Relaxed);
        if lead.body_theirs() {
            lead.body_files();
        } else if lead.body_lucia() {
            lead.lucia_files();
        }
        if lead.played() {
            lead.stand_in_files();
        }
    }
    if let Ok(mut last) = WEARS_LAST.lock() {
        *last = None;
    }
    if let Ok(mut seen) = PIECES_SEEN.lock() {
        seen.clear();
    }
    if let Ok(mut said) = GUARDED.lock() {
        said.clear();
    }
}

/// Before the game's every-frame removal of peds, on its own thread: acts on a change of a
/// lead's character or look, or of the mod on/off.
unsafe extern "C" fn tick(_regs: *mut Regs) {
    if TICKS.fetch_add(1, Relaxed) == 0 {
        say(format_args!("the every-frame hook runs"));
    }
    if IN_TICK.swap(true, Relaxed) {
        return;
    }
    for lead in &LEADS {
        // Moves without a load: the brawl word is lent on the lead's own body as soon as the
        // menu changes it (with Body: Theirs the character's own moves come at the build).
        own_moves(lead, !settings::restore() && !settings::body_theirs(lead.index) && !lead.body_lucia());
        lucia_moves(lead, lead.body_lucia() && !settings::restore());
        // The base skin, made a moment ago and not taken in that frame: asked again, every
        // tenth frame, until it is taken or the count runs out.
        let left = lead.skin_retry.load(Relaxed);
        if left > 0 {
            lead.skin_retry.store(left - 1, Relaxed);
            if left % 10 == 0 && lead.skin_worn.load(Relaxed) && lead.dress_player(lead.look.load(Relaxed), "the base skin, again") {
                lead.skin_retry.store(0, Relaxed);
            }
        }
        let key = settings::character(lead.index).key;
        let now = (key, settings::look(lead.index), settings::restore() || (key == 0 && settings::look(lead.index) == 0));
        let before = {
            let Ok(mut seen) = lead.seen.lock() else { continue };
            seen.replace(now)
        };
        // What the run started with is no change.
        let Some(before) = before else { continue };
        if before == now {
            continue;
        }
        if now.0 != before.0 {
            // Another character: what the game composed for the previous one is no evidence
            // about this one's body, so a stale base is not mistaken for a hair edit.
            if let Ok(mut seen) = COMPOSED_SEEN.lock() {
                seen.clear();
            }
            SWAPPED_THIS_SESSION.store(true, Relaxed);
        }
        // Another character with Body: Theirs would need a load (the ped is the character's
        // model). Give the body back so swaps stay live; if the ped is still the character's
        // from an earlier load, this one swap shows at the next load.
        if now.0 != before.0 && settings::body_theirs(lead.index) {
            settings::set_body(lead.index, 0);
            let player = local_player();
            let model = mem::u64(player as usize + 0x20);
            let still_theirs = player != 0
                && model == Some(lead.other_record.load(Relaxed) as u64)
                && model != Some(lead.record.load(Relaxed) as u64);
            say(format_args!(
                "{}: body given back to their own on the character change ({})",
                lead.name,
                if still_theirs { "the ped is still the character's: this swap shows at the next load" } else { "live" }
            ));
            if still_theirs {
                crate::ui::toast_change(lead.index, "body back to own; this swap after a load", "Body 已切回自己的；本次讀檔後生效");
            } else {
                crate::ui::toast_change(lead.index, "body back to own; live", "Body 已切回自己的；實時生效");
            }
        }
        // A new character starts with the wardrobe ON: the game's own clothes go on them (the
        // user, 2026-12-13).
        if now.0 != before.0 && settings::wardrobe(lead.index) != Wardrobe::On {
            settings::set_wardrobe(lead.index, Wardrobe::On);
            say(format_args!("{}: the wardrobe is ON for the new character", lead.name));
        }
        let who = settings::character(lead.index).name;
        if now.2 {
            if !before.2 {
                say(format_args!("{} is now as the game has them ({})", lead.name, if settings::restore() { "the mod is OFF" } else { "no character chosen" }));
                lead.take_off();
            }
        } else {
            say(format_args!("{} now plays as {who}, look {}", lead.name, now.1));
            if lead.wearing() {
                lead.put_on();
            } else {
                // The character cannot be worn: not left in the one before.
                lead.take_off();
            }
        }
    }
    IN_TICK.store(false, Relaxed);
}

/// Places the hooks, all at once with the game's other threads held.
pub fn install(base: usize) -> Result<(), String> {
    BASE.store(base, Relaxed);
    let mut patches: Vec<Patch> = vec![
        hook::hook_entry(base + APPLY_OUTFIT, &APPLY_OUTFIT_PROLOGUE, outfit_entered, "dress hook")?,
        hook::hook_entry(base + BUILD_PED, &BUILD_PED_PROLOGUE, build_entered, "build hook")?,
        // The call site is checked against the routine's address, so it is made before the
        // entry above is written (the call's bytes do not change).
        hook::redirect_call(base + WRAPPER_DRESS_SITE, base + APPLY_OUTFIT, dress_called, true, "repeat filter")?,
        hook::hook_entry(base + CREATE_PLAYER, &CREATE_PLAYER_PROLOGUE, create_entered, "session hook")?,
        hook::redirect_call(base + EVERY_FRAME_SITE, base + EVERY_FRAME_TARGET, tick, false, "every-frame hook")?,
    ];
    // RESEARCH (test 6): a watch on the composer's "add a piece". Left out if the bytes differ.
    match hook::hook_entry(base + ADD_PIECE, &ADD_PIECE_PROLOGUE, piece_added, "research: watch on add-a-piece") {
        Ok(patch) => patches.push(patch),
        Err(why) => say(format_args!("research: the watch on add-a-piece was not placed: {why}")),
    }
    // TEST 12: the finish of a state (watch, and the fix tried), and the dressing from a state.
    match hook::hook_entry(base + FINISH_STATE, &FINISH_STATE_PROLOGUE, state_finished, "test 12: finish-a-state") {
        Ok(patch) => patches.push(patch),
        Err(why) => say(format_args!("test 12: the hook on finish-a-state was not placed: {why}")),
    }
    // TEST 13: a state put together from a base and item states (same first bytes as the finish).
    match hook::hook_entry(base + MERGE_STATES, &FINISH_STATE_PROLOGUE, states_merged, "test 13: merge-states") {
        Ok(patch) => patches.push(patch),
        Err(why) => say(format_args!("test 13: the hook on merge-states was not placed: {why}")),
    }
    match hook::hook_entry(base + FROM_STATE, &FROM_STATE_PROLOGUE, state_put_on, "test 12: dress-from-state") {
        Ok(patch) => patches.push(patch),
        Err(why) => say(format_args!("test 12: the hook on dress-from-state was not placed: {why}")),
    }
    hook::write_live(&patches)?;
    say(format_args!("{} hooks placed (dress, build, repeat filter, session, every frame; research: add-a-piece, the watch)", patches.len()));
    Ok(())
}

/// Whether the bytes at every hook's place are as this game build has them (the runtime may
/// still be setting the code up right after the image appears).
pub fn code_ready(base: usize) -> bool {
    let check = |rva: usize, bytes: &[u8]| {
        let mut b = vec![0u8; bytes.len()];
        mem::bytes(base + rva, &mut b) && b == bytes
    };
    let call = |site: usize, target: usize| {
        let mut b = [0u8; 5];
        mem::bytes(base + site, &mut b) && hook::is_call_to(&b, base + site, base + target)
    };
    check(APPLY_OUTFIT, &APPLY_OUTFIT_PROLOGUE)
        && check(BUILD_PED, &BUILD_PED_PROLOGUE)
        && check(CREATE_PLAYER, &CREATE_PLAYER_PROLOGUE)
        && call(WRAPPER_DRESS_SITE, APPLY_OUTFIT)
        && call(EVERY_FRAME_SITE, EVERY_FRAME_TARGET)
}
