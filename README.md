# Collectibles Highlighter / Item ESP

Automatically scans nearby pickups, collectibles, drugs, jewelry, weapons, and loot within a configurable radius and classifies them by the game's item data (weapons, collectibles, consumables & drugs, magazines & books, cash & jewelry, junk). Highlights each category with universal 3D world-space hover text ESP (item name + distance floating directly above each item on every runtime), optional minimap blips, 3D diamond beacons, and an in-game locator menu (`F10`). The 3D Hover Text overlay movie is built from `movie/` (see `movie/build.sh`).

A [VIper](https://github.com/viper-community/viper) mod for GTA VI. Install it from the mod store
in the VIper launcher.

## Building

```sh
rustup target add x86_64-pc-windows-msvc
cargo build --release --locked
```

The DLL is `target/x86_64-pc-windows-msvc/release/viper_collectibles_highlighter.dll`.

## Releasing

Bump `version` in `Cargo.toml`, add a `## v<version>` section to `CHANGELOG.md`, and merge the
change into `main` through a pull request. GitHub Actions builds and attests the DLL, and the
VIper marketplace publishes it after its checks. See
[docs/mod-repos.md](https://github.com/viper-community/viper/blob/main/docs/mod-repos.md).

Don't edit `.github/` or `CODEOWNERS`: they come from the VIper template.

## License

GPL-3.0-or-later. See `LICENSE`.

## Credits

- **RodWarrior** (`@rodwarrior`, [Discord](https://discord.com/users/211567546820722691)) — refinement feedback & playtesting
