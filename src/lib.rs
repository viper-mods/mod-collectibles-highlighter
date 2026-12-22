//! Collectibles Highlighter / Item ESP (`collectibles-highlighter` v0.2.9-beta.2):
//! automatically scans nearby pickups, collectibles, drugs, jewelry, weapons, and loot within a
//! configurable radius and highlights them with universal 3D world-space hover text ESP, optional
//! minimap blips, 3D world beacon markers, and an in-game locator menu.
//!
//! Since 0.2.0 every pickup is classified from the game's own item data: the item definition the
//! pickup's component refers to (found by matching the component's fields against the game's item
//! registry) gives the item's type, whether it is a weapon, and its display name. Categories:
//! Weapons & Ammo (red), Collectibles (yellow), Consumables & Drugs (green), Magazines & Books
//! (blue), Cash & Jewelry (pink), Junk & Props (white, off by default) and Unidentified (white).
//! Each has its own toggle and colour (ESP labels, blips, and 3D markers), saved between sessions.
//!
//! Default key (rebindable in VIper's Key Bindings tab or `mods/viper_collectibles_highlighter.toml`):
//! - **F10**: Open the Collectibles Highlighter / Item ESP menu
//!
//! Optional unbound quick actions (bindable in Key Bindings):
//! - `toggle_highlight`: Toggle highlighting ON/OFF
//! - `toggle_esp_labels`: Toggle 3D Hover Text ESP ON/OFF
//! - `cycle_radius`: Cycle scan radius (50m / 100m / 250m / 500m)
//! - `waypoint_nearest`: Set map waypoint to the nearest detected pickup/collectible

#![cfg_attr(not(test), no_std)]
#![cfg_attr(test, allow(dead_code))]

extern crate alloc;

mod loot_models;

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::fmt::Write as _;

use viper::menu::{Event, Menu, MenuHandler, Page, Row};
use viper::scaleform::{Movie, MovieArg};
use viper::scene3d::{self, Instance, SceneCamera, MAX_INSTANCES};
use viper::{Blip, BlipType, Flow, Game, Item, ItemInfo, Key, Mod, Result, TaskId, Vec3};
use viper_rt::engine;
use viper_rt::ui;
use viper_rt::layout::game as g_layout;
use viper_rt::link::game_addr;
use viper_rt::math;
use viper_rt::sys;

#[cfg(not(test))]
viper::register!(register);

const MOD_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Embedded universal Scaleform 3D Hover Text ESP movie (`movie/build.sh`).
const ESP_LABELS_GFX: &[u8] = include_bytes!("../movie/esp_labels.gfx");

const PAGE_MAIN: u32 = 0;
const PAGE_ITEM: u32 = 1;
const PAGE_CATS: u32 = 2;

const ROW_TOGGLE: usize = 0;
const ROW_AUTO_SCAN: usize = 1;
const ROW_ESP_LABELS: usize = 2;
const ROW_ESP_DIST: usize = 3;
const ROW_ESP_SHOW_DIST: usize = 4;
const ROW_RADIUS: usize = 5;
const ROW_BLIPS: usize = 6;
const ROW_MARKERS_3D: usize = 7;
const ROW_FLASH: usize = 8;
const ROW_RESCAN: usize = 9;
const ROW_WAYPOINT_NEAREST: usize = 10;
const ROW_CATEGORIES: usize = 11;
const ROW_AUTO_LOAD: usize = 12;
const ROW_SAVE_SETTINGS: usize = 13;
const ROW_DEBUG: usize = 14;
const ROW_VERSION: usize = 15;
const ROW_ITEMS_START: usize = 16;

const ITEM_ROW_TELEPORT: usize = 0;
const ITEM_ROW_WAYPOINT: usize = 1;
const ITEM_ROW_FOCUS: usize = 2;
const ITEM_ROW_LOG: usize = 3;

/// Configurable scan radius presets (metres).
const RADIUS_PRESETS: [f32; 4] = [50.0, 100.0, 250.0, 500.0];
const DEFAULT_RADIUS_IDX: usize = 1; // 100 m

/// Configurable 3D Hover Text ESP max display distance presets (metres).
const ESP_DIST_PRESETS: [f32; 5] = [40.0, 60.0, 80.0, 120.0, 250.0];
const DEFAULT_ESP_DIST_IDX: usize = 2; // 80 m

/// Cap active minimap blips so we never exhaust GTA VI's blip pool.
const MAX_BLIPS: usize = 32;
/// Cap listed items in the in-game menu and 3D Hover Text ESP slots (matches `movie/Main.hx`).
const MAX_LISTED_ITEMS: usize = 40;
/// Maximum display characters for an item name before appending distance (keeps hover tags compact).
const MAX_ESP_NAME_CHARS: usize = 26;
/// Vertical hover offset (metres) above an item's origin for its 3D hover text tag.
const ESP_HOVER_Z_OFFSET: f32 = 0.55;
/// RAGE `CEntity::m_Type` (`entity::TYPE`) low 5-bit mask (`ENTITY_TYPE_POOLS_READ`: `and r8d, 0x1f`);
/// the upper 3 bits (`0xE0`) can hold entity flags on live objects.
const ENTITY_TYPE_MASK: u8 = 0x1F;
/// ECS entity-id type mask and OBJECT value (`entity_type::OBJECT = 4`, shifted left 17 bits).
const ECS_TYPE_MASK: u32 = 0x003E_0000;
const ECS_TYPE_OBJECT: u32 = 0x0008_0000;
/// Footprint envelope around a live vehicle used to exclude vehicle-mounted Unidentified
/// (`item_hash == 0`) pickup components (e.g. trunk/cargo/detachable-part props).
const VEHICLE_FILTER_XY_M: f32 = 2.8;
const VEHICLE_FILTER_Z_M: f32 = 2.2;

/// High `scene3d` slots (out of `0..64`), one marker mesh per colour, to minimize collision
/// with other 3D mods: `MARKER_MESH_SLOT_BASE + colour index`.
const MARKER_MESH_SLOT_BASE: u32 = 50;

/// Size of one pickup component (the game keeps them back to back, 0x1B0 apart). Up to 0.2.5 the
/// mod read 0x200 bytes, the next pickup's component included, so a pickup with no item of its own
/// took its neighbour's (a world prop listed as "Revolver Ammo").
const PICKUP_COMP_BYTES: usize = 0x1B0;
/// The pickup definition hash in a pickup component (logged for Unidentified pickups). Item
/// pickups name their item at +0x38; definition `0x9472BBB4` is a placed world object (a machete,
/// a gas can, and props) that names no item.
const PICKUP_COMP_TYPE: usize = 0x14;
/// Item records: the 64-bit model hash of the item's world object (a weapon's: the same hash the
/// placed weapon has).
const ITEMDEF_REC_MODEL: usize = 0x20;
/// The object ECS component that holds a placed weapon's `CWeapon` (game `ObjectEcs_GetComp29`).
const OBJ_COMP_WEAPON: usize = 29;
/// `CWeapon*` in that component (game `Object_GetCWeapon`: `*(comp + 0x1F08)`).
const OBJ_COMP_WEAPON_CWEAPON: usize = 0x1F08;
/// The weapon (item) hash in a `CWeapon` (what the game's pickup reward reads, `Reward_GetWeaponHash`).
const CWEAPON_HASH: usize = 0x10;
/// In `PICKUP_COMPONENT` (verified bytes): `imul ecx, [rip+d32]` (the object archetype's component
/// count), `mov rax, [rip+d32]` (the per-object component rows) and `mov rcx, [rip+d32]` (the
/// component pools, 16 bytes per component: base, stride), as (offset, opcode bytes).
const ECS_COUNT_INSN: (usize, [u8; 3]) = (0x14, [0x0f, 0xaf, 0x0d]);
const ECS_ROWS_INSN: (usize, [u8; 3]) = (0x1b, [0x48, 0x8b, 0x05]);
const ECS_POOLS_INSN: (usize, [u8; 3]) = (0x34, [0x48, 0x8b, 0x0d]);
/// The item type ammo shares ("Pistol Ammo", "Molotov" refills, a gas can's fuel, which has no
/// name). Read from the game's item records, 2026-12-11.
const ITEM_KIND_AMMO: u32 = 0x125B_4637;
/// The item type the game's carried consumables share (food, drinks, medicine, drugs: "Lavazas
/// 6-Pack", "Adrenaline", "Zombix"). Read from the game's item records, 2026-12-19.
const ITEM_KIND_CARRIED_CONSUMABLE: u32 = 0x7C50_3D13;
/// The most Unidentified pickups logged per session (each once).
const MAX_UNIDENTIFIED_LOGGED: usize = 256;

// ---------------------------------------------------------------------------
// Categories & colours
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Category {
    Weapons = 0,
    Collectibles = 1,
    Consumables = 2,
    Reading = 3,
    Valuables = 4,
    Junk = 5,
    Unidentified = 6,
}

const CATEGORY_COUNT: usize = 7;
const CATEGORIES: [Category; CATEGORY_COUNT] = [
    Category::Weapons,
    Category::Collectibles,
    Category::Consumables,
    Category::Reading,
    Category::Valuables,
    Category::Junk,
    Category::Unidentified,
];

impl Category {
    fn idx(self) -> usize {
        self as usize
    }
    fn label(self) -> &'static str {
        match self {
            Category::Weapons => "Weapons & Ammo",
            Category::Collectibles => "Collectibles",
            Category::Consumables => "Consumables",
            Category::Reading => "Magazines & Books",
            Category::Valuables => "Cash & Valuables",
            Category::Junk => "Junk & Props",
            Category::Unidentified => "Unidentified",
        }
    }
    fn key(self) -> &'static str {
        match self {
            Category::Weapons => "weapons",
            Category::Collectibles => "collectibles",
            Category::Consumables => "consumables",
            Category::Reading => "reading",
            Category::Valuables => "valuables",
            Category::Junk => "junk",
            Category::Unidentified => "unidentified",
        }
    }
    fn default_on(self) -> bool {
        !matches!(self, Category::Junk)
    }
    fn default_color(self) -> usize {
        match self {
            Category::Weapons => COLOR_RED,
            Category::Collectibles => COLOR_YELLOW,
            Category::Consumables => COLOR_GREEN,
            Category::Reading => COLOR_BLUE,
            Category::Valuables => COLOR_PINK,
            Category::Junk | Category::Unidentified => COLOR_WHITE,
        }
    }
}

const COLOR_RED: usize = 0;
const COLOR_YELLOW: usize = 1;
const COLOR_GREEN: usize = 2;
const COLOR_BLUE: usize = 3;
const COLOR_PINK: usize = 4;
const COLOR_WHITE: usize = 5;
const COLOR_COUNT: usize = 6;
const COLOR_NAMES: [&str; COLOR_COUNT] = ["Red", "Yellow", "Green", "Blue", "Pink", "White"];
/// 3D marker diamond colour (`hi`, `lo`, beacon) per colour index.
const COLOR_RGBA: [[[f32; 4]; 3]; COLOR_COUNT] = [
    [[1.0, 0.18, 0.15, 1.0], [0.75, 0.05, 0.04, 1.0], [1.0, 0.45, 0.40, 1.0]],
    [[1.0, 0.86, 0.12, 1.0], [1.0, 0.62, 0.04, 1.0], [1.0, 0.94, 0.45, 1.0]],
    [[0.25, 1.0, 0.30, 1.0], [0.06, 0.70, 0.12, 1.0], [0.55, 1.0, 0.55, 1.0]],
    [[0.25, 0.55, 1.0, 1.0], [0.08, 0.30, 0.85, 1.0], [0.55, 0.75, 1.0, 1.0]],
    [[1.0, 0.40, 0.85, 1.0], [0.80, 0.15, 0.62, 1.0], [1.0, 0.65, 0.92, 1.0]],
    [[0.95, 0.95, 0.95, 1.0], [0.70, 0.70, 0.72, 1.0], [1.0, 1.0, 1.0, 1.0]],
];

/// The blip style that gives a map pip this colour, `None` for White.
///
/// The `BLIP_STYLE_DEBUG_*` styles carry the game's `COLOR_RED` / `COLOR_YELLOW` / `COLOR_GREEN` /
/// `COLOR_BLUE` / `COLOR_PINK` (read from the game's blip table). The game has no white style:
/// `BLIP_STYLE_NEUTRAL` (used for White up to 0.2.2) inherits `COLOR_FRIENDLY` from its parent,
/// the game's blue, so White pickups showed blue pips. White now layers no colour style.
fn color_blip_style(color: usize) -> Option<BlipType> {
    match color {
        COLOR_RED => Some(BlipType::RED),
        COLOR_YELLOW => Some(BlipType::YELLOW),
        COLOR_GREEN => Some(BlipType::GREEN),
        COLOR_BLUE => Some(BlipType::BLUE),
        COLOR_PINK => Some(BlipType::PINK),
        _ => None,
    }
}

/// Weapon parts and ammo sold or dropped as items ("Extended Magazine" is not reading matter).
const WEAPON_PART_WORDS: &[&str] = &[
    "ammo", "rounds", "shell", "cartridge", "magazine clip", "grenade", "molotov", "explosive",
    "extended mag", "drum mag", "box mag", "extended clip", "suppressor", "silencer", "scope",
    "muzzle", "compensator", "weapon",
];

/// Whole-word ASCII match (case-insensitive on already-lowercased `haystack`), allowing a trailing
/// `'s'` plural so `"joint"` matches `"joints"` and `"pill"` matches `"pills"`, while `"meth"`
/// never false-matches `"something"` and `"lean"` never false-matches `"cleaner"`.
fn has_word(haystack: &str, word: &str) -> bool {
    let hb = haystack.as_bytes();
    let wb = word.as_bytes();
    if wb.is_empty() || wb.len() > hb.len() {
        return false;
    }
    let mut i = 0;
    while i + wb.len() <= hb.len() {
        if &hb[i..i + wb.len()] == wb {
            let left_ok = i == 0 || !hb[i - 1].is_ascii_alphanumeric();
            let after = i + wb.len();
            let right_ok = after == hb.len()
                || !hb[after].is_ascii_alphanumeric()
                || (hb[after] == b's'
                    && (after + 1 == hb.len() || !hb[after + 1].is_ascii_alphanumeric()));
            if left_ok && right_ok {
                return true;
            }
        }
        i += 1;
    }
    false
}

/// Drugs, joints, and narcotics — classified under Cash & Valuables (separated from normal
/// Consumables like food, drinks, medkits, and normal smokes). Matched on word boundaries.
const DRUG_WORDS: &[&str] = &[
    "joint", "spliff", "blunt", "pre-roll", "preroll", "weed", "marijuana", "cannabis",
    "hash", "hashish", "coke", "cocaine", "meth", "methamphetamine", "heroin", "crack",
    "ecstasy", "ecstacy", "mdma", "molly", "lsd", "acid", "shroom", "mushroom", "narcotic",
    "drug", "opium", "ketamine", "fentanyl", "oxy", "xanax", "adderall", "lean", "steroid",
    "pharma", "pill", "zombix", "adrenaline", "stim", "syringe", "bong", "dope", "kush",
    "skunk", "baggie", "drug pack", "product",
];

