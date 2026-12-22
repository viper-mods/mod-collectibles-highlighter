# Changelog

## v0.2.9-beta.8

- **Menu Version Line**: added a clear read-only `Version` row (`v0.2.9-beta.8`, from
  `CARGO_PKG_VERSION`) and `Debug Logging` toggle in the in-game menu so players can immediately
  verify which build is loaded.
- **Explicit Save Settings & Auto-Load on Startup**: added `Auto-Load on Startup` (ON by default,
  persisted) and `Save Settings Now` rows to the in-game menu and Launcher Settings UI. Every
  toggle, range, and category filter/color auto-saves to both `settings.toml` and `store.txt` and
  can also be saved on demand.

## v0.2.9-beta.7

- **Separated drugs & joints from Consumables into Cash & Valuables**:
  - **Consumables** (green) now holds normal food, drinks, alcohol, snacks, armor, medkits, and
    normal smokes (cigarettes, cigars, vapes, tobacco).
  - **Cash & Valuables** (pink) now holds all drugs, joints/spliffs/blunts/pre-rolls, weed,
    drug packs/bricks/bags, pills/narcotics, robbery safes, cash/bills, and jewelry/gold/watches
    — checked before `ITEM_KIND_CARRIED_CONSUMABLE` so carried joints and drugs always classify as
    Cash & Valuables.

## v0.2.9-beta.6

- **Fixed: severe periodic frame-time stuttering / 100 ms sawtooth spikes.**
  - **Per-model & per-archetype memoization**: caches `model_hash -> Option<Classified>` (including
    negative/`Junk`/nameless results) and `arch_ptr -> Option<u8>` so `g.item_info()`,
    `TEXT_GET_STRING`, and `sys::query` (`VirtualQuery`) run at most once per unique model/archetype
    per session instead of on hundreds of decorative props every scan.
  - **O(log N) loot prop lookup**: compile-time sorted `KNOWN_LOOT_PROPS` with binary search
    instead of a 78-entry linear scan per object.
  - **Menu refresh fix**: stopped `HighlighterMenu::tick` from calling `force_rescan(g)` every
    350 ms while open; menu rows now refresh at most once per second and only when `scan_gen`
    advances.
  - **Zero-alloc 3D Hover Text ESP + dirty-check**: formats labels directly into `frame_buf` and
    skips Scaleform `root.setFrame` completely when the projected frame is unchanged.
  - **Adaptive auto-scan cadence**: `500 ms` while moving fast / driving (`> 5 m/s`), `1500 ms`
    while stationary or walking.

## v0.2.9-beta.5

