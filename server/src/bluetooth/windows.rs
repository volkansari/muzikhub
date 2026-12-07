//! Windows RFCOMM sunucusu — Winsock `AF_BTH` soketi + SDP kaydı (`WSASetServiceW`).
//!
//! Bluetooth soketleri engelleyici iş parçacıklarıyla okunur/yazılır ve
//! `tokio::io::duplex` üzerinden asenkron oturum koduna bağlanır.

use std::mem::{size_of, zeroed};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use anyhow::bail;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use windows_sys::core::GUID;
use windows_sys::Win32::Devices::Bluetooth::{AF_BTH, BTHPROTO_RFCOMM, NS_BTH, SOCKADDR_BTH};
use windows_sys::Win32::Networking::WinSock::{
    accept, bind, closesocket, getsockname, listen, recv, send, socket, WSAGetLastError,
    WSASetServiceW, WSAStartup, CSADDR_INFO, INVALID_SOCKET, RNRSERVICE_DELETE,
    RNRSERVICE_REGISTER, SOCKADDR, SOCKET, SOCK_STREAM, WSADATA, WSAQUERYSETW,
};

use super::SPP_UUID;
use crate::protocol::{handle_client, Ctx};

const BT_PORT_ANY: u32 = u32::MAX;

fn last_error() -> i32 {
    unsafe { WSAGetLastError() }
}

/// Dinleyen RFCOMM soketi ve SDP kaydı. Bırakıldığında kayıt silinir ve soket kapanır;
/// bu da engelleyici `accept` çağrısını sonlandırır.
pub struct Listener {
    socket: SOCKET,
    query: WSAQUERYSETW,
    stopped: Arc<AtomicBool>,
}

// `WSAQUERYSETW` ham işaretçiler içerir; gösterdikleri bellek sızdırılmıştır (hiç serbest bırakılmaz).
unsafe impl Send for Listener {}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::SeqCst);
        unsafe {
            WSASetServiceW(&self.query, RNRSERVICE_DELETE, 0);
            closesocket(self.socket);
        }
        log::info!("Bluetooth dinleyicisi kapatıldı");
    }
}

