//! The compositor's events: the `Dispatch` impls that feed `State`.

use std::io::Write;
use std::sync::atomic::Ordering;

use wayland_client::protocol::wl_buffer::WlBuffer;
use wayland_client::protocol::wl_compositor::WlCompositor;
use wayland_client::protocol::wl_data_device::{self, WlDataDevice};
use wayland_client::protocol::wl_data_device_manager::{DndAction, WlDataDeviceManager};
use wayland_client::protocol::wl_data_offer::{self, WlDataOffer};
use wayland_client::protocol::wl_data_source::{self, WlDataSource};
use wayland_client::protocol::wl_pointer::{self, WlPointer};
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::protocol::wl_seat::{self, Capability, WlSeat};
use wayland_client::protocol::wl_shm::WlShm;
use wayland_client::protocol::wl_shm_pool::WlShmPool;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::protocol::wl_touch::{self, WlTouch};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, WEnum};

use crate::platform::dnd_log as log;
use crate::platform::linux::dnd::{Dest, OfferData, SourceData, State, URI_LIST, lock};

impl Dispatch<WlRegistry, ()> for State {
    fn event(state: &mut Self, registry: &WlRegistry, event: wl_registry::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
        if let wl_registry::Event::Global { name, interface, version } = event {
            match interface.as_str() {
                "wl_seat" if state.seat.is_none() => state.seat = Some(registry.bind(name, version.min(5), qh, ())),
                "wl_data_device_manager" if state.manager.is_none() => state.manager = Some(registry.bind(name, version.min(3), qh, ())),
                "wl_compositor" if state.compositor.is_none() => state.compositor = Some(registry.bind(name, version.min(5), qh, ())),
                "wl_shm" if state.shm.is_none() => state.shm = Some(registry.bind(name, 1, qh, ())),
                _ => {}
            }
        }
    }
}

impl Dispatch<WlSeat, ()> for State {
    fn event(state: &mut Self, seat: &WlSeat, event: wl_seat::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
        let wl_seat::Event::Capabilities { capabilities: WEnum::Value(caps) } = event else { return };
        if caps.contains(Capability::Pointer) {
            state.pointer.get_or_insert_with(|| seat.get_pointer(qh, ()));
        } else if let Some(p) = state.pointer.take() {
            p.release();
        }
        if caps.contains(Capability::Touch) {
            state.touch.get_or_insert_with(|| seat.get_touch(qh, ()));
        } else if let Some(t) = state.touch.take() {
            t.release();
        }
    }
}

impl Dispatch<WlPointer, ()> for State {
    fn event(state: &mut Self, _: &WlPointer, event: wl_pointer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_pointer::Event::Button { serial, state: WEnum::Value(wl_pointer::ButtonState::Pressed), .. } = event {
            trace!("pointer press, serial {serial}");
            lock(&state.shared).press_serial = Some(serial);
        }
    }
}

impl Dispatch<WlTouch, ()> for State {
    fn event(state: &mut Self, _: &WlTouch, event: wl_touch::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            wl_touch::Event::Down { serial, id, x, y, .. } => {
                trace!("touch down #{id} at ({x:.0}, {y:.0}), serial {serial}");
                lock(&state.shared).press_serial = Some(serial);
            }
            wl_touch::Event::Up { id, .. } => trace!("touch up #{id}"),
            wl_touch::Event::Cancel => trace!("touch cancel"),
            _ => {}
        }
    }
}

