use std::borrow::Cow;
use std::slice;
use std::time::Instant;

use clumsy_core::{BackendError, Direction, Packet, PacketBackend, PacketMetadata};
use windivert::{
    address::WinDivertAddress,
    error::{WinDivertError, WinDivertOpenError},
    layer::NetworkLayer,
    packet::WinDivertPacket,
    prelude::{WinDivertFlags, WinDivertParam},
    WinDivert,
};

const QUEUE_LEN: u64 = 2 << 10;
const QUEUE_TIME: u64 = 2 << 9;
const POLL_MS: u32 = 20;
const MAX_PACKET: usize = 0xFFFF;

#[derive(Default)]
pub struct WinDivertBackend {
    handle: Option<WinDivert<NetworkLayer>>,
    buffer: Vec<u8>,
    next_id: u64,
}

impl WinDivertBackend {
    pub fn new() -> Self {
        Self::default()
    }
}

impl PacketBackend for WinDivertBackend {
    fn open(&mut self, filter: &str) -> Result<(), BackendError> {
        let handle = WinDivert::<NetworkLayer>::network(filter, 0, WinDivertFlags::default())
            .map_err(|err| match err {
                WinDivertError::Open(WinDivertOpenError::InvalidParameter) => {
                    BackendError::Open("filter syntax error".to_owned())
                }
                other => BackendError::Open(format!(
                    "{other}. Make sure the application runs as Administrator."
                )),
            })?;

        handle
            .set_param(WinDivertParam::QueueLength, QUEUE_LEN)
            .map_err(|err| BackendError::Open(format!("failed to set queue length: {err}")))?;
        handle
            .set_param(WinDivertParam::QueueTime, QUEUE_TIME)
            .map_err(|err| BackendError::Open(format!("failed to set queue time: {err}")))?;

        self.buffer = vec![0u8; MAX_PACKET];
        self.handle = Some(handle);
        Ok(())
    }

    fn recv(&mut self) -> Result<Option<Packet>, BackendError> {
        let handle = self
            .handle
            .as_ref()
            .ok_or_else(|| BackendError::Recv("backend is not open".to_owned()))?;
        let Some(received) = handle
            .recv_wait(&mut self.buffer, POLL_MS)
            .map_err(|err| BackendError::Recv(err.to_string()))?
        else {
            return Ok(None);
        };

        let WinDivertPacket { address, data } = received;
        let direction = if address.outbound() {
            Direction::Outbound
        } else {
            Direction::Inbound
        };
        let backend_data = address_as_bytes(&address);
        let id = self.next_id;
        self.next_id += 1;

        Ok(Some(Packet {
            id,
            bytes: data.into_owned(),
            meta: PacketMetadata {
                direction,
                timestamp: Instant::now(),
                backend_data,
            },
        }))
    }

    fn send(&mut self, packet: Packet) -> Result<(), BackendError> {
        let handle = self
            .handle
            .as_ref()
            .ok_or_else(|| BackendError::Send("backend is not open".to_owned()))?;
        // WinDivertAddress::new() zeroes the address; overwrite every byte with the captured one.
        let mut address = unsafe { WinDivertAddress::<NetworkLayer>::new() };
        set_address_from_bytes(&mut address, &packet.meta.backend_data)?;
        let outgoing = WinDivertPacket {
            address,
            data: Cow::Borrowed(&packet.bytes),
        };
        handle
            .send(&outgoing)
            .map_err(|err| BackendError::Send(err.to_string()))?;
        Ok(())
    }

    fn close(&mut self) -> Result<(), BackendError> {
        if let Some(handle) = self.handle.take() {
            handle.close();
        }
        Ok(())
    }
}

fn address_as_bytes<A, T>(address: &A) -> Vec<u8>
where
    A: AsRef<T>,
    T: Sized,
{
    let raw = address.as_ref();
    // WINDIVERT_ADDRESS is a plain C struct of POD fields.
    let bytes = unsafe { slice::from_raw_parts(raw as *const T as *const u8, std::mem::size_of::<T>()) };
    bytes.to_vec()
}

fn set_address_from_bytes<A, T>(address: &mut A, bytes: &[u8]) -> Result<(), BackendError>
where
    A: AsMut<T>,
    T: Sized,
{
    let raw = address.as_mut();
    let dst = unsafe {
        slice::from_raw_parts_mut(raw as *mut T as *mut u8, std::mem::size_of::<T>())
    };
    if dst.len() != bytes.len() {
        return Err(BackendError::Send("invalid WinDivert address metadata".to_owned()));
    }
    dst.copy_from_slice(bytes);
    Ok(())
}
