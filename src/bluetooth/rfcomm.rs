use std::mem::size_of;
use std::time::{Duration, Instant};

use windows::core::GUID;
use windows::Win32::Networking::WinSock::{
    closesocket, connect, getsockopt, ioctlsocket, recv, select, send, socket, WSAGetLastError,
    FD_SET, FIONBIO, INVALID_SOCKET, SEND_RECV_FLAGS, SOCKADDR, SOCKET, SOCKET_ERROR,
    SOCK_STREAM, SOL_SOCKET, SO_ERROR, TIMEVAL, WSAECONNREFUSED, WSAETIMEDOUT, WSAEWOULDBLOCK,
};

use crate::protocol::aivs::{apply_aivs_frame, build_query_target_info, AivsStreamParser};
use crate::protocol::gfps::{apply_gfps_packet, GfpsStreamParser};
use crate::protocol::{HeadsetSnapshot, PairedDevice};

// AF_BTH = 32, BTHPROTO_RFCOMM = 3
const AF_BTH: u16 = 32;
const BTHPROTO_RFCOMM: i32 = 3;

const GFPS_SERVICE_GUID: GUID = GUID::from_u128(0xDF21FE2C_2515_4FDB_8886_F12C4D67927C);

#[repr(C, packed)]
#[derive(Clone, Copy)]
pub struct SockAddrBth {
    pub address_family: u16,
    pub bt_addr: u64,
    pub service_class_id: GUID,
    pub port: u32,
}

const _: () = assert!(size_of::<SockAddrBth>() == 30);

fn fd_zero(set: &mut FD_SET) {
    set.fd_count = 0;
}

fn fd_set_add(set: &mut FD_SET, sock: SOCKET) {
    if (set.fd_count as usize) < set.fd_array.len() {
        set.fd_array[set.fd_count as usize] = sock;
        set.fd_count += 1;
    }
}

fn fd_isset(set: &FD_SET, sock: SOCKET) -> bool {
    let n = set.fd_count as usize;
    set.fd_array[..n].contains(&sock)
}

pub fn connect_rfcomm_nonblocking(
    mac: u64,
    channel: i32,
    svc_guid: Option<&GUID>,
    timeout_ms: u64,
) -> Result<SOCKET, i32> {
    let s = match unsafe { socket(AF_BTH as i32, SOCK_STREAM, BTHPROTO_RFCOMM) } {
        Ok(s) if s != INVALID_SOCKET => s,
        _ => return Err(unsafe { WSAGetLastError().0 }),
    };

    let mut nb = 1u32;
    unsafe {
        ioctlsocket(s, FIONBIO, &mut nb);
    }

    let addr = SockAddrBth {
        address_family: AF_BTH,
        bt_addr: mac,
        service_class_id: svc_guid.copied().unwrap_or(GUID::zeroed()),
        port: if svc_guid.is_some() { 0 } else { channel as u32 },
    };

    let rc = unsafe {
        connect(
            s,
            (&addr as *const SockAddrBth).cast::<SOCKADDR>(),
            size_of::<SockAddrBth>() as i32,
        )
    };
    if rc == SOCKET_ERROR {
        let err = unsafe { WSAGetLastError() };
        if err != WSAEWOULDBLOCK {
            unsafe {
                closesocket(s);
            }
            return Err(err.0);
        }
        let mut wfds = FD_SET::default();
        let mut efds = FD_SET::default();
        fd_zero(&mut wfds);
        fd_zero(&mut efds);
        fd_set_add(&mut wfds, s);
        fd_set_add(&mut efds, s);
        let tv = TIMEVAL {
            tv_sec: (timeout_ms / 1000) as i32,
            tv_usec: ((timeout_ms % 1000) * 1000) as i32,
        };
        let sel = unsafe { select(0, None, Some(&mut wfds), Some(&mut efds), Some(&tv)) };
        if sel <= 0 {
            let e = if sel == 0 {
                WSAETIMEDOUT.0
            } else {
                unsafe { WSAGetLastError().0 }
            };
            unsafe {
                closesocket(s);
            }
            return Err(e);
        }
        let mut so_err = 0i32;
        let mut slen = size_of::<i32>() as i32;
        unsafe {
            getsockopt(
                s,
                SOL_SOCKET,
                SO_ERROR,
                windows::core::PSTR((&mut so_err as *mut i32).cast::<u8>()),
                &mut slen,
            );
        }
        if so_err != 0 || fd_isset(&efds, s) {
            let e = if so_err != 0 {
                so_err
            } else {
                WSAECONNREFUSED.0
            };
            unsafe {
                closesocket(s);
            }
            return Err(e);
        }
    }

    nb = 0;
    unsafe {
        ioctlsocket(s, FIONBIO, &mut nb);
    }
    Ok(s)
}