/// Classifies an item from what the game says about it: weapon flag, type hash and display name.
/// `consumable_kind` is the type hash the game gives consumables (learned from body armour).
fn classify_item(
    item_hash: u32,
    is_weapon: bool,
    kind: u32,
    consumable_kind: Option<u32>,
    name: &str,
) -> Category {
    if is_weapon || kind == ITEM_KIND_AMMO {
        return Category::Weapons;
    }
    if item_hash == Item::CURRENCY_CASH.hash() {
        return Category::Valuables;
    }
    let n = name.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| n.contains(w));
    let has_w = |words: &[&str]| words.iter().any(|w| has_word(&n, w));
    if has(WEAPON_PART_WORDS) {
        return Category::Weapons;
    }
    if has(&["magazine", "book", "comic", "newspaper", "journal", "zine", "novel", "manual", "pamphlet", "flyer", "letter", "note"]) {
        return Category::Reading;
    }
    // Drugs, joints, drug packs/bricks, cash, bills, safes, and jewelry all go to Cash & Valuables
    // (checked BEFORE `ITEM_KIND_CARRIED_CONSUMABLE` so carried joints/drugs never fall into Consumables).
    if has_w(DRUG_WORDS)
        || has_w(&["bill", "safe", "atm", "gem", "ring", "bond"])
        || has(&[
            "cash", "money", "dollar", "wallet", "jewel", "gold", "diamond", "necklace",
            "watch", "bracelet", "valuable", "silver", "earring", "pendant",
            "chain", "rolex", "pearl", "emerald", "ruby", "sapphire", "platinum", "bullion",
            "briefcase", "loot", "stash", "credit card",
        ])
    {
        return Category::Valuables;
    }
    if has(&["collect", "card", "figure", "figurine", "token", "relic", "artifact", "artefact", "trophy", "souvenir", "postcard", "idol", "statue", "badge", "coin", "antique", "rare", "photo", "record", "vinyl"]) {
        return Category::Collectibles;
    }
    // Normal consumables: food, drinks, alcohol, snacks, armor, medkits, and normal smokes.
    if consumable_kind.is_some_and(|k| k == kind)
        || kind == ITEM_KIND_CARRIED_CONSUMABLE
        || has(&[
            "beer", "soda", "drink", "coffee", "food", "burger", "water", "snack", "armor",
            "armour", "health", "medkit", "med kit", "bandage", "energy", "juice",
            "candy", "chips", "sandwich", "taco", "pizza", "donut", "liquor", "whiskey", "rum",
            "wine", "cola", "bottle", "can of", " bar", "pasta", "shake", "cigarette", "cigar",
            "vape", "e-cig", "tobacco", "smoke", "painkiller",
        ])
    {
        return Category::Consumables;
    }
    Category::Junk
}

/// Which of a pickup's item references is the pickup itself. A component can name more than one
/// item (a weapon and its parts or ammo: a "Magazine" taken for the pickup sorts a weapon into
/// Magazines & Books, a blue pip), so a weapon wins outright. Otherwise the offset that held the item most
/// often across pickups wins, and a tie goes to the lowest offset (it went to the last one).
fn pick_pickup_item(infos: &[(usize, ItemInfo)], offset_hits: &BTreeMap<usize, u32>) -> Option<usize> {
    if let Some(i) = infos.iter().position(|(_, info)| info.is_weapon) {
        return Some(i);
    }
    let mut best: Option<(usize, u32, usize)> = None; // (index, votes, offset)
    for (i, (off, _)) in infos.iter().enumerate() {
        let votes = offset_hits.get(off).copied().unwrap_or(0);
        if best.is_none_or(|(_, bv, bo)| votes > bv || (votes == bv && *off < bo)) {
            best = Some((i, votes, *off));
        }
    }
    best.map(|b| b.0)
}

/// What a pickup was classified as (cached per live pickup).
#[derive(Clone, Debug)]
struct Classified {
    category: Category,
    item_hash: u32,
    name: String,
}

/// Repeating tick interval (ms) for 60 FPS 3D hover text projection and 3D marker animation.
const TICK_INTERVAL_MS: u64 = 16;
/// Adaptive auto-scan interval (ms) when moving fast / driving (> 5 m/s).
const AUTO_SCAN_FAST_MS: u64 = 500;
/// Adaptive auto-scan interval (ms) when stationary or walking.
const AUTO_SCAN_IDLE_MS: u64 = 1500;
/// Speed threshold (m/s) that switches auto-scan from idle (1.5 s) to fast driving (0.5 s).
const FAST_MOVE_SPEED_MPS: f32 = 5.0;
/// Minimum interval (ms) between live menu list refreshes when `scan_gen` advances.
const MENU_REFRESH_MS: u64 = 1000;

/// Unique key for a live pickup object in the world: `(entity_address, pool_slot_and_gen)`.
type EntityKey = (usize, u32);

#[derive(Clone, Debug)]
struct DetectedItem {
    key: EntityKey,
    model_hash: u64,
    pos: Vec3,
    distance: f32,
    category: Category,
    /// The item definition hash (0 when unidentified).
    item_hash: u32,
    /// The item's game name (or a fallback label).
    name: String,
}

#[derive(Clone, Copy)]
struct TrackedBlip {
    blip: Blip,
    flashing: bool,
    color: usize,
}

struct State {
    enabled: bool,
    auto_load: bool,
    auto_scan: bool,
    show_esp_labels: bool,
    show_esp_distance: bool,
    esp_dist_idx: usize,
    radius_idx: usize,
    show_blips: bool,
    show_markers_3d: bool,
    flash_blips: bool,
    /// Per-category on/off and colour index.
    cat_on: [bool; CATEGORY_COUNT],
    cat_color: [usize; CATEGORY_COUNT],
    /// Classification per live pickup.
    classified: BTreeMap<EntityKey, Classified>,
    /// How often each component offset held the item hash (picks the offset for ambiguous scans).
    offset_hits: BTreeMap<usize, u32>,
    /// Type hash consumables share (from body armour's definition).
    consumable_kind: Option<u32>,
    /// Address of the verified `PICKUP_COMPONENT` function (0: unavailable).
    pickup_comp_fn: usize,
    pickup_comp_checked: bool,
    logged_offsets: bool,
    /// World model hash -> item hash, from the game's item records (built on first use).
    model_items: Option<BTreeMap<u64, (u32, bool)>>,
    /// Per-model memoization for non-pickup `ITEMDEF_REGISTRY` world objects (caches both positive
    /// classifications and negative `None` results for Junk/nameless props so `g.item_info()` and
    /// `TEXT_GET_STRING` run at most once per unique model hash per session).
    model_item_class: BTreeMap<u64, Option<Classified>>,
    /// Per-archetype-pointer memoization for `archetype::MODEL_TYPE` so `sys::query`
    /// (`VirtualQuery`) runs at most once per unique archetype pointer per session.
    arch_model_type: BTreeMap<usize, Option<u8>>,
    /// Cached set of every 64-bit vehicle model hash in the game's vehicle catalog (built once).
    vehicle_models: Option<BTreeSet<u64>>,
    /// The object ECS tables read from `PICKUP_COMPONENT`'s operands: (count global, rows global,
    /// pools global), `None` until read, `Some(None)` when the code doesn't match.
    ecs: Option<Option<(usize, usize, usize)>>,
    /// Unidentified pickups already logged: (model, position in 1 m).
    logged_unidentified: Vec<(u64, [i32; 3])>,
    /// `collectibles_highlighter.debug = true` in the mod's store: log every classification.
    debug: bool,
    shown_sig: u64,
    /// Focused item key (gets a flashing pink/objective blip when selected).
    focused_key: Option<EntityKey>,

    /// Last scanned pickups/collectibles within the active radius, sorted nearest-first.
    detected: Vec<DetectedItem>,
    /// Active map blips placed by this mod.
    blips: BTreeMap<EntityKey, TrackedBlip>,

    /// Universal Scaleform 3D Hover Text ESP overlay (`movie/esp_labels.gfx`).
    overlay_movie: Option<Movie>,
    overlay_load_failed: bool,
    overlay_visible: bool,
    frame_buf: String,
    /// Last frame string sent to `root.setFrame` (dirty-check avoids redundant AS3 calls).
    last_frame_buf: String,

    /// Which colour's procedural 3D marker GLB is registered in `scene3d`.
    mesh_registered: [bool; COLOR_COUNT],
    /// Whether we currently own live `scene3d` instances that need clearing when turned off.
    markers_active: bool,

    /// Last scan timestamp (ms) and player position (for adaptive scan cadence).
    last_scan_ms: u64,
    last_scan_pos: Option<Vec3>,
    /// Incremented after every completed `scan_pickups` (drives menu refresh without rescanning).
    scan_gen: u64,
    /// `scan_gen` last rendered into `PAGE_MAIN`.
    menu_scan_gen: u64,
    /// Last menu live-refresh timestamp (ms).
    last_menu_refresh_ms: u64,
    /// Repeating background task ID.
    tick_task: Option<TaskId>,

    /// Snapshot of items currently displayed in `PAGE_MAIN`.
    menu_items: Vec<DetectedItem>,
    /// Item currently open in `PAGE_ITEM`.
    open_item: Option<DetectedItem>,
}

impl State {
    fn new() -> Self {
        Self {
            enabled: true,
            auto_load: true,
            auto_scan: true,
            show_esp_labels: true,
            show_esp_distance: true,
            esp_dist_idx: DEFAULT_ESP_DIST_IDX,
            radius_idx: DEFAULT_RADIUS_IDX,
            show_blips: true,
            show_markers_3d: true,
            flash_blips: false,
            cat_on: CATEGORIES.map(|c| c.default_on()),
            cat_color: CATEGORIES.map(|c| c.default_color()),
            classified: BTreeMap::new(),
            offset_hits: BTreeMap::new(),
            consumable_kind: None,
            pickup_comp_fn: 0,
            pickup_comp_checked: false,
            logged_offsets: false,
            model_items: None,
            model_item_class: BTreeMap::new(),
            arch_model_type: BTreeMap::new(),
            vehicle_models: None,
            ecs: None,
            logged_unidentified: Vec::new(),
            debug: false,
            shown_sig: 0,
            focused_key: None,
            detected: Vec::new(),
            blips: BTreeMap::new(),
            overlay_movie: None,
            overlay_load_failed: false,
            overlay_visible: false,
            frame_buf: String::with_capacity(2048),
            last_frame_buf: String::with_capacity(2048),
            mesh_registered: [false; COLOR_COUNT],
            markers_active: false,
            last_scan_ms: 0,
            last_scan_pos: None,
            scan_gen: 0,
            menu_scan_gen: 0,
            last_menu_refresh_ms: 0,
            tick_task: None,
            menu_items: Vec::new(),
            open_item: None,
        }
    }

    fn radius(&self) -> f32 {
        RADIUS_PRESETS[self.radius_idx.min(RADIUS_PRESETS.len() - 1)]
    }

    fn esp_max_dist(&self) -> f32 {
        ESP_DIST_PRESETS[self.esp_dist_idx.min(ESP_DIST_PRESETS.len() - 1)]
    }

    fn load_settings(&mut self, g: &Game<'_>) {
        // Check Auto-Load preference first (defaults to true).
        let store = g.store();
        let s = g.settings();
        if let Some(v) = store.get_bool("collectibles_highlighter.auto_load") {
            self.auto_load = v;
        }
        if let Some(v) = s.get_bool("auto_load") {
            self.auto_load = v;
        }
        if !self.auto_load {
            viper::log!("collectibles-highlighter v{MOD_VERSION}: auto_load=false; starting with default toggles");
            return;
        }

        // 1) Legacy store keys (preserves settings from <= 0.2.9-beta.1).
        if let Some(v) = store.get_bool("collectibles_highlighter.enabled") {
            self.enabled = v;
        }
        if let Some(v) = store.get_bool("collectibles_highlighter.auto_scan") {
            self.auto_scan = v;
        }
        if let Some(v) = store.get_bool("collectibles_highlighter.show_esp_labels") {
            self.show_esp_labels = v;
        }
        if let Some(v) = store.get_bool("collectibles_highlighter.show_esp_distance") {
            self.show_esp_distance = v;
        }
        if let Some(v) = store.get_i64("collectibles_highlighter.esp_dist_idx") {
            if v >= 0 && (v as usize) < ESP_DIST_PRESETS.len() {
                self.esp_dist_idx = v as usize;
            }
        }
        if let Some(v) = store.get_i64("collectibles_highlighter.radius_idx") {
            if v >= 0 && (v as usize) < RADIUS_PRESETS.len() {
                self.radius_idx = v as usize;
            }
        }
        if let Some(v) = store.get_bool("collectibles_highlighter.show_blips") {
            self.show_blips = v;
        }
        if let Some(v) = store.get_bool("collectibles_highlighter.show_markers_3d") {
            self.show_markers_3d = v;
        }
        if let Some(v) = store.get_bool("collectibles_highlighter.debug") {
            self.debug = v;
        }
        if let Some(v) = store.get_bool("collectibles_highlighter.flash_blips") {
            self.flash_blips = v;
        }
        for c in CATEGORIES {
            if let Some(v) = store.get_bool(&format!("collectibles_highlighter.cat.{}.on", c.key())) {
                self.cat_on[c.idx()] = v;
            }
            if let Some(v) = store.get_i64(&format!("collectibles_highlighter.cat.{}.color", c.key())) {
                if v >= 0 && (v as usize) < COLOR_COUNT {
                    self.cat_color[c.idx()] = v as usize;
                }
            }
        }

        // 2) Launcher UI / `[mod]` settings (`mods/viper_collectibles_highlighter.toml` + `settings.toml`).
        if let Some(v) = s.get_bool("enabled") {
            self.enabled = v;
        }
        if let Some(v) = s.get_bool("auto_scan") {
            self.auto_scan = v;
        }
        if let Some(v) = s.get_bool("show_esp_labels") {
            self.show_esp_labels = v;
        }
        if let Some(v) = s.get_bool("show_esp_distance") {
            self.show_esp_distance = v;
        }
        if let Some(v) = s.get_i64("esp_dist_idx") {
            if v >= 0 && (v as usize) < ESP_DIST_PRESETS.len() {
                self.esp_dist_idx = v as usize;
            }
        }
        if let Some(v) = s.get_i64("radius_idx") {
            if v >= 0 && (v as usize) < RADIUS_PRESETS.len() {
                self.radius_idx = v as usize;
            }
        }
        if let Some(v) = s.get_bool("show_blips") {
            self.show_blips = v;
        }
        if let Some(v) = s.get_bool("show_markers_3d") {
            self.show_markers_3d = v;
        }
        if let Some(v) = s.get_bool("flash_blips") {
            self.flash_blips = v;
        }
        if let Some(v) = s.get_bool("debug") {
            self.debug = v;
        }
        for c in CATEGORIES {
            if let Some(v) = s.get_bool(&format!("cat_{}_on", c.key())) {
                self.cat_on[c.idx()] = v;
            }
            if let Some(v) = s.get_i64(&format!("cat_{}_color", c.key())) {
                if v >= 0 && (v as usize) < COLOR_COUNT {
                    self.cat_color[c.idx()] = v as usize;
                }
            }
        }
    }

