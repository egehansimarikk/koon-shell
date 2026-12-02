//! Print what the shell sees on this machine: config, applications and
//! their icons, network, battery and volume.
//!
//!     cargo run -p koon-core --example inspect [search query]

use koon_core::{audio, config::Config, dbus, desktop, icons};

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let config = Config::load();
    println!("config: {:?}\n", config.dock);

    let entries = desktop::load_all();
    let query = std::env::args().nth(1).unwrap_or_default();
    let hits = desktop::search(&entries, &query);
    println!(
        "{} applications, {} matching {query:?}:",
        entries.len(),
        hits.len()
    );
    for &i in hits.iter().take(15) {
        let e = &entries[i];
        let icon = e.icon.as_deref().and_then(|n| icons::lookup(n, 48));
        println!(
            "  {:<32} {:<40} {}",
            e.name,
            e.id,
            icon.map(|p| p.display().to_string())
                .unwrap_or("<no icon>".into())
        );
    }
    let missing = entries
        .iter()
        .filter(|e| {
            e.icon
                .as_deref()
                .and_then(|n| icons::lookup(n, 48))
                .is_none()
        })
        .count();
    println!(
        "icons resolved: {}/{}\n",
        entries.len() - missing,
        entries.len()
    );

    let pinned: Vec<_> = config
        .dock
        .pinned
        .iter()
        .filter(|id| entries.iter().any(|e| &e.id == *id))
        .collect();
    println!("pinned & installed: {pinned:?}");
    println!("network: {:?}", dbus::network::status().await);
    println!("battery: {:?}", dbus::battery::status().await);
    println!("volume:  {:?}", audio::get().await);
}
