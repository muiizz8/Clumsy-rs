//! Linux NFQUEUE backend over the netfilter netlink protocol (NETLINK_NETFILTER).
//!
//! Packet selection is configured with nftables/iptables rules that direct traffic
//! to a queue number; `filter` is that queue number (e.g. "0" or "queue=0").

use std::io::ErrorKind;
use std::mem::size_of;
use std::time::Instant;

use clumsy_core::{BackendError, Direction, Packet, PacketBackend, PacketMetadata};
use libc::{
    c_int, c_short, AF_NETLINK, EWOULDBLOCK, MSG_DONTWAIT, NFNETLINK_V0, NFNL_SUBSYS_QUEUE,
    NFQA_CFG_CMD, NFQA_CFG_PARAMS, NFQA_CFG_QUEUE_MAXLEN, NFQA_PACKET_HDR, NFQA_PAYLOAD,
    NFQA_VERDICT_HDR, NFQNL_CFG_CMD_BIND, NFQNL_CFG_CMD_UNBIND, NFQNL_COPY_PACKET,
    NFQNL_MSG_CONFIG, NFQNL_MSG_PACKET, NFQNL_MSG_VERDICT, NF_ACCEPT, NF_INET_LOCAL_IN,
    NF_INET_PRE_ROUTING, NLMSG_ERROR, NLM_F_ACK, NLM_F_REQUEST, POLLIN,
};

const POLL_MS: c_int = 20;
const ACK_TIMEOUT_MS: c_int = 1000;
const RECV_BUF_LEN: usize = 65536;
const NLMSG_HDRLEN: usize = 16;
const NFGENMSG_LEN: usize = 4;
const NLATTR_HDRLEN: usize = 4;
// Kernel's NFQNL_MAX_COPY_RANGE (u16 attribute length minus its 4-byte header).
const COPY_RANGE: u32 = 0xffff - NLATTR_HDRLEN as u32;
const QUEUE_MAXLEN: u32 = 1024;
// Backend metadata layout: packet_id (u32 BE), hook (u8), original length (u32 BE),
// original FNV-1a hash (u32 BE). The last two let send() skip NFQA_PAYLOAD when
// no module modified the packet.
const META_LEN: usize = 13;

fn nfnl_msg_type(op: c_int) -> u16 {
    ((NFNL_SUBSYS_QUEUE as u16) << 8) | op as u16
}

fn align4(len: usize) -> usize {
    (len + 3) & !3
}

#[derive(Default)]
pub struct NfqueueBackend {
    fd: Option<c_int>,
    queue_num: u16,
    seq: u32,
    next_id: u64,
    /// A packet message that arrived while waiting for the bind ACK.
    pending: Option<Vec<u8>>,
}

impl NfqueueBackend {
    pub fn new() -> Self {
        Self::default()
    }
}

impl PacketBackend for NfqueueBackend {
    fn open(&mut self, filter: &str) -> Result<(), BackendError> {
        let queue_num = parse_filter(filter)?;
        if self.fd.is_some() {
            return Err(BackendError::Open("backend is already open".to_owned()));
        }

        let fd = unsafe { libc::socket(AF_NETLINK, libc::SOCK_RAW, libc::NETLINK_NETFILTER) };
        if fd < 0 {
            return Err(BackendError::Open(format!(
                "failed to open netfilter netlink socket: {}",
                last_error()
            )));
        }

        let result = bind_and_configure(fd, queue_num, &mut self.seq);
        match result {
            Ok(pending) => {
                self.fd = Some(fd);
                self.queue_num = queue_num;
                self.pending = pending;
                Ok(())
            }
            Err(err) => {
                unsafe { libc::close(fd) };
                Err(err)
            }
        }
    }