    fn save_settings(&self, g: &Game<'_>) {
        let store = g.store();
        let _ = store.set("collectibles_highlighter.enabled", self.enabled);
        let _ = store.set("collectibles_highlighter.auto_load", self.auto_load);
        let _ = store.set("collectibles_highlighter.auto_scan", self.auto_scan);
        let _ = store.set("collectibles_highlighter.show_esp_labels", self.show_esp_labels);
        let _ = store.set("collectibles_highlighter.show_esp_distance", self.show_esp_distance);
        let _ = store.set("collectibles_highlighter.esp_dist_idx", self.esp_dist_idx);
        let _ = store.set("collectibles_highlighter.radius_idx", self.radius_idx);
        let _ = store.set("collectibles_highlighter.show_blips", self.show_blips);
        let _ = store.set("collectibles_highlighter.show_markers_3d", self.show_markers_3d);
        let _ = store.set("collectibles_highlighter.flash_blips", self.flash_blips);
        let _ = store.set("collectibles_highlighter.debug", self.debug);
        for c in CATEGORIES {
            let _ = store.set(&format!("collectibles_highlighter.cat.{}.on", c.key()), self.cat_on[c.idx()]);
            let _ = store.set(&format!("collectibles_highlighter.cat.{}.color", c.key()), self.cat_color[c.idx()]);
        }

        let s = g.settings();
        let _ = s.set("enabled", self.enabled);
        let _ = s.set("auto_load", self.auto_load);
        let _ = s.set("auto_scan", self.auto_scan);
        let _ = s.set("show_esp_labels", self.show_esp_labels);
        let _ = s.set("show_esp_distance", self.show_esp_distance);
        let _ = s.set("esp_dist_idx", self.esp_dist_idx);
        let _ = s.set("radius_idx", self.radius_idx);
        let _ = s.set("show_blips", self.show_blips);
        let _ = s.set("show_markers_3d", self.show_markers_3d);
        let _ = s.set("flash_blips", self.flash_blips);
        let _ = s.set("debug", self.debug);
        for c in CATEGORIES {
            let _ = s.set(&format!("cat_{}_on", c.key()), self.cat_on[c.idx()]);
            let _ = s.set(&format!("cat_{}_color", c.key()), self.cat_color[c.idx()]);
        }
        let _ = s.save();
    }

    /// The verified `PickupComp* (u32 entityId)` function, if its bytes match this build.
    fn pickup_comp_fn(&mut self) -> usize {
        if !self.pickup_comp_checked {
            self.pickup_comp_checked = true;
            let site = g_layout::PICKUP_COMPONENT;
            let addr = game_addr(site.rva);
            let ok = sys::query(addr).is_some_and(|r| {
                r.readable() && addr + site.bytes.len() <= r.base + r.size
            }) && !site.bytes.is_empty()
                && site
                    .bytes
                    .iter()
                    .enumerate()
                    // SAFETY: the range was checked readable above.
                    .all(|(i, b)| unsafe { engine::rd::<u8>(addr + i) } == *b);
            self.pickup_comp_fn = if ok { addr } else { 0 };
            if !ok {
                viper::log!("collectibles-highlighter: pickup component lookup unavailable; pickups stay Unidentified");
            }
        }
        self.pickup_comp_fn
    }

    /// Every item definition a pickup's component refers to: its 4-byte fields matched against
    /// the game's item registry (only real item hashes resolve), as `(offset, hash)`, and the
    /// pickup type hash (0 if unread).
    fn pickup_items(&mut self, obj_addr: usize) -> (Vec<(usize, u32)>, u32) {
        let f = self.pickup_comp_fn();
        if f == 0 {
            return (Vec::new(), 0);
        }
        // SAFETY: `f` is the verified PICKUP_COMPONENT; `obj_addr` is a live object from the pool.
        let comp = unsafe {
            let get: extern "C" fn(u32) -> usize = core::mem::transmute(f);
            get(engine::entity_id(obj_addr))
        };
        if comp == 0 {
            return (Vec::new(), 0);
        }
        let Some(region) = sys::query(comp) else {
            return (Vec::new(), 0);
        };
        if !region.readable() {
            return (Vec::new(), 0);
        }
        let end = (comp + PICKUP_COMP_BYTES).min(region.base + region.size);
        let kind = if comp + PICKUP_COMP_TYPE + 4 <= end {
            // SAFETY: inside the readable region checked above.
            unsafe { engine::rd::<u32>(comp + PICKUP_COMP_TYPE) }
        } else {
            0
        };
        let mut hits: Vec<(usize, u32)> = Vec::new();
        let mut off = 0usize;
        while comp + off + 4 <= end {
            // SAFETY: inside the readable region checked above.
            let v = unsafe { engine::rd::<u32>(comp + off) };
            if v > 0xFFFF && v != u32::MAX && engine::item_def(v).is_some() && !hits.iter().any(|h| h.1 == v) {
                hits.push((off, v));
            }
            off += 4;
        }
        (hits, kind)
    }


    /// The globals `PICKUP_COMPONENT` reads its component from (the same tables hold every object
    /// component), from the rip-relative operands of its verified code.
    fn ecs_tables(&mut self) -> Option<(usize, usize, usize)> {
        if self.ecs.is_none() {
            let f = self.pickup_comp_fn();
            let read = |(off, op): (usize, [u8; 3])| -> Option<usize> {
                let a = f + off;
                // SAFETY: inside the verified function's code (checked readable when verified; the
                // function is 0x4B bytes long).
                let ok = f != 0 && unsafe { (0..3).all(|i| engine::rd::<u8>(a + i) == op[i]) };
                if !ok {
                    return None;
                }
                let d = unsafe { engine::rd::<i32>(a + 3) };
                Some((a + 7).wrapping_add(d as isize as usize))
            };
            let t = match (read(ECS_COUNT_INSN), read(ECS_ROWS_INSN), read(ECS_POOLS_INSN)) {
                (Some(c), Some(r), Some(p)) => Some((c, r, p)),
                _ => None,
            };
            if t.is_none() {
                viper::log!("collectibles-highlighter v{MOD_VERSION}: object component tables not found; placed weapons are found by model only");
            }
            self.ecs = Some(t);
        }
        self.ecs.flatten()
    }

    /// The weapon a "generic weapon" pickup gives: the `CWeapon` of its object, as the game's own
    /// pickup reward reads it (`Reward_GetWeaponHash`). 0 if the object holds no weapon.
    fn object_weapon(&mut self, obj_addr: usize) -> u32 {
        let Some((count_g, rows_g, pools_g)) = self.ecs_tables() else {
            return 0;
        };
        let readable = |a: usize, n: usize| engine::plausible(a & !7) && sys::query(a).is_some_and(|r| r.readable() && a + n <= r.base + r.size);
        // SAFETY: game globals and records, each checked readable before it is read.
        unsafe {
            let id = engine::entity_id(obj_addr);
            if id & 0x3E_0000 != 0x8_0000 {
                return 0;
            }
            let count = engine::rd::<u32>(count_g) as usize;
            let rows = engine::rd::<usize>(rows_g);
            let pools = engine::rd::<usize>(pools_g);
            if count == 0 || count > 512 || !readable(pools, 16 * (OBJ_COMP_WEAPON + 1)) {
                return 0;
            }
            let row = rows + 2 * (count * (id & 0x1_FFFF) as usize + OBJ_COMP_WEAPON);
            if !readable(row, 2) {
                return 0;
            }
            let slot = engine::rd::<u16>(row);
            let base = engine::rd::<usize>(pools + 16 * OBJ_COMP_WEAPON);
            let stride = engine::rd::<usize>(pools + 16 * OBJ_COMP_WEAPON + 8);
            if slot == 0xFFFF || base == 0 {
                return 0;
            }
            let comp = base + stride * slot as usize;
            if !readable(comp + OBJ_COMP_WEAPON_CWEAPON, 8) {
                return 0;
            }
            let weapon = engine::rd::<usize>(comp + OBJ_COMP_WEAPON_CWEAPON);
            if weapon == 0 || !readable(weapon + CWEAPON_HASH, 4) {
                return 0;
            }
            engine::rd::<u32>(weapon + CWEAPON_HASH)
        }
    }
    /// The item whose world model is `model`: placed weapons name no item in their pickup
    /// component, but the item records give each weapon's model.
    fn model_item(&mut self, model: u64) -> Option<u32> {
        if model == 0 {
            return None;
        }
        let map = self.model_items.get_or_insert_with(build_model_items);
        map.get(&model).map(|e| e.0)
    }

    fn classify(&mut self, g: &Game<'_>, key: EntityKey, obj_addr: usize, model_hash: u64, pos: Vec3) -> Classified {
        if let Some(c) = self.classified.get(&key) {
            return c.clone();
        }
        if self.consumable_kind.is_none() {
            self.consumable_kind = g.item_info(Item::BODY_ARMOR).map(|i| i.kind);
        }
        let (refs, pickup_type) = self.pickup_items(obj_addr);
        let infos: Vec<(usize, ItemInfo)> = refs
            .into_iter()
            .filter_map(|(off, h)| g.item_info(Item::from_hash(h)).map(|i| (off, i)))
            .collect();
        let pick = pick_pickup_item(&infos, &self.offset_hits);
        if let Some(i) = pick {
            *self.offset_hits.entry(infos[i].0).or_insert(0) += 1;
        }
        // The item the pickup's model is the world object of: a weapon placed in the world.
        let by_model = self.model_item(model_hash).and_then(|h| g.item_info(Item::from_hash(h)));
        // The weapon the object itself holds: what a generic weapon pickup gives.
        let by_object = match self.object_weapon(obj_addr) {
            0 => None,
            h => g.item_info(Item::from_hash(h)),
        };
        let chosen = match (pick.map(|i| &infos[i].1), by_model.as_ref()) {
            _ if by_object.as_ref().is_some_and(|w| w.is_weapon) => by_object.as_ref(),
            (_, Some(m)) if m.is_weapon => Some(m),
            (Some(i), _) => Some(i),
            (None, m) => m,
        };
        let c = match chosen {
            Some(info) => {
                let name = info.name.clone().unwrap_or_default();
                let category = classify_item(info.item.hash(), info.is_weapon, info.kind, self.consumable_kind, &name);
                Classified {
                    category,
                    item_hash: info.item.hash(),
                    name: if name.is_empty() { format!("Item {:08X}", info.item.hash()) } else { name },
                }
            }
            None => Classified {
                category: Category::Unidentified,
                item_hash: 0,
                name: String::new(),
            },
        };
        if c.category == Category::Unidentified || self.debug {
            let spot = (model_hash, [pos.x as i32, pos.y as i32, pos.z as i32]);
            let new = self.logged_unidentified.len() < MAX_UNIDENTIFIED_LOGGED && !self.logged_unidentified.contains(&spot);
            if new {
                self.logged_unidentified.push(spot);
            }
            if new || self.debug {
                viper::log!(
                    "collectibles-highlighter v{MOD_VERSION}: {} pickup: model={:#018x} pickup_type={:#010x} item={:#010x} '{}' pos=({:.1}, {:.1}, {:.1})",
                    c.category.label(),
                    model_hash,
                    pickup_type,
                    c.item_hash,
                    c.name,
                    pos.x,
                    pos.y,
                    pos.z
                );
            }
        }
        self.classified.insert(key, c.clone());
        if !self.logged_offsets && self.classified.len() >= 12 {
            self.logged_offsets = true;
            viper::log!(
                "collectibles-highlighter v{MOD_VERSION}: item-hash offsets in pickup components {:?}",
                self.offset_hits
            );
        }
        c
    }

    fn clear_all_blips(&mut self, g: &Game<'_>) {
        let old: Vec<TrackedBlip> = self.blips.values().copied().collect();
        self.blips.clear();
        for tb in old {
            let _ = g.remove_blip(tb.blip);
        }
    }

    fn clear_3d_markers(&mut self) {
        if self.markers_active {
            scene3d::clear();
            self.markers_active = false;
        }
    }

    fn hide_esp_overlay(&mut self, g: &Game<'_>) {
        if self.overlay_visible {
            if let Some(mv) = self.overlay_movie.as_mut() {
                let _ = mv.call(g, "root.setVisible", &[MovieArg::Bool(false)]);
                mv.hide(g);
            }
            self.overlay_visible = false;
            self.last_frame_buf.clear();
        }
    }

    fn clear_all_highlights(&mut self, g: &Game<'_>) {
        self.clear_all_blips(g);
        self.clear_3d_markers();
        self.hide_esp_overlay(g);
    }

    fn ensure_marker_mesh(&mut self, color: usize) -> bool {
        if !scene3d::is_available() || color >= COLOR_COUNT {
            return false;
        }
        if !self.mesh_registered[color] {
            let glb = build_marker_glb(color);
            let slot = MARKER_MESH_SLOT_BASE + color as u32;
            match scene3d::register_glb(slot, &glb) {
                Ok(()) => {
                    self.mesh_registered[color] = true;
                    viper::log!(
                        "collectibles-highlighter: registered {} 3D marker mesh ({} bytes) in slot {}",
                        COLOR_NAMES[color],
                        glb.len(),
                        slot
                    );
                }
                Err(e) => {
                    viper::log!("collectibles-highlighter: failed to register 3D marker mesh: {e}");
                    return false;
                }
            }
        }
        true
    }

    /// Lazily builds the set of all 64-bit vehicle model hashes defined by the game.
    fn vehicle_model_set(&mut self) -> &BTreeSet<u64> {
        self.vehicle_models.get_or_insert_with(|| {
            engine::vehicle_models().into_iter().map(|e| e.hash).collect()
        })
    }

    /// Scans nearby objects and filters to pickups, verified GTA VI loot props (drug packages,
    /// cash props, robbery safes), and named `ITEMDEF_REGISTRY` world items within `self.radius()`,
    /// sorted nearest-first. Strictly excludes vehicles, peds, buildings, vehicle-archetype
    /// objects, and Unidentified (`item_hash == 0`) pickup components mounted inside live vehicles.
    fn scan_pickups(&mut self, g: &Game<'_>) {
        self.detected.clear();
        let Ok(me) = g.player() else {
            return;
        };
        let Ok(my_pos) = me.position() else {
            return;
        };
        let radius = self.radius();

        // Snapshot live vehicle positions once per scan to reject Unidentified vehicle-mounted
        // pickup components (trunk/cargo/vehicle props) without touching identified items.
        let vehicle_positions: Vec<Vec3> = g
            .nearby_vehicles(radius + VEHICLE_FILTER_XY_M)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|v| v.position().ok())
            .collect();