pub fn send_all_rfcomm(sock: SOCKET, data: &[u8]) -> bool {
    if sock == INVALID_SOCKET || data.is_empty() {
        return false;
    }
    let n = unsafe { send(sock, data, SEND_RECV_FLAGS(0)) };
    n == data.len() as i32
}

pub fn build_channel_candidates(dev: &PairedDevice, cached_ch: i32) -> Vec<i32> {
    const ALL: &[i32] = &[
        29, 1, 2, 3, 4, 5, 6, 8, 10, 12, 15, 16, 17, 18, 20, 22, 25, 28, 30,
    ];
    const FAST: &[i32] = &[29, 1, 2, 3, 4, 5, 15, 16];
    let mut out = Vec::new();
    let mut push_unique = |c: i32| {
        if (1..=30).contains(&c) && !out.contains(&c) {
            out.push(c);
        }
    };
    if cached_ch > 0 {
        push_unique(cached_ch);
    }
    let list = if dev.has_rcsp_uuid || dev.has_spp || dev.looks_xiaomi {
        ALL
    } else {
        FAST
    };
    for &c in list {
        push_unique(c);
    }
    out
}

pub fn try_probe_aivs_rfcomm(
    mac: u64,
    ch: i32,
    seq: u8,
    snap_out: &mut HeadsetSnapshot,
) -> Result<SOCKET, i32> {
    let s = connect_rfcomm_nonblocking(mac, ch, None, 1200)?;
    let req = build_query_target_info(seq);
    if !send_all_rfcomm(s, &req) {
        let err = unsafe { WSAGetLastError().0 };
        unsafe {
            closesocket(s);
        }
        return Err(err);
    }

    let mut parser = AivsStreamParser::new();
    let deadline = Instant::now() + Duration::from_millis(1500);
    let mut buf = [0u8; 2048];
    let mut hit = false;
    while Instant::now() < deadline {
        let rem = deadline.saturating_duration_since(Instant::now());
        if rem.is_zero() {
            break;
        }
        let mut rfds = FD_SET::default();
        fd_zero(&mut rfds);
        fd_set_add(&mut rfds, s);
        let tv = TIMEVAL {
            tv_sec: rem.as_secs() as i32,
            tv_usec: rem.subsec_micros() as i32,
        };
        if unsafe { select(0, Some(&mut rfds), None, None, Some(&tv)) } <= 0 {
            break;
        }
        let n = unsafe { recv(s, &mut buf, SEND_RECV_FLAGS(0)) };
        if n <= 0 {
            break;
        }
        for f in parser.feed(&buf[..n as usize]) {
            let _ = apply_aivs_frame(snap_out, &f);
            hit = true;
        }
        if hit {
            break;
        }
    }

    if hit {
        Ok(s)
    } else {
        unsafe {
            closesocket(s);
        }
        Err(-1)
    }
}

pub fn try_probe_gfps_rfcomm(
    mac: u64,
    cached_ch: i32,
    snap_out: &mut HeadsetSnapshot,
) -> Option<SOCKET> {
    for attempt in 0..=5 {
        let (res, ch) = if attempt == 0 {
            (
                connect_rfcomm_nonblocking(mac, 0, Some(&GFPS_SERVICE_GUID), 1200),
                0,
            )
        } else {
            let c = if attempt == 1 && (1..=5).contains(&cached_ch) {
                cached_ch
            } else {
                attempt
            };
            (connect_rfcomm_nonblocking(mac, c, None, 900), c)
        };
        let Ok(s) = res else {
            continue;
        };

        let mut parser = GfpsStreamParser::new();
        let deadline = Instant::now() + Duration::from_millis(500);
        let mut buf = [0u8; 1024];
        let mut hit = false;
        while Instant::now() < deadline {
            let rem = deadline.saturating_duration_since(Instant::now());
            if rem.is_zero() {
                break;
            }
            let mut rfds = FD_SET::default();
            fd_zero(&mut rfds);
            fd_set_add(&mut rfds, s);
            let tv = TIMEVAL {
                tv_sec: rem.as_secs() as i32,
                tv_usec: rem.subsec_micros() as i32,
            };
            if unsafe { select(0, Some(&mut rfds), None, None, Some(&tv)) } <= 0 {
                break;
            }
            let n = unsafe { recv(s, &mut buf, SEND_RECV_FLAGS(0)) };
            if n <= 0 {
                break;
            }
            for p in parser.feed(&buf[..n as usize]) {
                let _ = apply_gfps_packet(snap_out, &p);
                if (0x01..=0x08).contains(&p.group) {
                    hit = true;
                }
            }
            if hit {
                break;
            }
        }
        if hit {
            snap_out.rfcomm_channel = ch;
            return Some(s);
        }
        unsafe {
            closesocket(s);
        }
    }
    None
}
