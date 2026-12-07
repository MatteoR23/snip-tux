//! Wayland clipboard owner using `wlr-data-control`.
//!
//! A normal Wayland client can take the selection only with an input serial,
//! which a background supervisor does not have. Compositors that implement
//! `zwlr_data_control_manager_v1` (KWin does) let a trusted client set the
//! selection without a serial: this is the protocol clipboard managers use.
//!
//! The owner holds the PNG in memory and writes it to the fd the requestor
//! passes on `send`. `cancelled` means another client took the selection, so
//! the bytes are released.

use std::fs::File;
use std::io::Write as _;
use std::os::fd::OwnedFd;
use std::rc::Rc;

use anyhow::{Context, Result, bail};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_registry, wl_seat};
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle};
use wayland_protocols_wlr::data_control::v1::client::{
    zwlr_data_control_device_v1::{Event as DeviceEvent, ZwlrDataControlDeviceV1},
    zwlr_data_control_manager_v1::ZwlrDataControlManagerV1,
    zwlr_data_control_offer_v1::{Event as OfferEvent, ZwlrDataControlOfferV1},
    zwlr_data_control_source_v1::{Event as SourceEvent, ZwlrDataControlSourceV1},
};

/// The image held for the next paste.
struct State {
    png: Option<Rc<Vec<u8>>>,
}

pub struct Owner {
    connection: Connection,
    queue: EventQueue<State>,
    state: State,
    manager: ZwlrDataControlManagerV1,
    device: ZwlrDataControlDeviceV1,
    source: ZwlrDataControlSourceV1,
}

impl Owner {
    pub fn connect() -> Result<Self> {
        let connection =
            Connection::connect_to_env().context("connecting to the Wayland display")?;
        let (globals, queue) =
            registry_queue_init::<State>(&connection).context("reading the Wayland registry")?;
        let qh = queue.handle();

        let manager: ZwlrDataControlManagerV1 = globals
            .bind(&qh, 1..=2, ())
            .context("the compositor does not offer wlr-data-control")?;
        let seat: wl_seat::WlSeat = globals
            .bind(&qh, 1..=9, ())
            .context("the compositor has no seat")?;

        let device = manager.get_data_device(&seat, &qh, ());
        let source = manager.create_data_source(&qh, ());
        source.offer("image/png".to_owned());
        connection
            .flush()
            .context("flushing the Wayland clipboard setup")?;

        Ok(Self {
            connection,
            queue,
            state: State { png: None },
            manager,
            device,
            source,
        })
    }

    pub fn fd(&self) -> Result<OwnedFd> {
        self.connection
            .backend()
            .poll_fd()
            .try_clone_to_owned()
            .context("cloning the Wayland socket descriptor")
    }

    pub fn offer(&mut self, png: Vec<u8>) -> Result<()> {
        if png.is_empty() {
            bail!("nothing to offer: the image is empty");
        }
        self.state.png = Some(Rc::new(png));
        self.source.offer("image/png".to_owned());
        self.device.set_selection(Some(&self.source));
        self.connection
            .flush()
            .context("claiming the Wayland selection")?;
        Ok(())
    }

    pub fn dispatch(&mut self) -> bool {
        if let Some(guard) = self.connection.prepare_read() {
            if let Err(error) = guard.read() {
                tracing::warn!("the Wayland connection reported an error: {error}");
                return false;
            }
        }
        if let Err(error) = self.queue.dispatch_pending(&mut self.state) {
            tracing::warn!("cannot dispatch Wayland clipboard events: {error}");
            return false;
        }
        true
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        self.source.destroy();
        self.device.destroy();
        self.manager.destroy();
        let _ = self.connection.flush();
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for State {
    fn event(
        _: &mut Self,
        _: &wl_seat::WlSeat,
        _: wl_seat::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwlrDataControlManagerV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &ZwlrDataControlManagerV1,
        _: wayland_protocols_wlr::data_control::v1::client::zwlr_data_control_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwlrDataControlOfferV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &ZwlrDataControlOfferV1,
        _: OfferEvent,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwlrDataControlDeviceV1, ()> for State {
    fn event_created_child(
        opcode: u16,
        qhandle: &QueueHandle<Self>,
    ) -> std::sync::Arc<dyn wayland_client::backend::ObjectData> {
        match opcode {
            0 => qhandle.make_data::<ZwlrDataControlOfferV1, ()>(()),
            _ => panic!("unexpected zwlr_data_control_device_v1 child opcode {opcode}"),
        }
    }

    fn event(
        _state: &mut Self,
        _: &ZwlrDataControlDeviceV1,
        event: DeviceEvent,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            // We only offer, never read other clients' selections.
            DeviceEvent::DataOffer { id } => id.destroy(),
            DeviceEvent::Finished => {
                tracing::warn!("the Wayland data-control device was destroyed");
            }
            _ => {}
        }
    }
}

impl Dispatch<ZwlrDataControlSourceV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwlrDataControlSourceV1,
        event: SourceEvent,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            SourceEvent::Send { mime_type, fd } => {
                if mime_type != "image/png" {
                    return;
                }
                let Some(png) = &state.png else {
                    return;
                };
                let mut file = File::from(fd);
                if let Err(error) = file.write_all(png) {
                    tracing::warn!("cannot write the clipboard image: {error}");
                }
            }
            SourceEvent::Cancelled => state.png = None,
            _ => {}
        }
    }
}