        // Ensure vehicle model hash cache is populated before iterating objects.
        let _ = self.vehicle_model_set();
        let empty_veh_models = BTreeSet::new();

        // `g.objects_near` already returns objects within `radius` sorted nearest-first.
        let mut seen: Vec<EntityKey> = Vec::new();
        for obj in g.objects_near(my_pos, radius) {
            let obj_addr = obj.address();
            let model_hash = obj.model().map(|m| m.hash()).unwrap_or(0);
            let is_pickup = obj.is_pickup().unwrap_or(false);

            // Fast pre-check before touching entity metadata: keep objects that are either
            // (1) a genuine PICKUP_COMPONENT pickup, (2) a verified GTA VI loot prop (drugs,
            // cash, robbery safe), or (3) a world object whose model matches a named game item.
            let known_prop = loot_models::lookup_loot_prop(model_hash);
            let model_item_hash = if !is_pickup && known_prop.is_none() {
                self.model_item(model_hash)
            } else {
                None
            };
            if !is_pickup && known_prop.is_none() && model_item_hash.is_none() {
                continue;
            }

            let (ent_type, ent_id, model_type) = read_entity_meta_cached(obj_addr, &mut self.arch_model_type);
            if !is_valid_pickup_entity_meta(
                ent_type,
                ent_id,
                model_type,
                model_hash,
                self.vehicle_models.as_ref().unwrap_or(&empty_veh_models),
            ) {
                if self.debug {
                    viper::log!(
                        "collectibles-highlighter v{MOD_VERSION}: skipped non-object/vehicle entity: type={ent_type} id={ent_id:#010x} model_type={model_type:?} model={model_hash:#018x}"
                    );
                }
                continue;
            }

            let Ok(pos) = obj.position() else {
                continue;
            };
            let key = (obj_addr, obj.slot());

            let class = if let Some(kp) = known_prop {
                let category = match kp.kind {
                    loot_models::LootPropKind::Drugs
                    | loot_models::LootPropKind::Cash
                    | loot_models::LootPropKind::Safe => Category::Valuables,
                };
                let c = Classified {
                    category,
                    item_hash: (model_hash & 0xFFFF_FFFF) as u32,
                    name: String::from(kp.label),
                };
                self.classified.insert(key, c.clone());
                c
            } else if is_pickup {
                self.classify(g, key, obj_addr, model_hash, pos)
            } else if let Some(ih) = model_item_hash {
                // Non-pickup world object whose model appears in `ITEMDEF_REGISTRY`: memoized per
                // `model_hash` (including negative `None` for Junk/nameless props) so `g.item_info`
                // and `TEXT_GET_STRING` run at most once per unique model per session.
                if self.consumable_kind.is_none() {
                    self.consumable_kind = g.item_info(Item::BODY_ARMOR).map(|i| i.kind);
                }
                let cons_kind = self.consumable_kind;
                let cached = memoize_model_item_class(&mut self.model_item_class, model_hash, || {
                    let info = g.item_info(Item::from_hash(ih))?;
                    let raw_name = info.name.unwrap_or_default();
                    if raw_name.is_empty() {
                        return None;
                    }
                    let category = classify_item(
                        info.item.hash(),
                        info.is_weapon,
                        info.kind,
                        cons_kind,
                        &raw_name,
                    );
                    if matches!(category, Category::Junk | Category::Unidentified) {
                        return None;
                    }
                    Some(Classified {
                        category,
                        item_hash: info.item.hash(),
                        name: raw_name,
                    })
                });
                let Some(c) = cached else {
                    continue;
                };
                self.classified.insert(key, c.clone());
                c
            } else {
                continue;
            };

            seen.push(key);
            if should_exclude_vehicle_coincident(class.category, class.item_hash, pos, &vehicle_positions) {
                if self.debug {
                    viper::log!(
                        "collectibles-highlighter v{MOD_VERSION}: skipped vehicle-coincident Unidentified pickup: model={model_hash:#018x} pos=({:.1}, {:.1}, {:.1})",
                        pos.x,
                        pos.y,
                        pos.z
                    );
                }
                continue;
            }
            if !self.cat_on[class.category.idx()] {
                continue;
            }
            let dist = my_pos.distance(pos);
            let name = if class.name.is_empty() {
                short_item_label(model_hash)
            } else {
                class.name.clone()
            };
            self.detected.push(DetectedItem {
                key,
                model_hash,
                pos,
                distance: dist,
                category: class.category,
                item_hash: class.item_hash,
                name,
            });
            if self.detected.len() >= MAX_LISTED_ITEMS {
                break;
            }
        }
        // Forget classifications of pickups that are gone or out of range.
        self.classified.retain(|k, _| seen.contains(k));

        // Clear focused key if that pickup has been collected or left range.
        if let Some(fk) = self.focused_key {
            if !self.detected.iter().any(|d| d.key == fk) {
                self.focused_key = None;
            }
        }
        self.last_scan_pos = Some(my_pos);
        self.scan_gen = self.scan_gen.wrapping_add(1);
    }

    /// Synchronizes map blips with `self.detected`.
    fn sync_blips(&mut self, g: &Game<'_>) {
        if !self.enabled || !self.show_blips {
            self.clear_all_blips(g);
            return;
        }

        // Determine the set of keys that should have blips (nearest MAX_BLIPS items).
        let target_count = self.detected.len().min(MAX_BLIPS);
        let desired = &self.detected[..target_count];

        // Remove stale blips (collected, out of radius, or vanished from the game).
        let stale_keys: Vec<EntityKey> = self
            .blips
            .iter()
            .filter(|(k, tb)| {
                !g.blip_exists(tb.blip) || !desired.iter().any(|d| d.key == **k)
            })
            .map(|(k, _)| *k)
            .collect();
        for k in stale_keys {
            if let Some(tb) = self.blips.remove(&k) {
                let _ = g.remove_blip(tb.blip);
            }
        }

        // Add blips for newly discovered pickups and update flash state.
        for item in desired {
            let want_flash = self.flash_blips || self.focused_key == Some(item.key);
            let color = self.cat_color[item.category.idx()];
            if let Some(existing) = self.blips.get_mut(&item.key) {
                if existing.color != color {
                    if let Some(old) = color_blip_style(existing.color) {
                        let _ = g.set_blip_style(existing.blip, old, false);
                    }
                    if let Some(new) = color_blip_style(color) {
                        let _ = g.set_blip_style(existing.blip, new, true);
                    }
                    existing.color = color;
                }
                if existing.flashing != want_flash {
                    let _ = g.set_blip_style(existing.blip, BlipType::FLASH, want_flash);
                    existing.flashing = want_flash;
                }
                continue;
            }

            // Respect the game's blip pool headroom.
            if let Some((used, cap)) = g.blip_count() {
                if cap > 8 && used >= cap.saturating_sub(8) {
                    break;
                }
            }

            if let Ok(blip) = g.add_blip(BlipType::OBJECTIVE, item.pos) {
                if let Some(style) = color_blip_style(color) {
                    let _ = g.set_blip_style(blip, style, true);
                }
                if want_flash {
                    let _ = g.set_blip_style(blip, BlipType::FLASH, true);
                }
                let _ = g.set_blip_name(blip, &item.name);
                self.blips.insert(
                    item.key,
                    TrackedBlip {
                        blip,
                        flashing: want_flash,
                        color,
                    },
                );
            }
        }
    }

    /// Submits floating 3D diamond + beacon markers above detected pickups via `scene3d`.
    fn render_3d_markers(&mut self, g: &Game<'_>, now_ms: u64) {
        if !self.enabled || !self.show_markers_3d || self.detected.is_empty() {
            self.clear_3d_markers();
            return;
        }

        // Smooth animation phase without requiring `libm` trig functions:
        // - rotation: 1 full turn every 3.0 seconds
        // - bobbing: smooth parabolic bounce every 1.6 seconds
        let t_spin = ((now_ms % 3000) as f32) / 3000.0;
        let heading = t_spin * core::f32::consts::TAU;

        let t_bob = ((now_ms % 1600) as f32) / 1600.0;
        let u = 2.0 * t_bob - 1.0; // -1..1
        let bob = (1.0 - u * u) * 0.25; // smooth 0.0..0.25 m arch

        let cam = SceneCamera::from_game(g);
        let mut instances: Vec<Instance> = Vec::with_capacity((self.detected.len() * 2).min(MAX_INSTANCES));

        let detected = core::mem::take(&mut self.detected);
        for item in &detected {
            if instances.len() + 2 > MAX_INSTANCES {
                break;
            }
            let color = self.cat_color[item.category.idx()];
            if !self.ensure_marker_mesh(color) {
                continue;
            }
            let is_focused = self.focused_key == Some(item.key);
            // Scale marker gently with distance so far pickups remain easy to spot.
            let dist_scale = (1.0 + item.distance * 0.012).clamp(1.0, 2.8);
            let scale = if is_focused { dist_scale * 1.35 } else { dist_scale };
            let marker_pos = Vec3::new(item.pos.x, item.pos.y, item.pos.z + 0.85 + bob);

            instances.push(
                Instance::new(MARKER_MESH_SLOT_BASE + color as u32, marker_pos, scale).with_heading(heading),
            );
            instances.push(Instance::ground_shadow(
                Vec3::new(item.pos.x, item.pos.y, item.pos.z + 0.03),
                0.45 * scale.min(1.5),
            ));
        }

        self.detected = detected;
        scene3d::submit(&cam, &instances);
        self.markers_active = !instances.is_empty();
    }

    /// Projects nearby detected items from 3D world space onto the universal Scaleform Hover Text
    /// ESP overlay (`movie/esp_labels.gfx`). Works on Darner, LARP, VODKA, and VIctory.
    fn render_esp_labels(&mut self, g: &Game<'_>) {
        if !self.enabled || !self.show_esp_labels || self.detected.is_empty() {
            self.hide_esp_overlay(g);
            return;
        }

        if self.overlay_movie.is_none() {
            if self.overlay_load_failed {
                return;
            }
            match g.load_movie(ESP_LABELS_GFX) {
                Ok(mv) => {
                    self.overlay_movie = Some(mv);
                    self.overlay_visible = false;
                }
                Err(e) => {
                    self.overlay_load_failed = true;
                    viper::log!("collectibles-highlighter v{MOD_VERSION}: failed to load esp_labels.gfx: {e}");
                    return;
                }
            }
        }

        let max_esp_dist = self.esp_max_dist().min(self.radius());

        let Some(mv) = self.overlay_movie.as_mut() else {
            return;
        };
        if !mv.ready(g) {
            return;
        }
        if !self.overlay_visible {
            if mv.show(g).is_err() {
                return;
            }
            let _ = mv.call(g, "root.setVisible", &[MovieArg::Bool(true)]);
            self.overlay_visible = true;
        }

        let view = g.rendered_camera();
        let [right, fwd, up] = math::basis_of(view.rotation);
        let fov_deg = if view.fov.is_finite() && view.fov > 1.0 && view.fov < 170.0 {
            view.fov
        } else {
            50.0
        };

        // Compute tan(fov_v / 2) using viper_rt::math::forward (which returns (-sin, cos, 0)).
        let half_fov_rad = (fov_deg * 0.5).to_radians();
        let f_vec = math::forward(half_fov_rad);
        let tan_half_v = if f_vec.y.abs() > 1e-4 {
            (-f_vec.x / f_vec.y).abs()
        } else {
            0.4663 // tan(25 deg) fallback
        };

        // SAFETY: called inside the game hook.
        let (ui_w, ui_h) = unsafe { ui::ui_size() }.unwrap_or((1920.0, 1080.0));
        let (ui_w, ui_h) = if ui_w.is_finite() && ui_h.is_finite() && ui_w >= 320.0 && ui_h >= 240.0
        {
            (ui_w, ui_h)
        } else {
            (1920.0, 1080.0)
        };
        let aspect = ui_w / ui_h;
        let tan_half_h = tan_half_v * aspect;
        let ui_scale = (ui_h / 1080.0).clamp(0.5, 3.0);

        self.frame_buf.clear();
        let mut count = 0usize;

        for item in &self.detected {
            if count >= MAX_LISTED_ITEMS {
                break;
            }
            if item.distance > max_esp_dist {
                continue;
            }
            let world_pos = Vec3::new(item.pos.x, item.pos.y, item.pos.z + ESP_HOVER_Z_OFFSET);
            let Some((sx, sy, depth)) = project_world_to_screen(
                world_pos,
                view.position,
                right,
                fwd,
                up,
                tan_half_h,
                tan_half_v,
                ui_w,
                ui_h,
            ) else {
                continue;
            };

            let is_focused = self.focused_key == Some(item.key);
            let base_scale = (24.0 / (depth + 16.0)).clamp(0.62, 1.18);
            let dist_scale = if is_focused { base_scale * 1.15 } else { base_scale };
            let sc_pct = ((dist_scale * ui_scale) * 100.0) as i32;
            let color = self.cat_color[item.category.idx()].min(COLOR_COUNT - 1);

            if count > 0 {
                self.frame_buf.push('\n');
            }
            let _ = write!(self.frame_buf, "{color}\t{sx}\t{sy}\t{sc_pct}\t");
            write_esp_label(
                &mut self.frame_buf,
                &item.name,
                item.distance,
                self.show_esp_distance,
                is_focused,
            );
            count += 1;
        }

        if esp_frame_changed(&self.frame_buf, &mut self.last_frame_buf) {
            let _ = mv.call(g, "root.setFrame", &[MovieArg::Str(&self.frame_buf)]);
        }
    }

    fn tick(&mut self, g: &Game<'_>) {
        let now = g.now_ms();
        if !self.enabled {
            self.clear_all_highlights(g);
            return;
        }

        if self.auto_scan {
            let elapsed = now.saturating_sub(self.last_scan_ms);
            let interval = if self.last_scan_ms == 0 {
                0
            } else if let Ok(pos) = g.player().and_then(|p| p.position()) {
                adaptive_scan_interval_ms(self.last_scan_pos, pos, elapsed)
            } else {
                AUTO_SCAN_IDLE_MS
            };
            if self.last_scan_ms == 0 || elapsed >= interval {
                self.scan_pickups(g);
                self.sync_blips(g);
                self.last_scan_ms = now;
                if self.debug {
                    self.log_shown();
                }
            }
        }

        self.render_esp_labels(g);
        self.render_3d_markers(g, now);
    }

    /// Debug: what is shown, one line per item, whenever the set changes.
    fn log_shown(&mut self) {
        let mut sig: u64 = self.detected.len() as u64;
        for d in &self.detected {
            sig = sig.wrapping_mul(31).wrapping_add(d.key.0 as u64 ^ ((d.category as u64) << 56));
        }
        sig ^= self.cat_on.iter().fold(0u64, |a, &b| a << 1 | b as u64) << 48;
        if sig == self.shown_sig {
            return;
        }
        self.shown_sig = sig;
        viper::log!("collectibles-highlighter: SHOWN {} item(s), categories on {:?}", self.detected.len(), self.cat_on);
        for d in &self.detected {
            viper::log!(
                "collectibles-highlighter: SHOWN '{}' [{}] colour={} blip={} model={:#018x} pos=({:.1}, {:.1}, {:.1})",
                d.name,
                d.category.label(),
                COLOR_NAMES[self.cat_color[d.category.idx()]],
                self.blips.get(&d.key).map(|b| COLOR_NAMES[b.color]).unwrap_or("none"),
                d.model_hash,
                d.pos.x,
                d.pos.y,
                d.pos.z
            );
        }
    }

    fn force_rescan(&mut self, g: &Game<'_>) {
        self.scan_pickups(g);
        self.sync_blips(g);
        let now = g.now_ms();
        self.last_scan_ms = now;
        self.render_esp_labels(g);
        self.render_3d_markers(g, now);
    }
}

