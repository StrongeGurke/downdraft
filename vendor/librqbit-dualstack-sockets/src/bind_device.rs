use crate::Error;
use std::{ffi::CString, num::NonZeroU32, str::FromStr};

#[derive(Debug, Clone)]
pub struct BindDevice {
    #[allow(unused)]
    index: NonZeroU32,
    #[allow(unused)]
    name: CString,
}

impl BindDevice {
    #[cfg(not(windows))]
    pub fn new_from_name(name: &str) -> crate::Result<Self> {
        let name = CString::new(name).map_err(|_| Error::BindDeviceInvalid)?;

        let index = unsafe { libc::if_nametoindex(name.as_ptr()) };
        let index = NonZeroU32::new(index)
            .ok_or_else(|| Error::BindDeviceInvalidError(std::io::Error::last_os_error()))?;
        Ok(Self { index, name })
    }

    /// Downdraft: Windows has no stable short names, so the interface index is
    /// passed as a decimal number.
    #[cfg(windows)]
    pub fn new_from_name(name: &str) -> crate::Result<Self> {
        let index = name.parse().map_err(|_| Error::BindDeviceInvalid)?;
        let name = CString::new(name).map_err(|_| Error::BindDeviceInvalid)?;
        Ok(Self { index, name })
    }

    pub fn index(&self) -> NonZeroU32 {
        self.index
    }

    pub fn name(&self) -> &str {
        // We constructed from a string so this can't fail
        unsafe { std::str::from_utf8_unchecked(self.name.to_bytes()) }
    }

    #[cfg(target_os = "macos")]
    pub fn bind_sref(&self, sref: &socket2::Socket, is_v6: bool) -> crate::Result<()> {
        if is_v6 {
            sref.bind_device_by_index_v6(Some(self.index))
                .map_err(Error::BindDeviceSetDeviceError)
        } else {
            sref.bind_device_by_index_v4(Some(self.index))
                .map_err(Error::BindDeviceSetDeviceError)
        }
    }

    #[cfg(not(any(target_os = "macos", windows)))]
    pub fn bind_sref(&self, sref: &socket2::Socket, _is_v6: bool) -> crate::Result<()> {
        let name = self.name.as_bytes_with_nul();
        sref.bind_device(Some(name))
            .map_err(Error::BindDeviceSetDeviceError)
    }

    /// Downdraft: pins outgoing traffic to one interface. Dual-stack sockets
    /// carry IPv4 as well, so they need both options.
    #[cfg(windows)]
    pub fn bind_sref(&self, sref: &socket2::Socket, is_v6: bool) -> crate::Result<()> {
        use std::os::windows::io::AsRawSocket;

        const IPPROTO_IP: i32 = 0;
        const IPPROTO_IPV6: i32 = 41;
        /// Same number for `IP_UNICAST_IF` and `IPV6_UNICAST_IF`.
        const UNICAST_IF: i32 = 31;
        #[link(name = "ws2_32")]
        unsafe extern "system" {
            fn setsockopt(s: usize, level: i32, name: i32, value: *const u8, len: i32) -> i32;
        }
        let set = |level: i32, value: u32| {
            // SAFETY: the socket outlives the call and `value` is a readable
            // four byte integer, as both options expect.
            let res = unsafe {
                setsockopt(sref.as_raw_socket() as usize, level, UNICAST_IF, (&raw const value).cast(), 4)
            };
            if res == 0 {
                Ok(())
            } else {
                Err(Error::BindDeviceSetDeviceError(std::io::Error::last_os_error()))
            }
        };
        // IPv4 expects network byte order, IPv6 host byte order.
        set(IPPROTO_IP, self.index.get().to_be())?;
        if is_v6 {
            set(IPPROTO_IPV6, self.index.get())?;
        }
        Ok(())
    }
}

impl FromStr for BindDevice {
    type Err = crate::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::new_from_name(s)
    }
}