    fn recv(&mut self) -> Result<Option<Packet>, BackendError> {
        let fd = self
            .fd
            .ok_or_else(|| BackendError::Recv("backend is not open".to_owned()))?;
        let raw = match self.pending.take() {
            Some(raw) => raw,
            None => {
                if !wait_readable(fd, POLL_MS)? {
                    return Ok(None);
                }
                let mut buf = vec![0u8; RECV_BUF_LEN];
                let len =
                    unsafe { libc::recv(fd, buf.as_mut_ptr().cast(), buf.len(), MSG_DONTWAIT) };
                if len < 0 {
                    let err = std::io::Error::last_os_error();
                    if err.kind() == ErrorKind::Interrupted
                        || err.raw_os_error() == Some(EWOULDBLOCK)
                    {
                        return Ok(None);
                    }
                    return Err(BackendError::Recv(err.to_string()));
                }
                buf.truncate(len as usize);
                buf
            }
        };

        let (id, hook, bytes) = match decode_packet_datagram(&raw) {
            Some(decoded) => decoded,
            None => return Ok(None),
        };
        let direction = direction_for_hook(hook);
        let backend_data = encode_meta(id, hook, &bytes);
        let packet_id = self.next_id;
        self.next_id += 1;

        Ok(Some(Packet {
            id: packet_id,
            bytes,
            meta: PacketMetadata {
                direction,
                timestamp: Instant::now(),
                backend_data,
            },
        }))
    }

    // shortcut: one NFQUEUE verdict per captured packet, so the Duplicate module
    // cannot create extra copies on Linux; upgrade with AF_PACKET reinjection if needed.
    fn send(&mut self, packet: Packet) -> Result<(), BackendError> {
        let fd = self
            .fd
            .ok_or_else(|| BackendError::Send("backend is not open".to_owned()))?;
        let (id, _hook, orig_len, orig_hash) = decode_meta(&packet.meta.backend_data)?;

        let mut attrs = vec![(
            NFQA_VERDICT_HDR,
            [NF_ACCEPT.to_be_bytes(), id.to_be_bytes()].concat(),
        )];
        // Only pass modified bytes back to the kernel; unmodified packets keep
        // their original checksums and GSO state.
        if packet.bytes.len() as u32 != orig_len || fnv1a(&packet.bytes) != orig_hash {
            attrs.push((NFQA_PAYLOAD, packet.bytes));
        }

        self.seq = self.seq.wrapping_add(1);
        let msg = build_message(
            NFQNL_MSG_VERDICT,
            NLM_F_REQUEST,
            self.seq,
            self.queue_num,
            &attrs,
        );
        send_to_kernel(fd, &msg).map_err(|err| BackendError::Send(err.to_string()))
    }

    fn close(&mut self) -> Result<(), BackendError> {
        if let Some(fd) = self.fd.take() {
            self.pending = None;
            self.seq = self.seq.wrapping_add(1);
            let unbind = build_message(
                NFQNL_MSG_CONFIG,
                NLM_F_REQUEST,
                self.seq,
                self.queue_num,
                &[(NFQA_CFG_CMD, vec![NFQNL_CFG_CMD_UNBIND as u8, 0, 0, 0])],
            );
            let _ = send_to_kernel(fd, &unbind);
            unsafe { libc::close(fd) };
        }
        Ok(())
    }
}

fn last_error() -> String {
    std::io::Error::last_os_error().to_string()
}

fn bind_and_configure(
    fd: c_int,
    queue_num: u16,
    seq: &mut u32,
) -> Result<Option<Vec<u8>>, BackendError> {
    let mut local: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
    local.nl_family = AF_NETLINK as u16;
    let rc = unsafe {
        libc::bind(
            fd,
            (&local as *const libc::sockaddr_nl).cast(),
            size_of::<libc::sockaddr_nl>() as libc::socklen_t,
        )
    };
    if rc < 0 {
        return Err(BackendError::Open(format!(
            "failed to bind netlink socket: {}",
            last_error()
        )));
    }

    let cmd = [NFQNL_CFG_CMD_BIND as u8, 0, 0, 0];
    let mut params = COPY_RANGE.to_be_bytes().to_vec();
    params.push(NFQNL_COPY_PACKET as u8);
    *seq = seq.wrapping_add(1);
    let config = build_message(
        NFQNL_MSG_CONFIG,
        NLM_F_REQUEST | NLM_F_ACK,
        *seq,
        queue_num,
        &[
            (NFQA_CFG_CMD, cmd.to_vec()),
            (NFQA_CFG_PARAMS, params),
            (NFQA_CFG_QUEUE_MAXLEN, QUEUE_MAXLEN.to_be_bytes().to_vec()),
        ],
    );
    send_to_kernel(fd, &config).map_err(|err| {
        BackendError::Open(format!(
            "failed to configure NFQUEUE {queue_num}: {err}. Run as root (or with CAP_NET_ADMIN) and ensure nfnetlink_queue is loaded (modprobe nfnetlink_queue)."
        ))
    })?;

    wait_for_ack(fd, ACK_TIMEOUT_MS, queue_num)
}

