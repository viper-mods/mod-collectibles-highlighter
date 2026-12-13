# Collectibles Highlighter

Scans nearby pickups, collectibles, and loot objects within a configurable radius and classifies them by the game's item data (weapons, collectibles, consumables, magazines & books, valuables, junk), and highlights each category with its own color of 3D world markers, minimap blips, and an in-game locator menu.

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