/// Reads RAGE `CEntity::m_Type` (`entity::TYPE`), ECS `entity::ID`, and the archetype's
/// `MODEL_TYPE` low 3 bits from a live entity address, memoizing `arch -> Option<u8>` so
/// `sys::query` (`VirtualQuery`) runs at most once per unique archetype pointer per session.
fn read_entity_meta_cached(
    obj_addr: usize,
    arch_cache: &mut BTreeMap<usize, Option<u8>>,
) -> (u8, u32, Option<u8>) {
    // SAFETY: `obj_addr` is a live entity from `Pool::Objects`; each unique archetype pointer is
    // checked plausible & readable once via `sys::query` and cached for the session.
    unsafe {
        let ent_type = engine::entity_type(obj_addr);
        let ent_id = engine::entity_id(obj_addr);
        let arch = engine::rd::<usize>(obj_addr + g_layout::entity::ARCHETYPE);
        let model_type = if let Some(&cached) = arch_cache.get(&arch) {
            cached
        } else {
            let mt = if engine::plausible(arch)
                && sys::query(arch + g_layout::archetype::MODEL_TYPE)
                    .is_some_and(|r| r.readable() && arch + g_layout::archetype::MODEL_TYPE < r.base + r.size)
            {
                Some(
                    engine::rd::<u8>(arch + g_layout::archetype::MODEL_TYPE)
                        & g_layout::archetype::MODEL_TYPE_MASK,
                )
            } else {
                None
            };
            arch_cache.insert(arch, mt);
            mt
        };
        (ent_type, ent_id, model_type)
    }
}

/// Per-model memoization helper for non-pickup `ITEMDEF_REGISTRY` world objects: caches both
/// positive (`Some`) and negative (`None`, e.g. Junk / nameless) classifications so `compute` runs
/// at most once per unique `model_hash` per session.
fn memoize_model_item_class<F>(
    cache: &mut BTreeMap<u64, Option<Classified>>,
    model_hash: u64,
    compute: F,
) -> Option<Classified>
where
    F: FnOnce() -> Option<Classified>,
{
    if let Some(entry) = cache.get(&model_hash) {
        return entry.clone();
    }
    let val = compute();
    cache.insert(model_hash, val.clone());
    val
}

/// Adaptive auto-scan cadence: `500 ms` while moving fast / driving (`> 5 m/s`), `1500 ms` while
/// stationary or walking.
fn adaptive_scan_interval_ms(prev_pos: Option<Vec3>, cur_pos: Vec3, elapsed_ms: u64) -> u64 {
    let Some(prev) = prev_pos else {
        return AUTO_SCAN_FAST_MS;
    };
    if elapsed_ms == 0 {
        return AUTO_SCAN_IDLE_MS;
    }
    let dist = prev.distance(cur_pos);
    let speed_mps = dist / (elapsed_ms as f32 * 0.001);
    if speed_mps > FAST_MOVE_SPEED_MPS {
        AUTO_SCAN_FAST_MS
    } else {
        AUTO_SCAN_IDLE_MS
    }
}

/// Dirty-check for `render_esp_labels`: returns `true` and updates `last` only when `cur != last`,
/// avoiding redundant Scaleform AS3 `root.setFrame` calls when the frame is unchanged.
fn esp_frame_changed(cur: &str, last: &mut String) -> bool {
    if cur == last.as_str() {
        return false;
    }
    last.clear();
    last.push_str(cur);
    true
}

/// Strict RAGE entity/archetype filter: only genuine `CObject` entities (`entity_type::OBJECT` +
/// ECS `OBJECT` id) whose archetype is NOT a vehicle or ped and whose model hash is NOT in the
/// game's vehicle catalog may be treated as world pickups/collectibles.
fn is_valid_pickup_entity_meta(
    entity_type: u8,
    entity_id: u32,
    model_type: Option<u8>,
    model_hash: u64,
    vehicle_models: &BTreeSet<u64>,
) -> bool {
    if (entity_type & ENTITY_TYPE_MASK) != g_layout::entity_type::OBJECT {
        return false;
    }
    if (entity_id & ECS_TYPE_MASK) != ECS_TYPE_OBJECT {
        return false;
    }
    if matches!(
        model_type,
        Some(g_layout::archetype::TYPE_VEHICLE) | Some(g_layout::archetype::TYPE_PED)
    ) {
        return false;
    }
    if model_hash != 0 && vehicle_models.contains(&model_hash) {
        return false;
    }
    true
}

/// Returns `true` if `pos` sits within a live vehicle's horizontal + vertical footprint.
fn is_inside_vehicle_footprint(pos: Vec3, vehicle_positions: &[Vec3]) -> bool {
    let max_xy_sq = VEHICLE_FILTER_XY_M * VEHICLE_FILTER_XY_M;
    for &vp in vehicle_positions {
        let dx = pos.x - vp.x;
        let dy = pos.y - vp.y;
        let dz = (pos.z - vp.z).abs();
        if dx * dx + dy * dy <= max_xy_sq && dz <= VEHICLE_FILTER_Z_M {
            return true;
        }
    }
    false
}

/// Excludes `Unidentified` (`item_hash == 0`) pickup components mounted inside/on a live vehicle
/// (e.g. trunk/cargo/detachable-part props), while keeping genuine identified items (`item_hash != 0`)
/// even when dropped next to a car.
fn should_exclude_vehicle_coincident(
    category: Category,
    item_hash: u32,
    pos: Vec3,
    vehicle_positions: &[Vec3],
) -> bool {
    category == Category::Unidentified
        && item_hash == 0
        && is_inside_vehicle_footprint(pos, vehicle_positions)
}

/// World model hash -> item hash for every item record that names a model (weapons: the model a
/// placed weapon has). Empty if the registry can't be read.
fn build_model_items() -> BTreeMap<u64, (u32, bool)> {
    let mut map = BTreeMap::new();
    // SAFETY: the registry global is pinned by verified sites (`ITEMDEF_FIND`); the entry array is
    // checked readable before any record is read.
    unsafe {
        let reg = engine::rd::<usize>(game_addr(g_layout::ITEMDEF_REGISTRY));
        if reg == 0 || !sys::query(reg).is_some_and(|r| r.readable()) {
            return map;
        }
        let entries = engine::rd::<usize>(reg + g_layout::ITEMDEF_ENTRIES);
        let count = engine::rd::<u16>(reg + g_layout::ITEMDEF_COUNT) as usize;
        let len = count * g_layout::ITEMDEF_ENTRY_SIZE;
        if entries == 0 || !sys::query(entries).is_some_and(|r| r.readable() && entries + len <= r.base + r.size) {
            return map;
        }
        for i in 0..count {
            let rec = entries + i * g_layout::ITEMDEF_ENTRY_SIZE + g_layout::ITEMDEF_ENTRY_REC;
            let model = engine::rd::<u64>(rec + ITEMDEF_REC_MODEL);
            if model > u32::MAX as u64 {
                // Several records can share a model: a weapon among them wins, else the first.
                let hash = engine::rd::<u32>(rec + g_layout::ITEMDEF_REC_HASH);
                let weapon = engine::rd::<u32>(rec + g_layout::ITEMDEF_REC_TYPE) == g_layout::ITEM_TYPE_WEAPON;
                let e = map.entry(model).or_insert((hash, weapon));
                if weapon && !e.1 {
                    *e = (hash, weapon);
                }
            }
        }
        viper::log!("collectibles-highlighter v{MOD_VERSION}: {} item models from {count} item records", map.len());
    }
    map
}

fn category_description(c: Category) -> &'static str {
    match c {
        Category::Weapons => "Guns, melee weapons, ammo and explosives lying in the world",
        Category::Collectibles => "Collectible items (cards, figurines, relics, souvenirs...)",
        Category::Consumables => "Food, drinks, alcohol, snacks, armour, medkits and normal smokes (cigarettes, cigars, vapes)",
        Category::Reading => "Magazines, books, comics and notes",
        Category::Valuables => "Drugs, joints, drug packs/bricks, cash, bills, safes, jewelry and high-value loot",
        Category::Junk => "Everyday props the game lets you pick up (balls, tools, bottles...). Off by default",
        Category::Unidentified => "Pickups the game names no item for (logged to the mod's log with model and position)",
    }
}

/// Projects a 3D world point onto 2D Scaleform UI coordinates `(sx, sy, depth_m)`.
/// Returns `None` if the point is behind the camera or outside the padded screen frustum.
#[allow(clippy::too_many_arguments)]
fn project_world_to_screen(
    world_pos: Vec3,
    cam_pos: Vec3,
    right: Vec3,
    fwd: Vec3,
    up: Vec3,
    tan_half_h: f32,
    tan_half_v: f32,
    ui_w: f32,
    ui_h: f32,
) -> Option<(i32, i32, f32)> {
    let d = world_pos - cam_pos;
    let depth = d.dot(fwd);
    if !depth.is_finite() || depth <= 0.35 {
        return None;
    }
    let ndc_x = d.dot(right) / (depth * tan_half_h);
    let ndc_y = d.dot(up) / (depth * tan_half_v);
    if !ndc_x.is_finite()
        || !ndc_y.is_finite()
        || ndc_x < -1.04
        || ndc_x > 1.04
        || ndc_y < -1.04
        || ndc_y > 1.04
    {
        return None;
    }
    let sx = ((0.5 + 0.5 * ndc_x) * ui_w) as i32;
    let sy = ((0.5 - 0.5 * ndc_y) * ui_h) as i32;
    Some((sx, sy, depth))
}

/// Writes a compact, wire-safe 3D hover text label (e.g. `Gold Necklace (12m)`) directly into
/// `out` with zero intermediate `String` heap allocations.
fn write_esp_label(out: &mut String, name: &str, dist_m: f32, show_dist: bool, focused: bool) {
    let start_len = out.len();
    if focused {
        out.push_str("* ");
    }
    let mut chars_kept = 0usize;
    let mut truncated = false;
    for ch in name.chars() {
        // Strip control characters and wire delimiters (`\t`, `\n`, `\r`) and non-ASCII glyphs
        // outside the embedded DejaVu Sans Bold ASCII range (`0x20..=0x7E`).
        let mapped = match ch {
            '\t' | '\n' | '\r' => ' ',
            ' '..='~' => ch,
            _ => continue,
        };
        if chars_kept >= MAX_ESP_NAME_CHARS {
            truncated = true;
            break;
        }
        out.push(mapped);
        chars_kept += 1;
    }
    // Trim trailing ASCII spaces written from `name`.
    while out.len() > start_len && out.as_bytes()[out.len() - 1] == b' ' {
        out.pop();
    }
    if truncated {
        out.push_str("...");
    }
    let written = &out[start_len..];
    if written.is_empty() || written == "*" {
        out.push_str("Item");
    }
    if show_dist {
        let d = if dist_m.is_finite() && dist_m >= 0.0 {
            (dist_m + 0.5) as u32
        } else {
            0
        };
        let _ = write!(out, " ({d}m)");
    }
}

/// Formats a compact, wire-safe 3D hover text label (e.g. `Gold Necklace (12m)`).
#[cfg(test)]
fn format_esp_label(name: &str, dist_m: f32, show_dist: bool, focused: bool) -> String {
    let mut out = String::with_capacity(name.len().min(MAX_ESP_NAME_CHARS) + 12);
    write_esp_label(&mut out, name, dist_m, show_dist, focused);
    out
}

fn short_item_label(model_hash: u64) -> String {
    if model_hash == 0 {
        String::from("Collectible / Pickup")
    } else {
        format!("Pickup {:08X}", (model_hash & 0xFFFF_FFFF) as u32)
    }
}

fn waypoint_nearest(g: &Game<'_>, st: &mut State) -> Result<()> {
    st.force_rescan(g);
    let Some(item) = st.detected.first().cloned() else {
        let _ = g.notify(&format!("No pickups found within {:.0} m", st.radius()));
        return Ok(());
    };
    g.set_waypoint(item.pos)?;
    st.focused_key = Some(item.key);
    st.sync_blips(g);
    let _ = g.notify(&format!("Waypoint set: {} ({:.0} m)", item.name, item.distance));
    Ok(())
}

struct HighlighterMenu {
    state: Rc<RefCell<State>>,
}