fn send_to_kernel(fd: c_int, msg: &[u8]) -> Result<(), String> {
    let mut kernel: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
    kernel.nl_family = AF_NETLINK as u16;
    let rc = unsafe {
        libc::sendto(
            fd,
            msg.as_ptr().cast(),
            msg.len(),
            0,
            (&kernel as *const libc::sockaddr_nl).cast(),
            size_of::<libc::sockaddr_nl>() as libc::socklen_t,
        )
    };
    if rc < 0 {
        Err(last_error())
    } else {
        Ok(())
    }
}

fn wait_readable(fd: c_int, timeout_ms: c_int) -> Result<bool, BackendError> {
    loop {
        let mut pfd = libc::pollfd {
            fd,
            events: POLLIN as c_short,
            revents: 0,
        };
        let rc = unsafe { libc::poll(&mut pfd, 1, timeout_ms) };
        if rc < 0 {
            if std::io::Error::last_os_error().kind() == ErrorKind::Interrupted {
                continue;
            }
            return Err(BackendError::Recv(format!("poll failed: {}", last_error())));
        }
        return Ok(rc > 0 && (pfd.revents & POLLIN as c_short) != 0);
    }
}

fn wait_for_ack(fd: c_int, timeout_ms: c_int, queue_num: u16) -> Result<Option<Vec<u8>>, BackendError> {
    let deadline = Instant::now() + std::time::Duration::from_millis(timeout_ms as u64);
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(BackendError::Open(
                "timed out waiting for NFQUEUE bind ACK".to_owned(),
            ));
        }
        if !wait_readable(fd, remaining.as_millis().min(c_int::MAX as u128) as c_int)? {
            return Err(BackendError::Open(
                "timed out waiting for NFQUEUE bind ACK".to_owned(),
            ));
        }
        let mut buf = vec![0u8; RECV_BUF_LEN];
        let len = unsafe { libc::recv(fd, buf.as_mut_ptr().cast(), buf.len(), MSG_DONTWAIT) };
        if len < 0 {
            let err = std::io::Error::last_os_error();
            if err.kind() == ErrorKind::Interrupted || err.raw_os_error() == Some(EWOULDBLOCK) {
                continue;
            }
            return Err(BackendError::Open(format!(
                "failed to read bind ACK: {err}"
            )));
        }
        buf.truncate(len as usize);
        match ack_status(&buf) {
            Some(0) => return Ok(None),
            Some(errno) => {
                return Err(BackendError::Open(format!(
                    "cannot bind NFQUEUE {queue_num} (error {errno}: {}). Run as root (or with CAP_NET_ADMIN) and ensure nfnetlink_queue is loaded (modprobe nfnetlink_queue).",
                    std::io::Error::from_raw_os_error(-errno)
                )));
            }
            None => {
                // A queued packet can arrive before the ACK; keep it for recv().
                if is_packet_message(&buf) {
                    return Ok(Some(buf));
                }
            }
        }
    }
}

pub(crate) fn parse_filter(filter: &str) -> Result<u16, BackendError> {
    let value = filter.trim();
    let numeric = value
        .strip_prefix("queue=")
        .or_else(|| value.strip_prefix("nfqueue="))
        .unwrap_or(value);
    match numeric.parse::<u16>() {
        Ok(num) => Ok(num),
        Err(_) => Err(BackendError::Open(format!(
            "Linux filter must be an NFQUEUE number (e.g. \"0\" or \"queue=0\"); \
             packet matching is configured with nftables/iptables. Got: {filter:?}"
        ))),
    }
}

fn push_attr(out: &mut Vec<u8>, kind: c_int, value: &[u8]) {
    let len = NLATTR_HDRLEN + value.len();
    out.extend_from_slice(&(len as u16).to_ne_bytes());
    out.extend_from_slice(&((kind as u16) & 0x3fff).to_ne_bytes());
    out.extend_from_slice(value);
    out.resize(align4(out.len()), 0);
}

