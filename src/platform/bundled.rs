//! The `nex-host` builds compiled into the app, for the phones: they have no folder of builds
//! beside them to install from (see `build.rs`, which bundles them, and `remote::host`).

/// The bundled `nex-host` for `triple`, if this app carries one.
#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn bundled_nex_host(triple: &str) -> Option<&'static [u8]> {
    let bytes: &'static [u8] = match triple {
        "x86_64-unknown-linux-musl" => include_bytes!(concat!(env!("OUT_DIR"), "/nex-host-x86_64-unknown-linux-musl")),
        "aarch64-unknown-linux-musl" => include_bytes!(concat!(env!("OUT_DIR"), "/nex-host-aarch64-unknown-linux-musl")),
        "aarch64-apple-darwin" => include_bytes!(concat!(env!("OUT_DIR"), "/nex-host-aarch64-apple-darwin")),
        "x86_64-apple-darwin" => include_bytes!(concat!(env!("OUT_DIR"), "/nex-host-x86_64-apple-darwin")),
        _ => return None,
    };
    // `build.rs` leaves the file empty when there was no build to bundle.
    (!bytes.is_empty()).then_some(bytes)
}

/// Desktops install from the builds next to nex (`remote::host::local_binary`).
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn bundled_nex_host(_triple: &str) -> Option<&'static [u8]> {
    None
}
