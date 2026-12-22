//! Verified GTA VI world-object loot prop catalog (drug packages, cash props, and robbery safes).
//!
//! In GTA VI, drug packages, cash bundles/piles/trolleys, and robbery safes exist in `Pool::Objects`
//! as regular `CObject` props WITHOUT a `PICKUP_COMPONENT` (`obj.is_pickup() == false`). Matching
//! their 64-bit archetype hash (MurmurHash3_x64_128 `h1`, seed 0, lowercase name) during the
//! `Pool::Objects` scan lets Collectibles Highlighter / Item ESP detect them in one zero-hitch
//! pass alongside `PICKUP_COMPONENT` pickups and `ITEMDEF_REGISTRY` world items.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LootPropKind {
    Drugs,
    Cash,
    Safe,
}

#[derive(Clone, Copy, Debug)]
pub struct KnownLootProp {
    pub hash: u64,
    pub label: &'static str,
    pub kind: LootPropKind,
}

const fn fmix64(mut k: u64) -> u64 {
    k ^= k >> 33;
    k = k.wrapping_mul(0xff51_afd7_ed55_8ccd);
    k ^= k >> 33;
    k = k.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    k ^= k >> 33;
    k
}

/// GTA VI 64-bit model archetype key: MurmurHash3_x64_128 (seed 0, `h1`) of ASCII-lowercased name.
pub const fn model_key(name: &str) -> u64 {
    let bytes = name.as_bytes();
    let len = bytes.len();
    let nblocks = len / 16;
    let c1: u64 = 0x87c3_7b91_1142_53d5;
    let c2: u64 = 0x4cf5_ad43_2745_937f;
    let mut h1: u64 = 0;
    let mut h2: u64 = 0;

    let mut i = 0;
    while i < nblocks {
        let off = i * 16;
        let mut k1 = u64::from_le_bytes([
            bytes[off].to_ascii_lowercase(),
            bytes[off + 1].to_ascii_lowercase(),
            bytes[off + 2].to_ascii_lowercase(),
            bytes[off + 3].to_ascii_lowercase(),
            bytes[off + 4].to_ascii_lowercase(),
            bytes[off + 5].to_ascii_lowercase(),
            bytes[off + 6].to_ascii_lowercase(),
            bytes[off + 7].to_ascii_lowercase(),
        ]);
        let mut k2 = u64::from_le_bytes([
            bytes[off + 8].to_ascii_lowercase(),
            bytes[off + 9].to_ascii_lowercase(),
            bytes[off + 10].to_ascii_lowercase(),
            bytes[off + 11].to_ascii_lowercase(),
            bytes[off + 12].to_ascii_lowercase(),
            bytes[off + 13].to_ascii_lowercase(),
            bytes[off + 14].to_ascii_lowercase(),
            bytes[off + 15].to_ascii_lowercase(),
        ]);
        k1 = k1.wrapping_mul(c1).rotate_left(31).wrapping_mul(c2);
        h1 ^= k1;
        h1 = h1.rotate_left(27).wrapping_add(h2).wrapping_mul(5).wrapping_add(0x52dc_e729);
        k2 = k2.wrapping_mul(c2).rotate_left(33).wrapping_mul(c1);
        h2 ^= k2;
        h2 = h2.rotate_left(31).wrapping_add(h1).wrapping_mul(5).wrapping_add(0x3849_5ab5);
        i += 1;
    }

    let tail = nblocks * 16;
    let rem = len & 15;
    let mut k1: u64 = 0;
    let mut k2: u64 = 0;
    if rem >= 15 { k2 ^= (bytes[tail + 14].to_ascii_lowercase() as u64) << 48; }
    if rem >= 14 { k2 ^= (bytes[tail + 13].to_ascii_lowercase() as u64) << 40; }
    if rem >= 13 { k2 ^= (bytes[tail + 12].to_ascii_lowercase() as u64) << 32; }
    if rem >= 12 { k2 ^= (bytes[tail + 11].to_ascii_lowercase() as u64) << 24; }
    if rem >= 11 { k2 ^= (bytes[tail + 10].to_ascii_lowercase() as u64) << 16; }
    if rem >= 10 { k2 ^= (bytes[tail + 9].to_ascii_lowercase() as u64) << 8; }
    if rem >= 9 {
        k2 ^= bytes[tail + 8].to_ascii_lowercase() as u64;
        k2 = k2.wrapping_mul(c2).rotate_left(33).wrapping_mul(c1);
        h2 ^= k2;
    }
    if rem >= 8 { k1 ^= (bytes[tail + 7].to_ascii_lowercase() as u64) << 56; }
    if rem >= 7 { k1 ^= (bytes[tail + 6].to_ascii_lowercase() as u64) << 48; }
    if rem >= 6 { k1 ^= (bytes[tail + 5].to_ascii_lowercase() as u64) << 40; }
    if rem >= 5 { k1 ^= (bytes[tail + 4].to_ascii_lowercase() as u64) << 32; }
    if rem >= 4 { k1 ^= (bytes[tail + 3].to_ascii_lowercase() as u64) << 24; }
    if rem >= 3 { k1 ^= (bytes[tail + 2].to_ascii_lowercase() as u64) << 16; }
    if rem >= 2 { k1 ^= (bytes[tail + 1].to_ascii_lowercase() as u64) << 8; }
    if rem >= 1 {
        k1 ^= bytes[tail].to_ascii_lowercase() as u64;
        k1 = k1.wrapping_mul(c1).rotate_left(31).wrapping_mul(c2);
        h1 ^= k1;
    }

    h1 ^= len as u64;
    h2 ^= len as u64;
    h1 = h1.wrapping_add(h2);
    h2 = h2.wrapping_add(h1);
    h1 = fmix64(h1);
    h2 = fmix64(h2);
    h1.wrapping_add(h2)
}