fn build_message(
    op: c_int,
    flags: c_int,
    seq: u32,
    queue_num: u16,
    attrs: &[(c_int, Vec<u8>)],
) -> Vec<u8> {
    let mut body = Vec::new();
    body.push(0); // nfgen_family = AF_UNSPEC
    body.push(NFNETLINK_V0 as u8);
    body.extend_from_slice(&queue_num.to_be_bytes());
    for (kind, value) in attrs {
        push_attr(&mut body, *kind, value);
    }

    let mut msg = Vec::with_capacity(NLMSG_HDRLEN + body.len());
    msg.extend_from_slice(&((NLMSG_HDRLEN + body.len()) as u32).to_ne_bytes());
    msg.extend_from_slice(&nfnl_msg_type(op).to_ne_bytes());
    msg.extend_from_slice(&(flags as u16).to_ne_bytes());
    msg.extend_from_slice(&seq.to_ne_bytes());
    msg.extend_from_slice(&0u32.to_ne_bytes()); // nlmsg_pid = kernel
    msg.extend_from_slice(&body);
    msg
}

fn nlmsg_type(msg: &[u8]) -> Option<u16> {
    (msg.len() >= NLMSG_HDRLEN).then(|| u16::from_ne_bytes([msg[4], msg[5]]))
}

fn is_packet_message(msg: &[u8]) -> bool {
    nlmsg_type(msg) == Some(nfnl_msg_type(NFQNL_MSG_PACKET))
}

fn ack_status(msg: &[u8]) -> Option<i32> {
    if nlmsg_type(msg) != Some(NLMSG_ERROR as u16) || msg.len() < NLMSG_HDRLEN + size_of::<i32>() {
        return None;
    }
    Some(i32::from_ne_bytes(
        msg[NLMSG_HDRLEN..NLMSG_HDRLEN + 4].try_into().unwrap(),
    ))
}

fn decode_packet_datagram(raw: &[u8]) -> Option<(u32, u8, Vec<u8>)> {
    let mut offset = 0usize;
    while offset + NLMSG_HDRLEN <= raw.len() {
        let len = u32::from_ne_bytes(raw[offset..offset + 4].try_into().unwrap()) as usize;
        if len < NLMSG_HDRLEN || offset + len > raw.len() {
            break;
        }
        let msg = &raw[offset..offset + len];
        if is_packet_message(msg) {
            return parse_packet_message(msg).ok();
        }
        if ack_status(msg).is_some_and(|err| err != 0) {
            return None;
        }
        offset += align4(len);
    }
    None
}

fn parse_packet_message(msg: &[u8]) -> Result<(u32, u8, Vec<u8>), BackendError> {
    let mut rest = msg
        .get(NLMSG_HDRLEN + NFGENMSG_LEN..)
        .ok_or_else(|| BackendError::Recv("short NFQUEUE packet message".to_owned()))?;
    let mut header = None;
    let mut payload = None;

    while rest.len() >= NLATTR_HDRLEN {
        let len = u16::from_ne_bytes([rest[0], rest[1]]) as usize;
        let kind = (u16::from_ne_bytes([rest[2], rest[3]]) & 0x3fff) as c_int;
        if len < NLATTR_HDRLEN || len > rest.len() {
            return Err(BackendError::Recv(
                "malformed NFQUEUE netlink attribute".to_owned(),
            ));
        }
        let value = &rest[NLATTR_HDRLEN..len];
        match kind {
            NFQA_PACKET_HDR => {
                if value.len() < 7 {
                    return Err(BackendError::Recv("short NFQA_PACKET_HDR".to_owned()));
                }
                header = Some((
                    u32::from_be_bytes(value[0..4].try_into().unwrap()),
                    value[6],
                ));
            }
            // shortcut: NFQA_CAP_LEN/truncated packets are passed through as captured;
            // upgrade if jumbo frames or GSO > 65531 bytes need tamper/reinjection.
            NFQA_PAYLOAD => payload = Some(value.to_vec()),
            _ => {}
        }
        let padded = align4(len);
        rest = if padded >= rest.len() {
            &[]
        } else {
            &rest[padded..]
        };
    }

    let (id, hook) =
        header.ok_or_else(|| BackendError::Recv("missing NFQA_PACKET_HDR".to_owned()))?;
    let bytes = payload.ok_or_else(|| BackendError::Recv("missing NFQA_PAYLOAD".to_owned()))?;
    Ok((id, hook, bytes))
}

fn direction_for_hook(hook: u8) -> Direction {
    match hook as c_int {
        NF_INET_PRE_ROUTING | NF_INET_LOCAL_IN => Direction::Inbound,
        // FORWARD is reported as outbound; use LOCAL_IN/LOCAL_OUT hooks to
        // distinguish host-bound traffic precisely.
        _ => Direction::Outbound,
    }
}