/// Objects for the drag icon, whose events need nothing done.
macro_rules! ignore_events {
    ($($t:ty),*) => {$(
        impl Dispatch<$t, ()> for State {
            fn event(_: &mut Self, _: &$t, _: <$t as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
        }
    )*};
}
ignore_events!(WlCompositor, WlShm, WlShmPool, WlSurface, WlBuffer);

impl Dispatch<WlDataDeviceManager, ()> for State {
    fn event(_: &mut Self, _: &WlDataDeviceManager, _: <WlDataDeviceManager as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<WlDataDevice, ()> for State {
    fn event(state: &mut Self, _: &WlDataDevice, event: wl_data_device::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            wl_data_device::Event::Enter { serial, x, y, id, .. } => {
                let Some(offer) = id else { return };
                let data = offer.data::<OfferData>();
                let files = data.is_some_and(|d| d.uris.load(Ordering::Relaxed));
                let image = data.and_then(OfferData::image_type).map(|(mime, _)| mime);
                trace!("drag entered at ({x:.0}, {y:.0}), files: {files}, image: {image:?}");
                let Some(mime) = (if files { Some(URI_LIST.to_string()) } else { image }) else {
                    offer.accept(serial, None);
                    offer.destroy();
                    return;
                };
                offer.accept(serial, Some(mime));
                if offer.version() >= 3 {
                    // Files dropped on an explorer move there, as they do within the window
                    // (Ctrl copies; see `App::file_drops`). A terminal just types their paths.
                    offer.set_actions(DndAction::Copy | DndAction::Move, DndAction::Move);
                }
                if let Some(old) = state.offer.replace(offer) {
                    old.destroy();
                }
                state.track((x, y));
            }
            wl_data_device::Event::Motion { x, y, .. } => {
                if state.offer.is_some() {
                    state.track((x, y));
                }
            }
            wl_data_device::Event::Leave => {
                trace!("drag left");
                if let Some(offer) = state.offer.take() {
                    offer.destroy();
                }
                state.end_drag();
            }
            wl_data_device::Event::Drop => {
                let at = state.at;
                trace!("drop at {at:?}, files: {}", state.offer.is_some());
                if let (Some(offer), Some(at)) = (state.offer.take(), at) {
                    let dest = if lock(&state.shared).on_window(at) {
                        Some(Dest::Here(at))
                    } else {
                        state.relay_target(at).map(|(pid, at)| Dest::Relay(pid, at))
                    };
                    trace!(
                        "dropping to {}",
                        match &dest {
                            Some(Dest::Here(_)) => "this window".to_string(),
                            Some(Dest::Relay(pid, _)) => format!("nex {pid}"),
                            None => "nowhere".to_string(),
                        }
                    );
                    match dest {
                        Some(dest) => state.receive_drop(offer, dest),
                        // Off the window and not over another nex: nothing takes it.
                        None => offer.destroy(),
                    }
                }
                // The drop message ends the hover over a relayed-to window.
                state.relaying_to = None;
                state.end_drag();
            }
            wl_data_device::Event::Selection { id } => {
                trace!("clipboard offered: {}", id.is_some());
                if let Some(old) = std::mem::replace(&mut lock(&state.shared).selection, id) {
                    old.destroy();
                }
            }
            _ => {}
        }
    }

    wayland_client::event_created_child!(State, WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, OfferData::default()),
    ]);
}

impl Dispatch<WlDataOffer, OfferData> for State {
    fn event(_: &mut Self, _: &WlDataOffer, event: wl_data_offer::Event, data: &OfferData, _: &Connection, _: &QueueHandle<Self>) {
        match event {
            wl_data_offer::Event::Offer { mime_type } => {
                if mime_type == URI_LIST {
                    data.uris.store(true, Ordering::Relaxed);
                }
                lock(&data.types).push(mime_type);
            }
            wl_data_offer::Event::Action { dnd_action: WEnum::Value(action) } => {
                trace!("offer: compositor chose {action:?}");
                data.action.store(action.bits(), Ordering::Relaxed);
            }
            wl_data_offer::Event::SourceActions { source_actions } => trace!("offer: source allows {source_actions:?}"),
            _ => {}
        }
    }
}

impl Dispatch<WlDataSource, SourceData> for State {
    fn event(state: &mut Self, source: &WlDataSource, event: wl_data_source::Event, data: &SourceData, _: &Connection, _: &QueueHandle<Self>) {
        trace!("source: {event:?}");
        match event {
            wl_data_source::Event::Send { mime_type, fd } => {
                let body = if mime_type == URI_LIST { &data.uri_list } else { &data.text };
                let _ = std::fs::File::from(fd).write_all(body.as_bytes());
            }
            wl_data_source::Event::Cancelled | wl_data_source::Event::DndFinished => {
                if let Some(icon) = lock(&data.icon).take() {
                    icon.destroy();
                }
                source.destroy();
                let _ = state.conn.flush();
                // If the receiver moved the files, they're gone from the listings here.
                crate::file_explorer::files_changed();
                state.ctx.request_repaint();
            }
            _ => {}
        }
    }
}
