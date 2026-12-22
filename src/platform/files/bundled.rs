//! The `nex-host` builds compiled into the app, for the phones: they have no folder of builds
//! beside them to install from (see `build.rs`, which bundles them, and `remote::host`).
//!
//! `build.rs`'s `TRIPLES` is the one list of bundled triples; it is generated into
//! `OUT_DIR/bundled_nex_host.rs` as the `match` included below.

#[cfg(any(target_os = "android", target_os = "ios"))]
include!(concat!(env!("OUT_DIR"), "/bundled_nex_host.rs"));

/// The bundled `nex-host` for `triple`, if this app carries one.
#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn bundled_nex_host(triple: &str) -> Option<&'static [u8]> {
    let bytes = bundled_bytes(triple);
    // `build.rs` leaves the file empty when there was no build to bundle.
    (!bytes.is_empty()).then_some(bytes)
}

/// Desktops install from the builds next to nex (`remote::host::local_binary`).
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn bundled_nex_host(_triple: &str) -> Option<&'static [u8]> {
    None
}