fn fnv1a(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0x811c9dc5u32, |hash, &b| {
        (hash ^ b as u32).wrapping_mul(0x0100_0193)
    })
}

fn encode_meta(id: u32, hook: u8, bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(META_LEN);
    out.extend_from_slice(&id.to_be_bytes());
    out.push(hook);
    out.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
    out.extend_from_slice(&fnv1a(bytes).to_be_bytes());
    out
}

fn decode_meta(meta: &[u8]) -> Result<(u32, u8, u32, u32), BackendError> {
    if meta.len() != META_LEN {
        return Err(BackendError::Send(
            "invalid NFQUEUE packet metadata".to_owned(),
        ));
    }
    Ok((
        u32::from_be_bytes(meta[0..4].try_into().unwrap()),
        meta[4],
        u32::from_be_bytes(meta[5..9].try_into().unwrap()),
        u32::from_be_bytes(meta[9..13].try_into().unwrap()),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use libc::{NF_INET_FORWARD, NF_INET_LOCAL_OUT, NF_INET_POST_ROUTING};

    fn attr(kind: c_int, value: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        push_attr(&mut out, kind, value);
        out
    }

    fn packet_datagram(id: u32, hook: u8, payload: &[u8], extra: &[(c_int, Vec<u8>)]) -> Vec<u8> {
        let mut body = vec![0, NFNETLINK_V0 as u8, 0, 0]; // nfgenmsg, queue 0
        let mut hdr = id.to_be_bytes().to_vec();
        hdr.extend_from_slice(&0x0800u16.to_be_bytes()); // ETH_P_IP
        hdr.push(hook);
        body.extend_from_slice(&attr(NFQA_PACKET_HDR, &hdr));
        for (kind, value) in extra {
            body.extend_from_slice(&attr(*kind, value));
        }
        body.extend_from_slice(&attr(NFQA_PAYLOAD, payload));
        let mut msg = Vec::new();
        msg.extend_from_slice(&((NLMSG_HDRLEN + body.len()) as u32).to_ne_bytes());
        msg.extend_from_slice(&nfnl_msg_type(NFQNL_MSG_PACKET).to_ne_bytes());
        msg.extend_from_slice(&0u16.to_ne_bytes());
        msg.extend_from_slice(&1u32.to_ne_bytes());
        msg.extend_from_slice(&0u32.to_ne_bytes());
        msg.extend_from_slice(&body);
        msg
    }

    #[test]
    fn parses_queue_filter() {
        assert_eq!(parse_filter("0").unwrap(), 0);
        assert_eq!(parse_filter(" queue=7 ").unwrap(), 7);
        assert_eq!(parse_filter("nfqueue=42").unwrap(), 42);
        assert!(parse_filter("outbound and ip")
            .unwrap_err()
            .to_string()
            .contains("nftables"));
        assert!(parse_filter("99999").is_err());
    }

    #[test]
    fn config_message_has_bind_and_copy_packet_attributes() {
        let cmd = [NFQNL_CFG_CMD_BIND as u8, 0, 0, 0];
        let mut params = COPY_RANGE.to_be_bytes().to_vec();
        params.push(NFQNL_COPY_PACKET as u8);
        let msg = build_message(
            NFQNL_MSG_CONFIG,
            NLM_F_REQUEST | NLM_F_ACK,
            3,
            5,
            &[
                (NFQA_CFG_CMD, cmd.to_vec()),
                (NFQA_CFG_PARAMS, params),
                (NFQA_CFG_QUEUE_MAXLEN, QUEUE_MAXLEN.to_be_bytes().to_vec()),
            ],
        );
        assert_eq!(
            u32::from_ne_bytes(msg[0..4].try_into().unwrap()) as usize,
            msg.len()
        );
        assert_eq!(nlmsg_type(&msg), Some(nfnl_msg_type(NFQNL_MSG_CONFIG)));
        assert_eq!(
            u16::from_ne_bytes([msg[6], msg[7]]),
            (NLM_F_REQUEST | NLM_F_ACK) as u16
        );
        assert_eq!(u32::from_ne_bytes(msg[8..12].try_into().unwrap()), 3);
        assert_eq!(&msg[16..20], &[0, NFNETLINK_V0 as u8, 0, 5]);
        let body = &msg[20..];
        assert_eq!(u16::from_ne_bytes([body[0], body[1]]), 8); // 4-byte header + 4-byte cmd
        assert_eq!(
            u16::from_ne_bytes([body[2], body[3]]) as c_int,
            NFQA_CFG_CMD
        );
        assert_eq!(body[4], NFQNL_CFG_CMD_BIND as u8);
        assert_eq!(u16::from_ne_bytes([body[8], body[9]]), 9); // 4-byte header + 5-byte params
        assert_eq!(
            u16::from_ne_bytes([body[10], body[11]]) as c_int,
            NFQA_CFG_PARAMS
        );
    }

    #[test]
    fn verdict_message_uses_queue_and_packet_id() {
        let msg = build_message(
            NFQNL_MSG_VERDICT,
            NLM_F_REQUEST,
            1,
            2,
            &[(
                NFQA_VERDICT_HDR,
                [NF_ACCEPT.to_be_bytes(), 99u32.to_be_bytes()].concat(),
            )],
        );
        assert_eq!(nlmsg_type(&msg), Some(nfnl_msg_type(NFQNL_MSG_VERDICT)));
        assert_eq!(&msg[16..20], &[0, 0, 0, 2]);
        assert_eq!(u16::from_ne_bytes([msg[20], msg[21]]) as usize, 12); // verdict hdr attr
        assert_eq!(
            u16::from_ne_bytes([msg[22], msg[23]]) as c_int,
            NFQA_VERDICT_HDR
        );
        assert_eq!(&msg[24..28], &NF_ACCEPT.to_be_bytes());
        assert_eq!(&msg[28..32], &99u32.to_be_bytes());
    }

    #[test]
    fn decodes_kernel_packet_and_metadata_roundtrip() {
        let payload = vec![0x45, 0x00, 0x00, 0x14, 0xde, 0xad];
        let datagram = packet_datagram(
            0x0102_0304,
            NF_INET_LOCAL_IN as u8,
            &payload,
            &[(libc::NFQA_MARK, 7u32.to_be_bytes().to_vec())],
        );
        let (id, hook, bytes) = decode_packet_datagram(&datagram).expect("decodes packet");
        assert_eq!(id, 0x0102_0304);
        assert_eq!(hook, NF_INET_LOCAL_IN as u8);
        assert_eq!(bytes, payload);
        assert_eq!(direction_for_hook(hook), Direction::Inbound);
        assert_eq!(
            direction_for_hook(NF_INET_LOCAL_OUT as u8),
            Direction::Outbound
        );
        assert_eq!(
            direction_for_hook(NF_INET_POST_ROUTING as u8),
            Direction::Outbound
        );
        assert_eq!(
            direction_for_hook(NF_INET_FORWARD as u8),
            Direction::Outbound
        );

        let meta = encode_meta(id, hook, &bytes);
        assert_eq!(
            decode_meta(&meta).unwrap(),
            (id, hook, payload.len() as u32, fnv1a(&payload))
        );
        assert!(decode_meta(&meta[..META_LEN - 1]).is_err());
    }

    #[test]
    fn rejects_malformed_attributes() {
        let mut datagram = packet_datagram(1, 3, &[1, 2, 3, 4], &[]);
        // Corrupt the first attribute length to exceed the message.
        datagram[20] = 0xff;
        datagram[21] = 0xff;
        assert!(decode_packet_datagram(&datagram).is_none());
    }

    #[test]
    fn ack_status_detects_success_and_errors() {
        let mut ack = vec![0u8; NLMSG_HDRLEN + 20];
        let ack_len = ack.len() as u32;
        ack[0..4].copy_from_slice(&ack_len.to_ne_bytes());
        ack[4..6].copy_from_slice(&(NLMSG_ERROR as u16).to_ne_bytes());
        assert_eq!(ack_status(&ack), Some(0));
        ack[16..20].copy_from_slice(&(-1i32).to_ne_bytes());
        assert_eq!(ack_status(&ack), Some(-1));
    }

    #[test]
    fn closed_backend_reports_not_open() {
        let mut backend = NfqueueBackend::new();
        assert!(matches!(backend.recv(), Err(BackendError::Recv(_))));
        assert!(matches!(
            backend.send(Packet::new(1, vec![], Direction::Outbound, vec![])),
            Err(BackendError::Send(_))
        ));
        assert!(backend.close().is_ok());
    }
}