const fn prop(name: &str, label: &'static str, kind: LootPropKind) -> KnownLootProp {
    KnownLootProp {
        hash: model_key(name),
        label,
        kind,
    }
}

/// 78 verified GTA VI drug package, cash prop, and robbery safe world-object models (compile-time
/// sorted by `hash` for O(log N) binary search).
const RAW_LOOT_PROPS: [KnownLootProp; 78] = [
    // Drug packages & containers
    prop("prop_am_coke_bag_01a", "Coke Bag", LootPropKind::Drugs),
    prop("prop_am_coke_bag_01b", "Coke Bag", LootPropKind::Drugs),
    prop("prop_am_coke_baggies_01a", "Coke Baggies", LootPropKind::Drugs),
    prop("prop_am_coke_bale_01a", "Coke Bale", LootPropKind::Drugs),
    prop("prop_am_coke_bale_02a", "Coke Bale", LootPropKind::Drugs),
    prop("prop_am_coke_bale_damaged_01a", "Coke Bale", LootPropKind::Drugs),
    prop("prop_am_coke_box_01a", "Coke Box", LootPropKind::Drugs),
    prop("prop_am_coke_box_01b", "Coke Box", LootPropKind::Drugs),
    prop("prop_am_coke_box_01d", "Coke Box", LootPropKind::Drugs),
    prop("prop_am_com_drugs_acid_bagged_01a", "Acid Bag", LootPropKind::Drugs),
    prop("prop_am_com_drugs_coke_bagged_01a", "Cocaine Bag", LootPropKind::Drugs),
    prop("prop_am_com_drugs_coke_bagged_01b", "Cocaine Bag", LootPropKind::Drugs),
    prop("prop_am_com_drugs_coke_bagged_07a", "Cocaine Bag", LootPropKind::Drugs),
    prop("prop_am_com_drugs_coke_bagged_08a", "Cocaine Bag", LootPropKind::Drugs),
    prop("prop_am_com_drugs_coke_bagged_cc_01a", "Cocaine Bag", LootPropKind::Drugs),
    prop("prop_am_com_drugs_coke_bagged_crowex_01a", "Cocaine Bag", LootPropKind::Drugs),
    prop("prop_am_com_drugs_coke_bagged_crowex_01b", "Cocaine Bag", LootPropKind::Drugs),
    prop("prop_am_com_drugs_coke_bagged_mymy_01a", "Cocaine Bag", LootPropKind::Drugs),
    prop("prop_am_com_drugs_coke_bagged_pn_01a", "Cocaine Bag", LootPropKind::Drugs),
    prop("prop_am_com_drugs_coke_bagged_pn_01b", "Cocaine Bag", LootPropKind::Drugs),
    prop("prop_am_com_drugs_coke_bagged_sc_01a", "Cocaine Bag", LootPropKind::Drugs),
    prop("prop_am_com_drugs_ecstacy_bagged_01a", "Ecstasy Bag", LootPropKind::Drugs),
    prop("prop_am_com_drugs_lean_bagged_01a", "Lean Bag", LootPropKind::Drugs),
    prop("prop_am_com_drugs_meth_bagged_01a", "Meth Bag", LootPropKind::Drugs),
    prop("prop_am_com_drugs_meth_cellerica_01a", "Meth Bag", LootPropKind::Drugs),
    prop("prop_am_com_drugs_molly_bag_small_01a", "Molly Bag", LootPropKind::Drugs),
    prop("prop_am_com_drugs_mushrooms_bagged_01a", "Shrooms Bag", LootPropKind::Drugs),
    prop("prop_am_com_drugs_pharma_bagged_01a", "Pharma Bag", LootPropKind::Drugs),
    prop("prop_am_com_drugs_steroids_bagged_01a", "Steroids Bag", LootPropKind::Drugs),
    prop("prop_am_com_drugs_vape_bagged_01a", "Vape Bag", LootPropKind::Drugs),
    prop("prop_am_com_drugs_weed_bagged_01a", "Weed Bag", LootPropKind::Drugs),
    prop("prop_am_drugs_bag_crystals_01a", "Crystal Bag", LootPropKind::Drugs),
    prop("prop_am_ld_drugs_meth_cooler_01a", "Meth Cooler", LootPropKind::Drugs),
    prop("prop_am_ld_drugs_meth_crate_01a", "Meth Crate", LootPropKind::Drugs),
    prop("prop_am_weed_bag_01a", "Weed Bag", LootPropKind::Drugs),
    // Cash props
    prop("prop_am_com_cash_binbag_01a", "Cash Bag", LootPropKind::Cash),
    prop("prop_am_com_cash_bundle_01e", "Cash Bundle", LootPropKind::Cash),
    prop("prop_am_com_cash_bundle_bagged_01a", "Cash Bundle", LootPropKind::Cash),
    prop("prop_am_com_cash_bundle_bagged_01b", "Cash Bundle", LootPropKind::Cash),
    prop("prop_am_com_cash_bundle_bagged_01c", "Cash Bundle", LootPropKind::Cash),
    prop("prop_am_com_cash_bundle_bagged_01d", "Cash Bundle", LootPropKind::Cash),
    prop("prop_am_com_cash_bundle_bagged_01e", "Cash Bundle", LootPropKind::Cash),
    prop("prop_am_com_cash_bundle_bagged_01f", "Cash Bundle", LootPropKind::Cash),
    prop("prop_am_com_cash_bundle_bagged_01g", "Cash Bundle", LootPropKind::Cash),
    prop("prop_am_com_cash_bundle_bagged_01h", "Cash Bundle", LootPropKind::Cash),
    prop("prop_am_com_cash_bundle_bagged_01i", "Cash Bundle", LootPropKind::Cash),
    prop("prop_am_com_cash_cassette_01a", "Cash Cassette", LootPropKind::Cash),
    prop("prop_am_com_cash_pile_pocket_01a", "Cash Pile", LootPropKind::Cash),
    prop("prop_am_com_cash_pile_pocket_01b", "Cash Pile", LootPropKind::Cash),
    prop("prop_am_com_cash_pile_pocket_01c", "Cash Pile", LootPropKind::Cash),
    prop("prop_am_com_cash_pile_pocket_01d", "Cash Pile", LootPropKind::Cash),
    prop("prop_am_com_cash_pile_pocket_01e", "Cash Pile", LootPropKind::Cash),
    prop("prop_am_com_cash_pile_pocket_01f", "Cash Pile", LootPropKind::Cash),
    prop("prop_am_com_cash_pile_pocket_02a", "Cash Pile", LootPropKind::Cash),
    prop("prop_am_com_cash_pile_used_01a", "Cash Pile", LootPropKind::Cash),
    prop("prop_am_com_cash_pile_used_01b", "Cash Pile", LootPropKind::Cash),
    prop("prop_am_com_cash_pile_used_02a", "Cash Pile", LootPropKind::Cash),
    prop("prop_am_com_cash_pile_used_02b", "Cash Pile", LootPropKind::Cash),
    prop("prop_am_com_cash_pile_used_03a", "Cash Pile", LootPropKind::Cash),
    prop("prop_am_com_cash_pile_used_03b", "Cash Pile", LootPropKind::Cash),
    prop("prop_am_com_cash_pile_used_04a", "Cash Pile", LootPropKind::Cash),
    prop("prop_am_com_cash_pile_used_04b", "Cash Pile", LootPropKind::Cash),
    prop("prop_am_com_cash_roll_pocket_01a", "Cash Roll", LootPropKind::Cash),
    prop("prop_am_com_cash_roll_pocket_01b", "Cash Roll", LootPropKind::Cash),
    prop("prop_am_com_cash_strap_bagged_01a", "Cash Strap", LootPropKind::Cash),
    prop("prop_am_com_cash_strap_bagged_01b", "Cash Strap", LootPropKind::Cash),
    prop("prop_am_com_cash_strap_bagged_02a", "Cash Strap", LootPropKind::Cash),
    prop("prop_am_com_cash_strap_bagged_03a", "Cash Strap", LootPropKind::Cash),
    prop("prop_am_com_cash_strap_bagged_04a", "Cash Strap", LootPropKind::Cash),
    prop("prop_am_com_cash_trolley_01a", "Cash Trolley", LootPropKind::Cash),
    // Robbery safes
    prop("prop_am_rob_safe_large_keypad_01a", "Robbery Safe (Large)", LootPropKind::Safe),
    prop("prop_am_rob_safe_medium_keylock_01a", "Robbery Safe (Medium)", LootPropKind::Safe),
    prop("prop_am_rob_safe_medium_keypad_01a", "Robbery Safe (Medium)", LootPropKind::Safe),
    prop("prop_am_rob_safe_reinforced_large_01a", "Robbery Safe (Large)", LootPropKind::Safe),
    prop("prop_am_rob_safe_reinforced_medium_01a", "Robbery Safe (Medium)", LootPropKind::Safe),
    prop("prop_am_rob_safe_reinforced_small_01a", "Robbery Safe (Small)", LootPropKind::Safe),
    prop("prop_am_rob_safe_small_keylock_01a", "Robbery Safe (Small)", LootPropKind::Safe),
    prop("prop_am_rob_safe_small_keypad_01a", "Robbery Safe (Small)", LootPropKind::Safe),
];

const fn sort_props<const N: usize>(mut arr: [KnownLootProp; N]) -> [KnownLootProp; N] {
    let mut i = 1;
    while i < N {
        let mut j = i;
        while j > 0 && arr[j - 1].hash > arr[j].hash {
            let tmp = arr[j - 1];
            arr[j - 1] = arr[j];
            arr[j] = tmp;
            j -= 1;
        }
        i += 1;
    }
    arr
}

const SORTED_LOOT_PROPS: [KnownLootProp; 78] = sort_props(RAW_LOOT_PROPS);
pub const KNOWN_LOOT_PROPS: &[KnownLootProp] = &SORTED_LOOT_PROPS;

/// Looks up a 64-bit world-object model hash in the verified GTA VI loot prop catalog in O(log N).
pub fn lookup_loot_prop(model_hash: u64) -> Option<KnownLootProp> {
    if model_hash == 0 {
        return None;
    }
    KNOWN_LOOT_PROPS
        .binary_search_by_key(&model_hash, |p| p.hash)
        .ok()
        .map(|i| KNOWN_LOOT_PROPS[i])
}