impl HighlighterMenu {
    fn build_main(&self, g: &Game<'_>) -> Page {
        let mut st = self.state.borrow_mut();
        if st.enabled && st.last_scan_ms == 0 {
            st.force_rescan(g);
        }
        st.last_menu_refresh_ms = g.now_ms();
        st.menu_scan_gen = st.scan_gen;
        st.menu_items = st.detected.clone();

        let radius_m = st.radius();
        let esp_dist_m = st.esp_max_dist();
        let count = st.menu_items.len();
        let scene3d_ok = scene3d::is_available();

        let mut rows = Vec::with_capacity(ROW_ITEMS_START + count.max(1));
        rows.push(
            Row::toggle("Highlighting Enabled", st.enabled)
                .description("Master switch for item scanning, 3D Hover Text ESP, blips, and 3D beacons"),
        );
        rows.push(
            Row::toggle("Auto-Scan Nearby", st.auto_scan)
                .detail(if st.auto_scan { "0.5s / 1.5s" } else { "manual" })
                .description("Automatically scan nearby items (0.5 s while driving, 1.5 s while walking/idle)"),
        );
        rows.push(
            Row::toggle("3D Hover Text ESP", st.show_esp_labels)
                .description("Float small, readable item names + distance above nearby items in 3D space (works on all runtimes)"),
        );
        rows.push(
            Row::action("Hover Text Range")
                .detail(format!("{esp_dist_m:.0} m"))
                .description("Max distance for 3D hover text labels: 40 m -> 60 m -> 80 m -> 120 m -> 250 m"),
        );
        rows.push(
            Row::toggle("Show Distance in Text", st.show_esp_distance)
                .description("Append distance in metres to each 3D hover label, e.g. Gold Necklace (12m)"),
        );
        rows.push(
            Row::action("Scan Radius")
                .detail(format!("{radius_m:.0} m"))
                .description("Cycle overall detection radius: 50 m -> 100 m -> 250 m -> 500 m"),
        );
        rows.push(
            Row::toggle("Minimap Blips", st.show_blips)
                .description("Optional: place colored blips (by category) on the minimap and pause map"),
        );
        rows.push(
            Row::toggle("3D Diamond Beacons", st.show_markers_3d && scene3d_ok)
                .detail(if scene3d_ok { "" } else { "VIctory only" })
                .description("Draw spinning 3D diamond beacons above nearby pickups (VIctory scene3d)"),
        );
        rows.push(
            Row::toggle("Flashing Blips", st.flash_blips)
                .description("Make all highlighted collectible blips pulse on the minimap"),
        );
        rows.push(
            Row::action("Rescan Now")
                .detail(format!("{count} found"))
                .description("Immediately refresh the nearby pickup and collectible scan"),
        );
        rows.push(
            Row::action("Waypoint to Nearest")
                .detail(
                    st.menu_items
                        .first()
                        .map(|it| format!("{:.0} m", it.distance))
                        .unwrap_or_else(|| String::from("none")),
                )
                .description("Set the map GPS route to the closest detected pickup"),
        );
        let on_count = st.cat_on.iter().filter(|&&b| b).count();
        rows.push(
            Row::submenu("Categories & Colors")
                .detail(format!("{on_count}/{CATEGORY_COUNT} on"))
                .description("Turn each kind of item on or off and pick its ESP / blip / marker color"),
        );
        rows.push(
            Row::toggle("Auto-Load on Startup", st.auto_load)
                .description("Restore saved toggles, ranges, and category filters automatically on startup"),
        );
        rows.push(
            Row::action("Save Settings Now")
                .detail("auto-saved")
                .description("Toggles auto-save to settings.toml & store.txt; press to force-save immediately"),
        );
        rows.push(
            Row::toggle("Debug Logging", st.debug)
                .description("Write detailed item classification and filter logs to viper-collectibles-highlighter.log"),
        );
        rows.push(
            Row::action("Version")
                .detail(format!("v{MOD_VERSION}"))
                .description("Currently loaded Collectibles Highlighter / Item ESP build version"),
        );

        if st.menu_items.is_empty() {
            rows.push(
                Row::action(format!("No pickups within {radius_m:.0} m"))
                    .description("Increase Scan Radius or explore the area to find collectibles"),
            );
        } else {
            for (idx, item) in st.menu_items.iter().enumerate() {
                let focus_tag = if st.focused_key == Some(item.key) { " *" } else { "" };
                rows.push(
                    Row::submenu(format!(
                        "#{} {}{}",
                        idx + 1,
                        item.name.clone(),
                        focus_tag
                    ))
                    .detail(format!(
                        "{} · {:.0} m",
                        COLOR_NAMES[st.cat_color[item.category.idx()]],
                        item.distance
                    ))
                    .description(format!(
                        "Coords ({:.1}, {:.1}, {:.1}) — select to Teleport or Set Waypoint",
                        item.pos.x, item.pos.y, item.pos.z
                    )),
                );
            }
        }

        let title = format!("Collectibles ({count} in {radius_m:.0}m)");
        Page::new(PAGE_MAIN, title, rows)
    }

    fn build_item_page(&self, item: &DetectedItem) -> Page {
        let rows = alloc::vec![
            Row::action("Teleport to Item")
                .detail(format!("{:.0} m", item.distance))
                .description("Warp directly above this pickup/collectible"),
            Row::action("Set Map Waypoint")
                .description("Place a GPS waypoint on this pickup/collectible"),
            Row::action("Focus / Pulse Blip")
                .description("Enlarge its 3D marker, pulse its minimap blip, and set waypoint"),
            Row::action("Log Coordinates")
                .detail(format!("{:.0}, {:.0}, {:.0}", item.pos.x, item.pos.y, item.pos.z))
                .description("Write this item's model hash and coordinates to viper.log"),
        ];
        Page::new(
            PAGE_ITEM,
            format!("{} ({:.0} m)", item.name.clone(), item.distance),
            rows,
        )
    }

    fn build_cats_page(&self) -> Page {
        let st = self.state.borrow();
        let mut rows = Vec::with_capacity(CATEGORY_COUNT * 2);
        for c in CATEGORIES {
            let n = st.classified.values().filter(|x| x.category == c).count();
            rows.push(
                Row::toggle(c.label(), st.cat_on[c.idx()])
                    .detail(format!("{n} nearby"))
                    .description(category_description(c)),
            );
            rows.push(
                Row::action(format!("   {} color", c.label()))
                    .detail(COLOR_NAMES[st.cat_color[c.idx()]])
                    .description("Cycle the blip and 3D marker color: Red, Yellow, Green, Blue, Pink, White (no white map pip: plain pip)"),
            );
        }
        Page::new(PAGE_CATS, "Categories & Colors", rows)
    }

    fn refresh_cats(&self, menu: &mut Menu) {
        let refreshed = self.build_cats_page();
        if let Some(p) = menu.page_mut() {
            if p.id == PAGE_CATS {
                p.set_rows(refreshed.rows);
            }
        }
    }

    fn refresh_main(&self, g: &Game<'_>, menu: &mut Menu) {
        let refreshed = self.build_main(g);
        if let Some(p) = menu.page_mut() {
            if p.id == PAGE_MAIN {
                p.title = refreshed.title;
                p.set_rows(refreshed.rows);
            }
        }
    }
}

impl MenuHandler for HighlighterMenu {
    fn open(&mut self, g: &Game<'_>) -> Result<Page> {
        Ok(self.build_main(g))
    }

    fn tick(&mut self, g: &Game<'_>, menu: &mut Menu) {
        let now = g.now_ms();
        let should_refresh = {
            let st = self.state.borrow();
            st.scan_gen != st.menu_scan_gen
                && now.saturating_sub(st.last_menu_refresh_ms) >= MENU_REFRESH_MS
        };
        if !should_refresh {
            return;
        }
        let on_main = menu.page().is_some_and(|p| p.id == PAGE_MAIN);
        if on_main {
            self.refresh_main(g, menu);
        } else {
            let mut st = self.state.borrow_mut();
            st.last_menu_refresh_ms = now;
            st.menu_scan_gen = st.scan_gen;
        }
    }

    fn event(&mut self, g: &Game<'_>, menu: &mut Menu, event: Event) -> Result<()> {
        match event {
            Event::Toggled {
                page: PAGE_MAIN,
                row: ROW_TOGGLE,
                on,
            } => {
                {
                    let mut st = self.state.borrow_mut();
                    st.enabled = on;
                    st.save_settings(g);
                    if on {
                        st.force_rescan(g);
                    } else {
                        st.clear_all_highlights(g);
                    }
                }
                let _ = g.notify(if on {
                    "Collectibles ESP: ON"
                } else {
                    "Collectibles ESP: OFF"
                });
                self.refresh_main(g, menu);
            }
            Event::Toggled {
                page: PAGE_MAIN,
                row: ROW_AUTO_SCAN,
                on,
            } => {
                {
                    let mut st = self.state.borrow_mut();
                    st.auto_scan = on;
                    st.save_settings(g);
                    if on && st.enabled {
                        st.force_rescan(g);
                    }
                }
                let _ = g.notify(if on {
                    "Auto-Scan Nearby: ON (0.5s driving / 1.5s idle)"
                } else {
                    "Auto-Scan Nearby: OFF (manual scan)"
                });
                self.refresh_main(g, menu);
            }
            Event::Toggled {
                page: PAGE_MAIN,
                row: ROW_ESP_LABELS,
                on,
            } => {
                {
                    let mut st = self.state.borrow_mut();
                    st.show_esp_labels = on;
                    st.save_settings(g);
                    if on && st.enabled {
                        st.render_esp_labels(g);
                    } else {
                        st.hide_esp_overlay(g);
                    }
                }
                let _ = g.notify(if on {
                    "3D Hover Text ESP: ON"
                } else {
                    "3D Hover Text ESP: OFF"
                });
                self.refresh_main(g, menu);
            }
            Event::Selected {
                page: PAGE_MAIN,
                row: ROW_ESP_DIST,
            } => {
                let new_d = {
                    let mut st = self.state.borrow_mut();
                    st.esp_dist_idx = (st.esp_dist_idx + 1) % ESP_DIST_PRESETS.len();
                    st.save_settings(g);
                    if st.enabled && st.show_esp_labels {
                        st.render_esp_labels(g);
                    }
                    st.esp_max_dist()
                };
                let _ = g.notify(&format!("3D Hover Text range: {new_d:.0} m"));
                self.refresh_main(g, menu);
            }
            Event::Toggled {
                page: PAGE_MAIN,
                row: ROW_ESP_SHOW_DIST,
                on,
            } => {
                {
                    let mut st = self.state.borrow_mut();
                    st.show_esp_distance = on;
                    st.save_settings(g);
                    if st.enabled && st.show_esp_labels {
                        st.render_esp_labels(g);
                    }
                }
                self.refresh_main(g, menu);
            }
            Event::Selected {
                page: PAGE_MAIN,
                row: ROW_RADIUS,
            } => {
                let new_r = {
                    let mut st = self.state.borrow_mut();
                    st.radius_idx = (st.radius_idx + 1) % RADIUS_PRESETS.len();
                    st.save_settings(g);
                    st.force_rescan(g);
                    st.radius()
                };
                let _ = g.notify(&format!("Collectibles scan radius: {new_r:.0} m"));
                self.refresh_main(g, menu);
            }
            Event::Toggled {
                page: PAGE_MAIN,
                row: ROW_BLIPS,
                on,
            } => {
                {
                    let mut st = self.state.borrow_mut();
                    st.show_blips = on;
                    st.save_settings(g);
                    st.sync_blips(g);
                }
                let _ = g.notify(if on {
                    "Collectibles minimap blips: ON"
                } else {
                    "Collectibles minimap blips: OFF"
                });
                self.refresh_main(g, menu);
            }
            Event::Toggled {
                page: PAGE_MAIN,
                row: ROW_MARKERS_3D,
                on,
            } => {
                if !scene3d::is_available() {
                    let _ = g.notify("3D world markers require VIctory scene3d support");
                } else {
                    let mut st = self.state.borrow_mut();
                    st.show_markers_3d = on;
                    st.save_settings(g);
                    if on {
                        let now = g.now_ms();
                        st.render_3d_markers(g, now);
                    } else {
                        st.clear_3d_markers();
                    }
                    let _ = g.notify(if on {
                        "3D world markers: ON"
                    } else {
                        "3D world markers: OFF"
                    });
                }
                self.refresh_main(g, menu);
            }
            Event::Toggled {
                page: PAGE_MAIN,
                row: ROW_FLASH,
                on,
            } => {
                {
                    let mut st = self.state.borrow_mut();
                    st.flash_blips = on;
                    st.save_settings(g);
                    st.sync_blips(g);
                }
                self.refresh_main(g, menu);
            }
            Event::Selected {
                page: PAGE_MAIN,
                row: ROW_RESCAN,
            } => {
                let (count, rad) = {
                    let mut st = self.state.borrow_mut();
                    st.force_rescan(g);
                    (st.detected.len(), st.radius())
                };
                let _ = g.notify(&format!("Found {count} pickup(s) within {rad:.0} m"));
                self.refresh_main(g, menu);
            }
            Event::Selected {
                page: PAGE_MAIN,
                row: ROW_WAYPOINT_NEAREST,
            } => {
                let mut st = self.state.borrow_mut();
                let _ = waypoint_nearest(g, &mut st);
            }
            Event::Selected {
                page: PAGE_MAIN,
                row: ROW_CATEGORIES,
            } => {
                menu.push(self.build_cats_page());
            }
            Event::Toggled {
                page: PAGE_MAIN,
                row: ROW_AUTO_LOAD,
                on,
            } => {
                {
                    let mut st = self.state.borrow_mut();
                    st.auto_load = on;
                    st.save_settings(g);
                }
                let _ = g.notify(if on {
                    "Auto-Load settings on startup: ON"
                } else {
                    "Auto-Load settings on startup: OFF"
                });
                self.refresh_main(g, menu);
            }
            Event::Selected {
                page: PAGE_MAIN,
                row: ROW_SAVE_SETTINGS,
            } => {
                {
                    let st = self.state.borrow();
                    st.save_settings(g);
                }
                let _ = g.notify(&format!("Saved Collectibles Highlighter v{MOD_VERSION} settings"));
            }
            Event::Toggled {
                page: PAGE_MAIN,
                row: ROW_DEBUG,
                on,
            } => {
                {
                    let mut st = self.state.borrow_mut();
                    st.debug = on;
                    st.save_settings(g);
                }
                let _ = g.notify(if on {
                    "Debug logging: ON"
                } else {
                    "Debug logging: OFF"
                });
                self.refresh_main(g, menu);
            }
            Event::Selected {
                page: PAGE_MAIN,
                row: ROW_VERSION,
            } => {
                let _ = g.notify(&format!("Collectibles Highlighter v{MOD_VERSION}"));
            }
            Event::Toggled {
                page: PAGE_CATS,
                row,
                on,
            } if row / 2 < CATEGORY_COUNT => {
                let c = CATEGORIES[row / 2];
                {
                    let mut st = self.state.borrow_mut();
                    st.cat_on[c.idx()] = on;
                    st.save_settings(g);
                    if st.enabled {
                        st.force_rescan(g);
                    }
                }
                let _ = g.notify(&format!("{}: {}", c.label(), if on { "ON" } else { "OFF" }));
                self.refresh_cats(menu);
            }
            Event::Selected {
                page: PAGE_CATS,
                row,
            } if row / 2 < CATEGORY_COUNT && row % 2 == 1 => {
                let c = CATEGORIES[row / 2];
                let color = {
                    let mut st = self.state.borrow_mut();
                    let i = c.idx();
                    st.cat_color[i] = (st.cat_color[i] + 1) % COLOR_COUNT;
                    st.save_settings(g);
                    if st.enabled {
                        st.force_rescan(g);
                    }
                    st.cat_color[i]
                };
                let _ = g.notify(&format!("{} color: {}", c.label(), COLOR_NAMES[color]));
                self.refresh_cats(menu);
            }
            Event::Selected {
                page: PAGE_MAIN,
                row,
            } if row >= ROW_ITEMS_START => {
                let item_opt = self
                    .state
                    .borrow()
                    .menu_items
                    .get(row - ROW_ITEMS_START)
                    .cloned();
                if let Some(item) = item_opt {
                    self.state.borrow_mut().open_item = Some(item.clone());
                    menu.push(self.build_item_page(&item));
                }
            }
            Event::Selected {
                page: PAGE_ITEM,
                row: ITEM_ROW_TELEPORT,
            } => {
                let item_opt = self.state.borrow().open_item.clone();
                if let Some(item) = item_opt {
                    let target = Vec3::new(item.pos.x, item.pos.y, item.pos.z + 1.0);
                    if let Ok(me) = g.player() {
                        me.teleport(target)?;
                        let _ = g.notify(&format!(
                            "Teleported to {}",
                            item.name.clone()
                        ));
                    }
                    menu.close();
                }
            }
            Event::Selected {
                page: PAGE_ITEM,
                row: ITEM_ROW_WAYPOINT,
            } => {
                let item_opt = self.state.borrow().open_item.clone();
                if let Some(item) = item_opt {
                    g.set_waypoint(item.pos)?;
                    let _ = g.notify(&format!(
                        "Waypoint set to {} ({:.0} m)",
                        item.name.clone(),
                        item.distance
                    ));
                }
            }
            Event::Selected {
                page: PAGE_ITEM,
                row: ITEM_ROW_FOCUS,
            } => {
                let item_opt = self.state.borrow().open_item.clone();
                if let Some(item) = item_opt {
                    {
                        let mut st = self.state.borrow_mut();
                        st.focused_key = Some(item.key);
                        st.sync_blips(g);
                    }
                    let _ = g.set_waypoint(item.pos);
                    let _ = g.notify(&format!(
                        "Focused {} — pulsing on minimap",
                        item.name.clone()
                    ));
                }
            }
            Event::Selected {
                page: PAGE_ITEM,
                row: ITEM_ROW_LOG,
            } => {
                let item_opt = self.state.borrow().open_item.clone();
                if let Some(item) = item_opt {
                    viper::log!(
                        "collectibles-highlighter: {} [{}] item={:#010x} model={:#018x} pos=({:.2}, {:.2}, {:.2}) dist={:.1}m",
                        item.name.clone(),
                        item.category.label(),
                        item.item_hash,
                        item.model_hash,
                        item.pos.x,
                        item.pos.y,
                        item.pos.z,
                        item.distance
                    );
                    let _ = g.notify("Logged pickup coordinates to viper.log");
                }
            }
            _ => {}
        }
        Ok(())
    }
}

