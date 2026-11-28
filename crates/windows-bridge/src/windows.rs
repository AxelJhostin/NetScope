//! Encapsula las pocas llamadas Win32 que no expone socket2 de forma segura.
use socket2::Socket;
use std::{
    fs::File,
    io,
    os::windows::io::{AsRawHandle, AsRawSocket},
};
use windows_sys::Win32::{
    NetworkManagement::{
        IpHelper::{GetIfEntry2, MIB_IF_ROW2},
        Ndis::IfOperStatusUp,
    },
    Networking::WinSock::{
        getsockopt, setsockopt, WSAGetLastError, WSAPoll, IPPROTO_IP, IP_UNICAST_IF, POLLNVAL,
        POLLWRNORM, SOCKET_ERROR, WSAPOLLFD,
    },
    Storage::FileSystem::{GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION},
};

fn socket_error() -> io::Error {
    // SAFETY: WSAGetLastError has no pointer arguments and reads thread-local state.
    io::Error::from_raw_os_error(unsafe { WSAGetLastError() })
}
/// Obtiene el número de enlaces físicos para evitar alias de un mismo archivo.
pub fn link_count(file: &File) -> io::Result<u32> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the borrowed handle remains live for this synchronous call and
    // `info` points to a properly aligned writable structure of the correct type.
    let result = unsafe { GetFileInformationByHandle(file.as_raw_handle().cast(), &mut info) };
    if result == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(info.nNumberOfLinks)
    }
}
/// Rechaza interfaces que no están activas o cuyo índice ya no existe.
pub fn interface_is_up(index: u32) -> io::Result<bool> {
    if index == 0 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut row = MIB_IF_ROW2 {
        InterfaceIndex: index,
        ..Default::default()
    };
    // SAFETY: row is an initialized, writable MIB_IF_ROW2 and remains live.
    let status = unsafe { GetIfEntry2(&mut row) };
    if status != 0 {
        Err(io::Error::from_raw_os_error(status as i32))
    } else {
        Ok(row.OperStatus == IfOperStatusUp)
    }
}
/// Establece y verifica IP_UNICAST_IF para el socket IPv4 prestado.
pub fn bind_unicast_interface(socket: &Socket, index: u32) -> io::Result<()> {
    if index == 0 || index > 0x00ff_ffff {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let value = index.to_be();
    // SAFETY: the Socket owns a live Winsock handle; value points to a DWORD
    // with the exact size required by IP_UNICAST_IF and is borrowed for the call.
    let result = unsafe {
        setsockopt(
            socket.as_raw_socket() as usize,
            IPPROTO_IP,
            IP_UNICAST_IF,
            (&value as *const u32).cast(),
            4,
        )
    };
    if result == SOCKET_ERROR {
        return Err(socket_error());
    }
    let mut selected = 0u32;
    let mut size = 4i32;
    // SAFETY: selected and size are aligned, live, writable outputs of the sizes
    // required by getsockopt; the socket is still owned by the caller.
    let result = unsafe {
        getsockopt(
            socket.as_raw_socket() as usize,
            IPPROTO_IP,
            IP_UNICAST_IF,
            (&mut selected as *mut u32).cast(),
            &mut size,
        )
    };
    if result == SOCKET_ERROR {
        return Err(socket_error());
    }
    if size != 4 || selected != index {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(())
}
/// Espera acotada en un socket; no conserva punteros después de la llamada.
pub fn wait_writable(socket: &Socket, timeout_ms: u16) -> io::Result<bool> {
    let mut fd = WSAPOLLFD {
        fd: socket.as_raw_socket() as usize,
        events: POLLWRNORM,
        revents: 0,
    };
    // SAFETY: fd points to one initialized writable WSAPOLLFD; the socket stays
    // live and WSAPoll is synchronous for the bounded timeout.
    let result = unsafe { WSAPoll(&mut fd, 1, i32::from(timeout_ms)) };
    if result == SOCKET_ERROR {
        return Err(socket_error());
    }
    if fd.revents & POLLNVAL != 0 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(result > 0)
}