- **Fixed: drug packages, cash props, robbery safes, and non-pickup collectible props not showing.**
  Previously `scan_pickups` skipped every loaded `CObject` whose `obj.is_pickup()` was `false`. In
  GTA VI (verified against WorkshopVI-Trainer's loot prop catalog), drug packages, cash bundles/piles/trolleys,
  robbery safes, and placed collectible/valuable world items live in `Pool::Objects` WITHOUT a
  `PICKUP_COMPONENT`.
- **Direct 64-bit model-hash detection (`src/loot_models.rs`)**: added compile-time
  `MurmurHash3_x64_128` (`model_key`) matching for all 78 verified GTA VI drug package, cash prop,
  and robbery safe models (`Coke Bag`, `Weed Bag`, `Meth Bag`, `Molly Bag`, `Acid Bag`,
  `Shrooms Bag`, `Cash Bundle`, `Cash Pile`, `Cash Trolley`, `Robbery Safe`, etc.) plus
  `ITEMDEF_REGISTRY` world-model matching for non-pickup collectibles/valuables/consumables/weapons,
  scanned in one zero-hitch pass over `Pool::Objects` every 0.4 s.

## v0.2.9-beta.4

- **Fixed: real pickups not showing in v0.2.9-beta.3.** In RAGE (`ENTITY_TYPE_POOLS_READ`),
  `entity::TYPE` (`+0x30`) is a 5-bit type (`& 0x1F`) with 3 upper flag bits (`0xE0`). Comparing
  the unmasked byte against `4` rejected genuine pickup objects whenever any upper flag bit was
  set. Masked to `entity_type & 0x1F` so all genuine pickups pass while vehicles, peds, buildings,
  vehicle archetypes, and vehicle-mounted unidentified props remain strictly excluded.
- **Faster auto-scan while driving**: tightened `AUTO_SCAN_INTERVAL_MS` from `1000 ms` to `400 ms`
  so roadside pickups appear smoothly even at highway speeds.

## v0.2.9-beta.3

- **Fixed: vehicles showing up as Unidentified pickups.** Added strict RAGE entity/archetype
  filtering (`entity::TYPE == OBJECT`, ECS type `OBJECT`, excluding `TYPE_VEHICLE` / `TYPE_PED`
  archetypes and any model hash in the game's vehicle catalog) plus a live-vehicle footprint filter
  for `Unidentified` (`item_hash == 0`) objects so vehicle-mounted/trunk/cargo pickup components
  never appear as floating `"Pickup XXXXXXXX"` labels or blips on cars, while real identified items
  lying next to vehicles continue to show normally.

## v0.2.9-beta.2

- **New: 3D World-Space Hover Text ESP (ON by default)** — floats small, crisp, color-coded item
  name + distance tags (e.g. `Gold Necklace (12m)`, `Adrenaline (8m)`, `Pump Shotgun (18m)`)
  directly above nearby items in 3D space using a universal D3D12-safe Scaleform overlay
  (`movie/esp_labels.gfx`). Works on every runtime (Darner, LARP, VODKA, and VIctory) with zero
  `scene3d` requirement.
- **Auto-Scan ON by default** — lightweight throttled background scan (every 1.0 s) automatically
  discovers nearby items as you move around with zero frame hitching; toggleable in-game (`F10`) or
  in the Launcher Settings UI.
- **Configurable ESP range & distance display** — cycle Hover Text Range (`40 m / 60 m / 80 m /
  120 m / 250 m`, default `80 m`) and toggle distance suffix independently of minimap scan radius.
- **Map blips & 3D beacons remain optional toggles** — use 3D Hover Text ESP alone, Minimap Blips
  alone, or both together.
- **Expanded drug & jewelry classification** — improved item keyword matching for drugs/meds
  (`Consumables & Drugs`) and jewelry/cash/loot (`Cash & Jewelry`).
- **New: Launcher Settings UI** (`viper_collectibles_highlighter.ui.html`) to configure Auto-Scan,
  3D Hover Text ESP, range, minimap blips, and per-category filters/colors directly in the VIper
  Launcher.

## v0.2.9-beta.1

- **Fixed: most pickups showed as Unidentified** (on every runtime, VODKA included). Most pickups
  lying in the world are the game's generic weapon pickups (hammers, bats, shovels, golf clubs,
  fishing rods, pool cues, machetes, balls and discs to throw), which name no item in their pickup
  data. The game gives the weapon the object itself holds, and the mod now reads that weapon the
  same way, so these pickups get their real name and go to Weapons & Ammo.
- Fix: carried food, drinks, medicine and drugs ("Lavazas 6-Pack", "Adrenaline", "Zombix") went
  to Junk & Props; they are Consumables now.
- Pickups whose data really names no item still go to Unidentified and are logged once each.
- The log's version tag now matches the mod's version.

## v0.2.8

- **Fixed: double presses in mod menus.** With several mods installed, one tap of an arrow key,
  Enter, the D-pad or A / Cross could count twice (moving two rows, or selecting and then closing
  the menu). Built on VIper 08494111, which stops the controller copy that older mods needed from
  being read a second time; one updated mod with a menu fixes it for every mod menu.

## v0.2.7

- **New controller chord: View + D-pad down** (hold it, 600 ms) opens the mod menus, instead of L3 + R3, which also is the game's focus mode. Change it with `pad_menu_chord` under `[viper]` in this mod's settings (for example `"L3+R3"` for the old one), and `pad_menu_hold_ms` for the hold time. Every mod uses the same chord. Arrow keys and controller buttons count once in menus. New: `game_language` under `[viper]` runs the game in any of its 13 languages, Japanese included (VIper 3b3fe10f).

## v0.2.6

- Fix: weapons lying in the world (a machete, a gas can...) showed as Unidentified, so
  they kept the Unidentified colour and stayed on the map with Weapons & Ammo turned off. The game
  names no item in a placed weapon's pickup data; the mod now looks the weapon up by its model in the
  game's item list, so it is sorted as Weapons & Ammo and the Weapons switch hides it.
- Fix: a pickup could take its neighbour's item (a prop listed as "Revolver Ammo"): the mod read past
  the end of the pickup's own data.
- Fix: ammo the game gives no name (a gas can's fuel) went to Junk & Props; ammo is Weapons & Ammo.
- Pickups the game really names no item for stay Unidentified, and each one is now written to the
  mod's log once (model, pickup type, position), so reports can tell what they are.

## v0.2.5

- **Controller menus work alongside every other mod**: **L3 + R3** opens the newest mod's "VIper Mods" picker even when older mods are installed, and while any mod menu is open the game gets no controller or menu-key input at all (B no longer punches, D-pad up no longer opens the phone) until you let go of the buttons. Native DualSense under every runtime, LARP included (VIper 707533a1).

## v0.2.4

- **Controller menus**: this mod's menu now works with a controller, a native DualSense included. Press **L3 + R3** to open it (with several mods, pick it in the "VIper Mods" list); the D-pad or left stick moves, A / Cross selects, B / Circle goes back, LB / RB change pages, and L3 + R3 closes it. `[viper] pad_menu = false` in its settings turns this off (VIper aa18256e).

## v0.2.3

- Fix: weapons could show as blue pips. When a pickup's data names more than one item, the mod could take
  the wrong one (on a tie it took the last), so a weapon that comes with a magazine could be sorted into
  Magazines & Books (blue). A weapon among them now always wins, ties go to the first, and parts and ammo
  ("Extended Magazine", "Suppressor") count as Weapons & Ammo.
- Fix: White items (Unidentified, and Junk when turned on) showed blue pips with white 3D markers. White
  used the game's "neutral" pip style, which takes the game's friendly blue. The game has no white pip, so
  White items now get the game's plain pip colour on the map.
- Built on VIper framework 8711262f.

## v0.2.2

- **Fix: no more crash when the menu opens.** The previous release was built on a VIper menu change (text that shrinks to fit) that made the game crash with a "device removed" error whenever this mod's menu opened. The menu is back to the VIper 0.2.24 one; your keys and settings are kept (VIper 8711262f).

## v0.2.1

- Built on VIper framework 9d713180: menu text that is too long now shrinks, then ends in "…".
- No change to what the mod does or to its keys.

## v0.2.0

- Repository created from the VIper monorepo (`mods/examples/collectibles-highlighter`). Same behaviour as the
  store's v0.2.0.