/// Procedurally builds a compact, valid glTF 2.0 `.glb` mesh for the 3D world marker:
/// a faceted golden octahedron diamond with a slim vertical light-beacon spire.
fn build_marker_glb(color: usize) -> Vec<u8> {
    let mut pos: Vec<u8> = Vec::new();
    let mut nrm: Vec<u8> = Vec::new();
    let mut col: Vec<u8> = Vec::new();
    let mut tris: Vec<u16> = Vec::new();
    let mut mn = [f32::MAX; 3];
    let mut mx = [f32::MIN; 3];

    let mut push_tri = |a: [f32; 3], b: [f32; 3], c: [f32; 3], rgba: [f32; 4]| {
        let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let ac = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let cr = [
            ab[1] * ac[2] - ab[2] * ac[1],
            ab[2] * ac[0] - ab[0] * ac[2],
            ab[0] * ac[1] - ab[1] * ac[0],
        ];
        let len_sq = cr[0] * cr[0] + cr[1] * cr[1] + cr[2] * cr[2];
        // Fast approximate inverse sqrt via Newton-Raphson (no `libm::sqrtf` needed).
        let n = if len_sq > 1e-12 {
            let inv = inv_sqrt(len_sq);
            [cr[0] * inv, cr[1] * inv, cr[2] * inv]
        } else {
            [0.0, 1.0, 0.0]
        };

        let base = (pos.len() / 12) as u16;
        for v in [a, b, c] {
            for k in 0..3 {
                mn[k] = mn[k].min(v[k]);
                mx[k] = mx[k].max(v[k]);
                pos.extend_from_slice(&v[k].to_le_bytes());
                nrm.extend_from_slice(&n[k].to_le_bytes());
            }
            for k in 0..4 {
                col.extend_from_slice(&rgba[k].to_le_bytes());
            }
        }
        tris.extend_from_slice(&[base, base + 1, base + 2]);
    };

    // glTF Y-up coordinate space (`scene3d` maps Y-up to GTA Z-up).
    // 1) Golden diamond octahedron centered at Y = 0.0 (radius 0.28 m, height 0.72 m).
    let [gold_hi, gold_lo, beam_col] = COLOR_RGBA[color.min(COLOR_COUNT - 1)];
    let top = [0.0, 0.36, 0.0];
    let bot = [0.0, -0.36, 0.0];
    let ring = [
        [0.26, 0.0, 0.0],
        [0.0, 0.0, 0.26],
        [-0.26, 0.0, 0.0],
        [0.0, 0.0, -0.26],
    ];
    for i in 0..4 {
        let p0 = ring[i];
        let p1 = ring[(i + 1) % 4];
        push_tri(top, p1, p0, gold_hi);
        push_tri(bot, p0, p1, gold_lo);
    }

    // 2) Slim glowing vertical beacon spire above the diamond (Y = 0.42..2.20 m).
    let s = 0.045;
    let y0 = 0.42;
    let y1 = 2.20;
    let b_ring = [
        [s, y0, s],
        [-s, y0, s],
        [-s, y0, -s],
        [s, y0, -s],
    ];
    let t_ring = [
        [s * 0.4, y1, s * 0.4],
        [-s * 0.4, y1, s * 0.4],
        [-s * 0.4, y1, -s * 0.4],
        [s * 0.4, y1, -s * 0.4],
    ];
    for i in 0..4 {
        let j = (i + 1) % 4;
        push_tri(b_ring[i], b_ring[j], t_ring[j], beam_col);
        push_tri(b_ring[i], t_ring[j], t_ring[i], beam_col);
    }

    let n_verts = pos.len() / 12;
    write_glb(&pos, &nrm, &col, &tris, n_verts, mn, mx)
}

/// Pure-Rust `1.0 / sqrt(x)` (Quake-style bit seed + 2 Newton iterations) for `#![no_std]`.
fn inv_sqrt(x: f32) -> f32 {
    let half = 0.5 * x;
    let mut y = f32::from_bits(0x5F37_59DF - (x.to_bits() >> 1));
    y = y * (1.5 - half * y * y);
    y = y * (1.5 - half * y * y);
    y
}

fn write_glb(
    pos: &[u8],
    nrm: &[u8],
    col: &[u8],
    tris: &[u16],
    n: usize,
    mn: [f32; 3],
    mx: [f32; 3],
) -> Vec<u8> {
    let mut idx = Vec::with_capacity(tris.len() * 2 + 4);
    for &t in tris {
        idx.extend_from_slice(&t.to_le_bytes());
    }
    while idx.len() % 4 != 0 {
        idx.push(0);
    }

    let mut bin = Vec::with_capacity(idx.len() + pos.len() + nrm.len() + col.len() + 4);
    let off_idx = 0usize;
    bin.extend_from_slice(&idx);
    let off_pos = bin.len();
    bin.extend_from_slice(pos);
    let off_nrm = bin.len();
    bin.extend_from_slice(nrm);
    let off_col = bin.len();
    bin.extend_from_slice(col);

    let json = format!(
        concat!(
            r#"{{"asset":{{"version":"2.0","generator":"viper collectibles-highlighter"}},"scene":0,"scenes":[{{"nodes":[0]}}],"#,
            r#""nodes":[{{"mesh":0}}],"#,
            r#""meshes":[{{"primitives":[{{"attributes":{{"POSITION":1,"NORMAL":2,"COLOR_0":3}},"indices":0,"material":0,"mode":4}}]}}],"#,
            r#""materials":[{{"pbrMetallicRoughness":{{"baseColorFactor":[1,1,1,1],"metallicFactor":0.15,"roughnessFactor":0.25}},"doubleSided":true}}],"#,
            r#""buffers":[{{"byteLength":{}}}],"#,
            r#""bufferViews":[{{"buffer":0,"byteOffset":{},"byteLength":{},"target":34963}},{{"buffer":0,"byteOffset":{},"byteLength":{},"target":34962}},{{"buffer":0,"byteOffset":{},"byteLength":{},"target":34962}},{{"buffer":0,"byteOffset":{},"byteLength":{},"target":34962}}],"#,
            r#""accessors":[{{"bufferView":0,"componentType":5123,"count":{},"type":"SCALAR"}},{{"bufferView":1,"componentType":5126,"count":{},"type":"VEC3","min":[{},{},{}],"max":[{},{},{}]}},{{"bufferView":2,"componentType":5126,"count":{},"type":"VEC3"}},{{"bufferView":3,"componentType":5126,"count":{},"type":"VEC4"}}]}}"#
        ),
        bin.len(),
        off_idx,
        tris.len() * 2,
        off_pos,
        pos.len(),
        off_nrm,
        nrm.len(),
        off_col,
        col.len(),
        tris.len(),
        n,
        mn[0],
        mn[1],
        mn[2],
        mx[0],
        mx[1],
        mx[2],
        n,
        n
    );

    let mut jb = json.into_bytes();
    while jb.len() % 4 != 0 {
        jb.push(b' ');
    }
    while bin.len() % 4 != 0 {
        bin.push(0);
    }

    let total = 12 + 8 + jb.len() + 8 + bin.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(jb.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&jb);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&bin);
    out
}