pub fn start(
    ctx: Arc<Ctx>,
    rt: tokio::runtime::Handle,
    service_name: &str,
) -> anyhow::Result<(Listener, u32)> {
    let (listener, query, port) = unsafe {
        let mut data: WSADATA = zeroed();
        let r = WSAStartup(0x0202, &mut data);
        if r != 0 {
            bail!("WSAStartup başarısız: {r}");
        }

        let s = socket(AF_BTH as i32, SOCK_STREAM, BTHPROTO_RFCOMM as i32);
        if s == INVALID_SOCKET {
            bail!(
                "Bluetooth soketi açılamadı (adaptör var mı / açık mı?): hata {}",
                last_error()
            );
        }

        // Adres ve hizmet kaydı yapıları sistem tarafından referans alınabilir: sızdırıyoruz.
        let addr: *mut SOCKADDR_BTH = Box::into_raw(Box::new(zeroed::<SOCKADDR_BTH>()));
        (*addr).addressFamily = AF_BTH;
        (*addr).port = BT_PORT_ANY;
        let len = size_of::<SOCKADDR_BTH>() as i32;
        if bind(s, addr as *const SOCKADDR, len) != 0 {
            let e = last_error();
            closesocket(s);
            bail!("Bluetooth bind başarısız: hata {e}");
        }
        let mut out_len = len;
        if getsockname(s, addr as *mut SOCKADDR, &mut out_len) != 0 {
            let e = last_error();
            closesocket(s);
            bail!("getsockname başarısız: hata {e}");
        }
        if listen(s, 4) != 0 {
            let e = last_error();
            closesocket(s);
            bail!("Bluetooth listen başarısız: hata {e}");
        }

        let service_name = if service_name.trim().is_empty() {
            "MüzikHub Sunucu"
        } else {
            service_name.trim()
        };
        let name: Vec<u16> = service_name
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let name: *mut u16 = Box::leak(name.into_boxed_slice()).as_mut_ptr();
        let guid: *mut GUID = Box::into_raw(Box::new(GUID::from_u128(SPP_UUID)));
        let csaddr: *mut CSADDR_INFO = Box::into_raw(Box::new(zeroed::<CSADDR_INFO>()));
        (*csaddr).LocalAddr.lpSockaddr = addr as *mut SOCKADDR;
        (*csaddr).LocalAddr.iSockaddrLength = len;
        (*csaddr).RemoteAddr = (*csaddr).LocalAddr;
        (*csaddr).iSocketType = SOCK_STREAM;
        (*csaddr).iProtocol = BTHPROTO_RFCOMM as i32;

        let mut qs: WSAQUERYSETW = zeroed();
        qs.dwSize = size_of::<WSAQUERYSETW>() as u32;
        qs.lpszServiceInstanceName = name;
        qs.lpServiceClassId = guid;
        qs.dwNameSpace = NS_BTH;
        qs.dwNumberOfCsAddrs = 1;
        qs.lpcsaBuffer = csaddr;
        if WSASetServiceW(&qs, RNRSERVICE_REGISTER, 0) != 0 {
            let e = last_error();
            closesocket(s);
            bail!("SDP hizmet kaydı başarısız: hata {e}");
        }
        let port = std::ptr::addr_of!((*addr).port).read_unaligned();
        log::info!("Bluetooth RFCOMM dinleniyor (kanal {port}, SPP)");
        (s, qs, port)
    };

    let stopped = Arc::new(AtomicBool::new(false));
    let stop_flag = stopped.clone();
    let spawned = std::thread::Builder::new()
        .name("bt-accept".into())
        .spawn(move || loop {
            let client = unsafe { accept(listener, std::ptr::null_mut(), std::ptr::null_mut()) };
            if stop_flag.load(Ordering::SeqCst) {
                if client != INVALID_SOCKET {
                    unsafe { closesocket(client) };
                }
                break;
            }
            if client == INVALID_SOCKET {
                log::warn!("Bluetooth accept başarısız: hata {}", last_error());
                std::thread::sleep(std::time::Duration::from_secs(1));
                continue;
            }
            bridge(ctx.clone(), rt.clone(), client);
        });
    let guard = Listener {
        socket: listener,
        query,
        stopped,
    };
    spawned?;
    Ok((guard, port))
}

/// Bluetooth soketini asenkron bir duplex akışa bağlar.
fn bridge(ctx: Arc<Ctx>, rt: tokio::runtime::Handle, sock: SOCKET) {
    let (client_side, server_side) = tokio::io::duplex(64 * 1024);
    let (mut rd, mut wr) = tokio::io::split(server_side);

    // soket -> oturum
    let rt_a = rt.clone();
    let _ = std::thread::Builder::new()
        .name("bt-recv".into())
        .spawn(move || {
            let mut buf = vec![0u8; 16 * 1024];
            loop {
                let n = unsafe { recv(sock, buf.as_mut_ptr(), buf.len() as i32, 0) };
                if n <= 0 {
                    break;
                }
                if rt_a.block_on(wr.write_all(&buf[..n as usize])).is_err() {
                    break;
                }
            }
            let _ = rt_a.block_on(wr.shutdown());
        });

    // oturum -> soket
    let rt_b = rt.clone();
    let _ = std::thread::Builder::new()
        .name("bt-send".into())
        .spawn(move || {
            let mut buf = vec![0u8; 16 * 1024];
            'outer: loop {
                let n = match rt_b.block_on(rd.read(&mut buf)) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                let mut off = 0;
                while off < n {
                    let sent = unsafe { send(sock, buf[off..].as_ptr(), (n - off) as i32, 0) };
                    if sent <= 0 {
                        break 'outer;
                    }
                    off += sent as usize;
                }
            }
            unsafe {
                closesocket(sock);
            }
        });

    rt.spawn(handle_client(ctx, client_side, format!("bt:{sock}")));
}