fn register(m: &mut Mod) {
    viper::log!("collectibles-highlighter v{MOD_VERSION} loaded");
    m.author("VIper")
        .description("Highlights nearby pickups and collectibles with 3D world beacons, minimap blips, and an F10 locator menu");

    let state = Rc::new(RefCell::new(State::new()));

    let s_start = Rc::clone(&state);
    m.on_start(move |g| {
        {
            let mut st = s_start.borrow_mut();
            st.load_settings(g);
            if st.enabled {
                st.force_rescan(g);
            }
        }

        let s_tick = Rc::clone(&s_start);
        let id = g.every(TICK_INTERVAL_MS, move |g| {
            s_tick.borrow_mut().tick(g);
            Ok(Flow::Continue)
        });
        s_start.borrow_mut().tick_task = Some(id);
        Ok(())
    });

    let s_unload = Rc::clone(&state);
    m.on_unload(move |g| {
        let mut st = s_unload.borrow_mut();
        if let Some(id) = st.tick_task.take() {
            g.cancel(id);
        }
        st.clear_all_highlights(g);
        if let Some(mv) = st.overlay_movie.take() {
            mv.release(g);
        }
        Ok(())
    });

    let s_toggle = Rc::clone(&state);
    m.unbound_action("toggle_highlight", move |g| {
        let on = {
            let mut st = s_toggle.borrow_mut();
            st.enabled = !st.enabled;
            st.save_settings(g);
            if st.enabled {
                st.force_rescan(g);
            } else {
                st.clear_all_highlights(g);
            }
            st.enabled
        };
        let _ = g.notify(if on {
            "Collectibles ESP: ON"
        } else {
            "Collectibles ESP: OFF"
        });
        Ok(())
    });

    let s_esp = Rc::clone(&state);
    m.unbound_action("toggle_esp_labels", move |g| {
        let on = {
            let mut st = s_esp.borrow_mut();
            st.show_esp_labels = !st.show_esp_labels;
            st.save_settings(g);
            if st.enabled && st.show_esp_labels {
                st.render_esp_labels(g);
            } else {
                st.hide_esp_overlay(g);
            }
            st.show_esp_labels
        };
        let _ = g.notify(if on {
            "3D Hover Text ESP: ON"
        } else {
            "3D Hover Text ESP: OFF"
        });
        Ok(())
    });

    let s_rad = Rc::clone(&state);
    m.unbound_action("cycle_radius", move |g| {
        let new_r = {
            let mut st = s_rad.borrow_mut();
            st.radius_idx = (st.radius_idx + 1) % RADIUS_PRESETS.len();
            st.save_settings(g);
            if st.enabled {
                st.force_rescan(g);
            }
            st.radius()
        };
        let _ = g.notify(&format!("Collectibles scan radius: {new_r:.0} m"));
        Ok(())
    });

    let s_wp = Rc::clone(&state);
    m.unbound_action("waypoint_nearest", move |g| {
        waypoint_nearest(g, &mut s_wp.borrow_mut())
    });

    let s_menu = Rc::clone(&state);
    m.menu(Key::F10, HighlighterMenu { state: s_menu });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classification_by_game_item_data() {
        let cons = Some(0x1111_1111);
        assert_eq!(classify_item(1, true, 0, cons, "Shovel"), Category::Weapons);
        assert_eq!(classify_item(Item::CURRENCY_CASH.hash(), false, 0, cons, ""), Category::Valuables);
        assert_eq!(classify_item(2, false, 0x2222, cons, "Pistol Ammo"), Category::Weapons);
        assert_eq!(classify_item(3, false, 0x2222, cons, "Fishing Magazine"), Category::Reading);
        assert_eq!(classify_item(4, false, 0x2222, cons, "Gold Necklace"), Category::Valuables);
        assert_eq!(classify_item(5, false, 0x2222, cons, "Trading Card"), Category::Collectibles);
        assert_eq!(classify_item(6, false, 0x1111_1111, cons, "Something"), Category::Consumables);
        assert_eq!(classify_item(7, false, 0x2222, cons, "Beer"), Category::Consumables);
        assert_eq!(classify_item(8, false, 0x2222, cons, "Basketball"), Category::Junk);
        // Carried food/drinks stay Consumables; carried drugs ("Zombix", "Joint") go to Cash & Valuables.
        assert_eq!(classify_item(13, false, ITEM_KIND_CARRIED_CONSUMABLE, cons, "Lavazas 6-Pack"), Category::Consumables);
        assert_eq!(classify_item(14, false, ITEM_KIND_CARRIED_CONSUMABLE, cons, "Zombix"), Category::Valuables);
    }

    #[test]
    fn nameless_ammo_is_weapons_not_junk() {
        // A gas can's fuel: the ammo item type, no name.
        assert_eq!(classify_item(0x7E2C_AA45, false, ITEM_KIND_AMMO, Some(0x2222), ""), Category::Weapons);
    }

    #[test]
    fn defaults_hide_only_junk() {
        for c in CATEGORIES {
            assert_eq!(c.default_on(), c != Category::Junk);
        }
        assert_eq!(Category::Weapons.default_color(), COLOR_RED);
        assert_eq!(Category::Collectibles.default_color(), COLOR_YELLOW);
        assert_eq!(Category::Consumables.default_color(), COLOR_GREEN);
        assert_eq!(Category::Reading.default_color(), COLOR_BLUE);
    }

    #[test]
    fn marker_glb_per_color_is_valid() {
        for c in 0..COLOR_COUNT {
            let glb = build_marker_glb(c);
            assert_eq!(&glb[0..4], b"glTF");
            assert_eq!(u32::from_le_bytes([glb[8], glb[9], glb[10], glb[11]]) as usize, glb.len());
        }
    }

    fn info(hash: u32, is_weapon: bool) -> ItemInfo {
        ItemInfo { item: Item::from_hash(hash), kind: 0x2222, is_weapon, name: None }
    }

    #[test]
    fn weapon_reference_wins_over_its_parts() {
        // A weapon pickup's component: a part ("Extended Magazine") and ammo before the weapon.
        let infos = [(0x10, info(0xA, false)), (0x18, info(0xB, false)), (0x40, info(0xC, true))];
        let mut votes = BTreeMap::new();
        votes.insert(0x10, 50);
        assert_eq!(pick_pickup_item(&infos, &votes), Some(2));
    }

    #[test]
    fn votes_then_lowest_offset() {
        let infos = [(0x10, info(0xA, false)), (0x40, info(0xB, false))];
        assert_eq!(pick_pickup_item(&infos, &BTreeMap::new()), Some(0));
        let mut votes = BTreeMap::new();
        votes.insert(0x40, 3);
        assert_eq!(pick_pickup_item(&infos, &votes), Some(1));
        assert_eq!(pick_pickup_item(&[], &votes), None);
    }

    #[test]
    fn weapon_parts_are_weapons_not_reading() {
        let cons = Some(0x1111_1111);
        assert_eq!(classify_item(9, false, 0x2222, cons, "Extended Magazine"), Category::Weapons);
        assert_eq!(classify_item(10, false, 0x2222, cons, "Drum Magazine"), Category::Weapons);
        assert_eq!(classify_item(11, false, 0x2222, cons, "Suppressor"), Category::Weapons);
        assert_eq!(classify_item(12, false, 0x2222, cons, "Car Magazine"), Category::Reading);
    }

    #[test]
    fn blip_colour_matches_marker_colour() {
        assert_eq!(color_blip_style(COLOR_RED), Some(BlipType::RED));
        assert_eq!(color_blip_style(COLOR_YELLOW), Some(BlipType::YELLOW));
        assert_eq!(color_blip_style(COLOR_GREEN), Some(BlipType::GREEN));
        assert_eq!(color_blip_style(COLOR_BLUE), Some(BlipType::BLUE));
        assert_eq!(color_blip_style(COLOR_PINK), Some(BlipType::PINK));
        // NEUTRAL inherits the game's friendly blue: never used for White.
        assert_eq!(color_blip_style(COLOR_WHITE), None);
        assert_eq!(Category::Valuables.default_color(), COLOR_PINK);
        assert_eq!(Category::Junk.default_color(), COLOR_WHITE);
        assert_eq!(Category::Unidentified.default_color(), COLOR_WHITE);
    }

    #[test]
    fn defaults_enable_auto_scan_and_3d_hover_esp() {
        let st = State::new();
        assert!(st.enabled);
        assert!(st.auto_load);
        assert!(st.auto_scan);
        assert!(st.show_esp_labels);
        assert!(st.show_esp_distance);
        assert_eq!(st.esp_max_dist(), 80.0);
        assert_eq!(st.radius(), 100.0);
        assert!(st.show_blips);
        assert!(!st.debug);
        assert_eq!(MOD_VERSION, env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn consumables_vs_drugs_and_valuables_classification() {
        let cons = Some(0x1111_1111);

        // Normal food, drinks, alcohol, medkits, and normal smokes -> Consumables.
        for name in [
            "Cheese Pasta",
            "Meteorite Bar",
            "La Lavazas Beer",
            "Protein Shake",
            "Medkit",
            "Redwood Cigarettes",
            "Cuban Cigar",
            "Vape Pen",
            "E-Cig",
            "Tobacco Pouch",
            "Painkillers",
        ] {
            assert_eq!(
                classify_item(20, false, 0x2222, cons, name),
                Category::Consumables,
                "expected Consumables for '{name}'"
            );
        }

        // Drugs, joints, drug packs/bricks, pills, cash, bills, and jewelry -> Cash & Valuables
        // (even when the game tags them with `ITEM_KIND_CARRIED_CONSUMABLE`).
        for name in [
            "Joint",
            "Pre-Roll Joint",
            "Spliff",
            "Blunt",
            "Weed Bag",
            "Marijuana",
            "Cannabis",
            "Hash Brick",
            "Cocaine Brick",
            "Meth Bag",
            "Heroin",
            "MDMA",
            "Molly",
            "LSD",
            "Pills",
            "Drug Pack",
            "Marked Bills",
            "Diamond Ring",
            "Gold Chain",
            "Rolex Watch",
            "ATM Cash",
        ] {
            assert_eq!(
                classify_item(21, false, ITEM_KIND_CARRIED_CONSUMABLE, cons, name),
                Category::Valuables,
                "expected Cash & Valuables for '{name}'"
            );
        }
    }

    #[test]
    fn esp_label_formatting_and_sanitization() {
        assert_eq!(format_esp_label("Gold Necklace", 12.4, true, false), "Gold Necklace (12m)");
        assert_eq!(format_esp_label("Gold Necklace", 12.6, true, true), "* Gold Necklace (13m)");
        assert_eq!(format_esp_label("Adrenaline", 8.0, false, false), "Adrenaline");
        assert_eq!(format_esp_label("Drug\tBag\nLine", 4.2, true, false), "Drug Bag Line (4m)");
        let long = format_esp_label("Super Long Rare Collectible Figurine Edition", 19.8, true, false);
        assert!(long.ends_with("... (20m)"), "got: {long}");
        assert!(!long.contains('\t') && !long.contains('\n'));
    }

    #[test]
    fn world_to_screen_projection_and_behind_clip() {
        let cam = Vec3::new(0.0, 0.0, 1.0);
        let right = Vec3::new(1.0, 0.0, 0.0);
        let fwd = Vec3::new(0.0, 1.0, 0.0);
        let up = Vec3::new(0.0, 0.0, 1.0);
        let tan_v = 0.5;
        let tan_h = 0.5 * (1920.0 / 1080.0);
        // Directly ahead -> center of 1920x1080
        let (sx, sy, depth) =
            project_world_to_screen(Vec3::new(0.0, 10.0, 1.0), cam, right, fwd, up, tan_h, tan_v, 1920.0, 1080.0)
                .unwrap();
        assert_eq!((sx, sy), (960, 540));
        assert!((depth - 10.0).abs() < 1e-4);
        // Behind camera -> None
        assert!(project_world_to_screen(Vec3::new(0.0, -5.0, 1.0), cam, right, fwd, up, tan_h, tan_v, 1920.0, 1080.0).is_none());
    }

    #[test]
    fn embedded_esp_gfx_is_valid() {
        assert!(ESP_LABELS_GFX.len() > 100);
        assert_eq!(&ESP_LABELS_GFX[0..3], b"GFX");
    }

    #[test]
    fn entity_filter_rejects_vehicles_peds_buildings_and_vehicle_models() {
        let mut veh_models = BTreeSet::new();
        veh_models.insert(0xDEAD_BEEF_CAFE_0001);

        let obj_id = ECS_TYPE_OBJECT | 42;
        let veh_id = (g_layout::entity_type::VEHICLE as u32) << 17 | 42;

        // Genuine object pickup passes (including when upper RAGE flag bits 0xE0 are set on entity::TYPE).
        assert!(is_valid_pickup_entity_meta(
            g_layout::entity_type::OBJECT,
            obj_id,
            Some(1),
            0x1234_5678_9ABC_DEF0,
            &veh_models,
        ));
        for flagged in [0x24u8, 0x44, 0x84, 0xE4] {
            assert!(
                is_valid_pickup_entity_meta(flagged, obj_id, Some(1), 0x1234_5678_9ABC_DEF0, &veh_models),
                "flagged OBJECT entity_type {flagged:#04x} must pass"
            );
        }
        // Non-object entity types (VEHICLE, PED, BUILDING — with or without upper flag bits) are strictly rejected.
        for bad_type in [
            g_layout::entity_type::VEHICLE,
            0x80 | g_layout::entity_type::VEHICLE,
            g_layout::entity_type::PED,
            0x40 | g_layout::entity_type::PED,
            g_layout::entity_type::BUILDING,
            0x20 | g_layout::entity_type::BUILDING,
        ] {
            assert!(
                !is_valid_pickup_entity_meta(bad_type, obj_id, Some(1), 0x1234_5678_9ABC_DEF0, &veh_models),
                "non-OBJECT entity_type {bad_type:#04x} must be rejected"
            );
        }
        // Non-OBJECT ECS entity id is rejected.
        assert!(!is_valid_pickup_entity_meta(
            g_layout::entity_type::OBJECT,
            veh_id,
            Some(1),
            0x1234_5678_9ABC_DEF0,
            &veh_models,
        ));
        // Vehicle / Ped archetype MODEL_TYPE is rejected even if in OBJECT_POOL.
        assert!(!is_valid_pickup_entity_meta(
            g_layout::entity_type::OBJECT,
            obj_id,
            Some(g_layout::archetype::TYPE_VEHICLE),
            0x1234_5678_9ABC_DEF0,
            &veh_models,
        ));
        assert!(!is_valid_pickup_entity_meta(
            g_layout::entity_type::OBJECT,
            obj_id,
            Some(g_layout::archetype::TYPE_PED),
            0x1234_5678_9ABC_DEF0,
            &veh_models,
        ));
        // Any model hash present in the game's vehicle catalog is rejected.
        assert!(!is_valid_pickup_entity_meta(
            g_layout::entity_type::OBJECT,
            obj_id,
            Some(1),
            0xDEAD_BEEF_CAFE_0001,
            &veh_models,
        ));
    }

    #[test]
    fn vehicle_footprint_excludes_only_unidentified_vehicle_mounted_pickups() {
        let cars = [Vec3::new(100.0, 200.0, 10.0)];

        // Unidentified pickup sitting inside a live vehicle -> excluded.
        assert!(should_exclude_vehicle_coincident(
            Category::Unidentified,
            0,
            Vec3::new(101.2, 200.8, 10.6),
            &cars,
        ));
        // Unidentified pickup well away from any vehicle -> kept.
        assert!(!should_exclude_vehicle_coincident(
            Category::Unidentified,
            0,
            Vec3::new(110.0, 200.0, 10.0),
            &cars,
        ));
        // Identified weapon/valuable/drug dropped right next to a car -> kept!
        assert!(!should_exclude_vehicle_coincident(
            Category::Weapons,
            0x1B06_D571,
            Vec3::new(101.2, 200.8, 10.2),
            &cars,
        ));
        assert!(!should_exclude_vehicle_coincident(
            Category::Valuables,
            0x7C40_7083,
            Vec3::new(100.5, 200.5, 10.0),
            &cars,
        ));
    }

    #[test]
    fn murmurhash3_model_key_and_loot_catalog_integrity() {
        // MurmurHash3_x64_128 (seed 0) of "" is 0; case-insensitive ASCII matching.
        assert_eq!(loot_models::model_key(""), 0);
        assert_eq!(
            loot_models::model_key("prop_am_weed_bag_01a"),
            loot_models::model_key("PROP_AM_WEED_BAG_01A")
        );
        // All 78 verified loot props must have unique, non-zero 64-bit hashes.
        let mut seen = BTreeSet::new();
        for p in loot_models::KNOWN_LOOT_PROPS {
            assert_ne!(p.hash, 0, "zero hash for {}", p.label);
            assert!(seen.insert(p.hash), "duplicate hash for {}", p.label);
        }
        assert_eq!(loot_models::KNOWN_LOOT_PROPS.len(), 78);

        // Lookup by model hash resolves drugs, cash, and safes directly.
        let weed = loot_models::lookup_loot_prop(loot_models::model_key("prop_am_weed_bag_01a")).unwrap();
        assert_eq!(weed.kind, loot_models::LootPropKind::Drugs);
        assert_eq!(weed.label, "Weed Bag");

        let cash = loot_models::lookup_loot_prop(loot_models::model_key("prop_am_com_cash_trolley_01a")).unwrap();
        assert_eq!(cash.kind, loot_models::LootPropKind::Cash);
        assert_eq!(cash.label, "Cash Trolley");

        let safe = loot_models::lookup_loot_prop(loot_models::model_key("prop_am_rob_safe_large_keypad_01a")).unwrap();
        assert_eq!(safe.kind, loot_models::LootPropKind::Safe);
        assert_eq!(safe.label, "Robbery Safe (Large)");

        // Binary-search sorting invariant: hashes must be strictly ascending.
        for w in loot_models::KNOWN_LOOT_PROPS.windows(2) {
            assert!(w[0].hash < w[1].hash, "KNOWN_LOOT_PROPS not strictly sorted");
        }
        // Every single entry must be found by O(log N) binary search.
        for p in loot_models::KNOWN_LOOT_PROPS {
            let hit = loot_models::lookup_loot_prop(p.hash).expect("binary search miss");
            assert_eq!(hit.hash, p.hash);
            assert_eq!(hit.label, p.label);
        }
    }

    #[test]
    fn model_item_memoization_caches_positive_and_negative_results() {
        let mut cache: BTreeMap<u64, Option<Classified>> = BTreeMap::new();
        let mut calls = 0u32;

        // Positive classification cached after first call.
        let pos1 = memoize_model_item_class(&mut cache, 0xAAAA_0001, || {
            calls += 1;
            Some(Classified {
                category: Category::Valuables,
                item_hash: 0x1234,
                name: String::from("Gold Watch"),
            })
        });
        let pos2 = memoize_model_item_class(&mut cache, 0xAAAA_0001, || {
            calls += 1;
            None
        });
        assert_eq!(calls, 1);
        assert_eq!(pos1.unwrap().name, "Gold Watch");
        assert_eq!(pos2.unwrap().name, "Gold Watch");

        // Negative (Junk / nameless) result MUST also be cached so compute never reruns.
        let neg1 = memoize_model_item_class(&mut cache, 0xBBBB_0002, || {
            calls += 1;
            None
        });
        let neg2 = memoize_model_item_class(&mut cache, 0xBBBB_0002, || {
            calls += 1;
            Some(Classified {
                category: Category::Collectibles,
                item_hash: 1,
                name: String::from("Should Not Run"),
            })
        });
        assert_eq!(calls, 2);
        assert!(neg1.is_none());
        assert!(neg2.is_none());
    }

    #[test]
    fn esp_frame_dirty_check_and_adaptive_cadence() {
        let mut last = String::new();
        assert!(esp_frame_changed("2\t960\t540\t100\tWeed Bag (8m)", &mut last));
        assert!(!esp_frame_changed("2\t960\t540\t100\tWeed Bag (8m)", &mut last));
        assert!(esp_frame_changed("2\t964\t540\t100\tWeed Bag (8m)", &mut last));

        // Stationary / walking -> 1500 ms; driving (> 5 m/s) -> 500 ms.
        let p0 = Vec3::new(0.0, 0.0, 0.0);
        assert_eq!(adaptive_scan_interval_ms(Some(p0), Vec3::new(0.5, 0.0, 0.0), 500), AUTO_SCAN_IDLE_MS);
        assert_eq!(adaptive_scan_interval_ms(Some(p0), Vec3::new(15.0, 0.0, 0.0), 500), AUTO_SCAN_FAST_MS);
        assert_eq!(adaptive_scan_interval_ms(None, p0, 500), AUTO_SCAN_FAST_MS);
    }
}
