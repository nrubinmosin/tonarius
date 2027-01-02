//! A web address handed to the person's browser. It is one Tonarius has read and
//! written out itself (`tonarius_window::WebAddress`): printable ASCII that begins
//! with `http://` or `https://`, so it is no option and no file. The system's
//! handler for such addresses gets it as one argument, through no shell and on
//! no command line Tonarius puts together.

use std::net::IpAddr;
use tonarius_window::WebAddress;

/// An address of this PC's, and how many of its first bits its network shares.
type Own = (IpAddr, u8);

/// Blocks until the system has taken it. Refused as administrator: the browser
/// would run as one, on a page an environment named.
pub(crate) fn open(address: &WebAddress) -> Result<(), String> {
    open_with(address, own_addresses, start)
}

fn open_with(
    address: &WebAddress,
    own: impl FnOnce() -> Result<Vec<Own>, String>,
    start: impl FnOnce(&str) -> Result<(), String>,
) -> Result<(), String> {
    if crate::elevation::refusal().is_some() {
        return Err("Tonarius runs as administrator, and so would the browser.".into());
    }
    outside(address, own)?;
    start(address.as_str())
}

/// A question page of this run's own (questions/) in the default browser, which
/// is to have been agreed to by the person. Its address is this PC's, so it is
/// made here and is no `WebAddress`. The ticket is in the part that a browser
/// keeps to itself.
pub(crate) fn open_page(port: u16, ticket: &str) -> Result<(), String> {
    start(&format!("http://127.0.0.1:{port}/#{ticket}"))
}

/// Refuses an address in numbers that is this PC's own or a neighbor's.
fn outside(address: &WebAddress, own: impl FnOnce() -> Result<Vec<Own>, String>) -> Result<(), String> {
    // One of the internet's range can still be this PC's, as with IPv6 most
    // are. Read now, since they change.
    let numbers = address.numbers();
    if !numbers.is_empty() {
        let own = own().map_err(|why| format!("Tonarius could not check that the address is not this PC's: {why}"))?;
        if numbers.iter().any(|&ip| near(ip, &own)) {
            return Err("the address is this PC's own or on its network.".into());
        }
    }
    Ok(())
}

/// Whether what answers at `ip` is this PC.
pub(crate) fn is_this_pc(ip: IpAddr) -> Result<bool, String> {
    let ip = ip.to_canonical();
    Ok(ip.is_loopback() || ip.is_unspecified() || own_addresses()?.iter().any(|(own, _)| own.to_canonical() == ip))
}

/// Whether `ip` is one of `own` or a neighbor's. An IPv6 network is 64 bits,
/// also where the PC was given a single address of it. An IPv4 one said to
/// share fewer than 16 is a tunnel's word for the whole internet.
fn near(ip: IpAddr, own: &[Own]) -> bool {
    let same = |a: u128, b: u128, bits: u8, of: u8| (a ^ b) >> (of - bits) == 0;
    own.iter().any(|&(own, shared)| match (ip, own) {
        (IpAddr::V4(ip), IpAddr::V4(own)) => {
            let bits = if (16..=32).contains(&shared) { shared } else { 32 };
            same(u32::from(ip).into(), u32::from(own).into(), bits, 32)
        }
        (IpAddr::V6(ip), IpAddr::V6(own)) => {
            let bits = if (48..=64).contains(&shared) { shared } else { 64 };
            same(ip.into(), own.into(), bits, 128)
        }
        _ => false,
    })
}

#[cfg(windows)]
fn own_addresses() -> Result<Vec<Own>, String> {
    use windows::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_NO_DATA, ERROR_SUCCESS, WIN32_ERROR};
    use windows::Win32::NetworkManagement::IpHelper::{
        GetAdaptersAddresses, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST, IP_ADAPTER_ADDRESSES_LH,
    };
    use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6, AF_UNSPEC, SOCKADDR_IN, SOCKADDR_IN6};

    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_DNS_SERVER | GAA_FLAG_SKIP_MULTICAST;
    let mut size = 16 * 1024;
    let mut found = Vec::new();
    // An adapter can come between two calls.
    for _ in 0..4 {
        // Of u64, as the structures in it are aligned.
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        let first = buffer.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        // SAFETY: the buffer is writable for the size passed with it.
        match WIN32_ERROR(unsafe { GetAdaptersAddresses(u32::from(AF_UNSPEC.0), flags, None, Some(first), &mut size) }) {
            ERROR_BUFFER_OVERFLOW => continue,
            ERROR_NO_DATA => return Ok(found),
            ERROR_SUCCESS => {}
            why => return Err(why.to_hresult().message()),
        }
        // SAFETY: Windows made the lists in the buffer, which outlives the
        // walk, each ended by a null; an address is of its family's type.
        unsafe {
            let mut adapter = first.cast_const();
            while let Some(at) = adapter.as_ref() {
                let mut unicast = at.FirstUnicastAddress.cast_const();
                while let Some(one) = unicast.as_ref() {
                    let address = one.Address.lpSockaddr;
                    let ip = match address.as_ref().map(|address| address.sa_family) {
                        Some(AF_INET) => {
                            let ip = address.cast::<SOCKADDR_IN>().read_unaligned().sin_addr.S_un.S_addr;
                            Some(IpAddr::from(ip.to_ne_bytes()))
                        }
                        Some(AF_INET6) => Some(IpAddr::from(address.cast::<SOCKADDR_IN6>().read_unaligned().sin6_addr.u.Byte)),
                        _ => None,
                    };
                    found.extend(ip.map(|ip| (ip, one.OnLinkPrefixLength)));
                    unicast = one.Next.cast_const();
                }
                adapter = at.Next.cast_const();
            }
        }
        return Ok(found);
    }
    Err("the network adapters keep changing".into())
}

#[cfg(unix)]
fn own_addresses() -> Result<Vec<Own>, String> {
    /// # Safety
    /// `at` is null or points at an address of its family's type.
    unsafe fn ip(at: *const libc::sockaddr) -> Option<IpAddr> {
        // SAFETY: the caller's word, with the family read first.
        unsafe {
            match i32::from(at.as_ref()?.sa_family) {
                libc::AF_INET => Some(IpAddr::from(at.cast::<libc::sockaddr_in>().read_unaligned().sin_addr.s_addr.to_ne_bytes())),
                libc::AF_INET6 => Some(IpAddr::from(at.cast::<libc::sockaddr_in6>().read_unaligned().sin6_addr.s6_addr)),
                _ => None,
            }
        }
    }
    let mut first = std::mem::MaybeUninit::<*mut libc::ifaddrs>::uninit();
    let mut found = Vec::new();
    let mut unread = None;
    // SAFETY: the system says where the list begins if it returns 0, and only
    // then is that read. It ends the list by a null, and the list is freed once,
    // after the walk.
    unsafe {
        if libc::getifaddrs(first.as_mut_ptr()) != 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let first = first.assume_init();
        let mut next = first.cast_const();
        while let Some(at) = next.as_ref() {
            if let Some(ip) = ip(at.ifa_addr) {
                match mask(at.ifa_netmask, ip) {
                    Some(mask) => found.push((ip, shared(ip, mask))),
                    None => unread = Some(ip),
                }
            }
            next = at.ifa_next.cast_const();
        }
        libc::freeifaddrs(first);
    }
    match unread {
        // Its neighbors would pass for the internet's.
        Some(ip) => Err(format!("the system gives no network mask for {ip}")),
        None => Ok(found),
    }
}

/// The bytes of `ip`'s mask as the system holds it, None where it has none.
///
/// # Safety
/// `at` is null or points at a mask that `getifaddrs` gave with `ip`, not yet
/// freed.
#[cfg(unix)]
unsafe fn mask<'a>(at: *const libc::sockaddr, ip: IpAddr) -> Option<&'a [u8]> {
    // SAFETY: the caller's word; it is as long as is said here.
    unsafe {
        #[cfg(target_os = "macos")]
        let long = {
            let _ = ip;
            usize::from(at.as_ref()?.sa_len)
        };
        #[cfg(not(target_os = "macos"))]
        let long = {
            at.as_ref()?;
            if ip.is_ipv4() {
                size_of::<libc::sockaddr_in>()
            } else {
                size_of::<libc::sockaddr_in6>()
            }
        };
        Some(std::slice::from_raw_parts(at.cast(), long))
    }
}

/// How many of `ip`'s first bits its network shares, by the bytes of its mask.
/// macOS cuts the zeros off a mask's end and may leave its family unset, so
/// this goes by the family of `ip`, and what is cut off is zero.
#[cfg(unix)]
fn shared(ip: IpAddr, mask: &[u8]) -> u8 {
    let (from, long) = match ip {
        IpAddr::V4(_) => (std::mem::offset_of!(libc::sockaddr_in, sin_addr), 4),
        IpAddr::V6(_) => (std::mem::offset_of!(libc::sockaddr_in6, sin6_addr), 16),
    };
    let mut bits = 0;
    for byte in mask.iter().skip(from).take(long) {
        bits += byte.leading_ones() as u8;
        if *byte != u8::MAX {
            break;
        }
    }
    bits
}

/// No test opens a browser, whatever it calls.
#[cfg(test)]
fn start(_: &str) -> Result<(), String> {
    Err("no browser in a test".into())
}

#[cfg(all(windows, not(test)))]
fn start(address: &str) -> Result<(), String> {
    let file = windows::core::HSTRING::from(address);
    super::shell_execute(&mut request(&file)).map_err(|why| format!("Windows: {why}"))
}

/// The default verb of what Windows has registered for the address's scheme.
#[cfg(windows)]
fn request(address: &windows::core::HSTRING) -> windows::Win32::UI::Shell::SHELLEXECUTEINFOW {
    use windows::core::PCWSTR;
    use windows::Win32::UI::{Shell::*, WindowsAndMessaging::SW_SHOWNORMAL};
    SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpFile: PCWSTR(address.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    }
}

#[cfg(not(any(windows, test)))]
fn start(address: &str) -> Result<(), String> {
    told(command(cfg!(target_os = "macos"), address), std::time::Duration::from_secs(5))
}

/// Runs the opener and says how it failed, by its exit code too. One still at
/// work after `limit` has found a browser, which some of them wait for: it is
/// left to end by itself. On a thread of its own (`native/desktop.rs`
/// `off_thread`), so no pane waits.
#[cfg(not(windows))]
fn told(mut command: std::process::Command, limit: std::time::Duration) -> Result<(), String> {
    use std::process::Stdio;
    let name = command.get_program().to_string_lossy().into_owned();
    let failed = |why: std::io::Error| format!("{name}: {why}");
    let mut opener = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(failed)?;
    let since = std::time::Instant::now();
    loop {
        match opener.try_wait().map_err(failed)? {
            Some(status) if status.success() => return Ok(()),
            Some(status) => return Err(format!("{name} found no way to open it ({status}).")),
            None if since.elapsed() >= limit => {
                // Somebody has to take its exit code, or it stays a zombie.
                std::thread::spawn(move || opener.wait());
                return Ok(());
            }
            None => std::thread::sleep(std::time::Duration::from_millis(50)),
        }
    }
}

#[cfg(not(windows))]
fn command(macos: bool, address: &str) -> std::process::Command {
    let mut command = std::process::Command::new(if macos { "open" } else { "xdg-open" });
    command.arg(address);
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    const ODD: &str = "https://example.org/a%20b?c=$(d)&e=%22f%22;g|h#%PATH%25";

    #[test]
    fn the_browser_is_given_the_address_alone() {
        assert!(WebAddress::read(ODD).is_none(), "a broken escape");
        let written = ODD.replace("%PATH%25", "'i'");
        let address = WebAddress::read(&written).unwrap();
        assert_eq!(address.as_str(), written);
        #[cfg(windows)]
        {
            let file = windows::core::HSTRING::from(address.as_str());
            let request = request(&file);
            assert!(request.lpParameters.is_null() && request.lpDirectory.is_null() && request.lpVerb.is_null());
            // SAFETY: it points at the live, NUL-terminated string.
            assert_eq!(unsafe { request.lpFile.to_string() }.unwrap(), written);
        }
        #[cfg(not(windows))]
        for (macos, program) in [(true, "open"), (false, "xdg-open")] {
            let command = command(macos, address.as_str());
            assert_eq!(command.get_program(), program);
            assert_eq!(command.get_args().collect::<Vec<_>>(), [written.as_str()]);
        }
    }

    #[test]
    fn no_browser_is_started_as_administrator() {
        let address = WebAddress::read("https://example.org/").unwrap();
        crate::elevation::refuse_here(Some("as administrator"));
        let refused = open_with(&address, own_addresses, |_| panic!("the browser was started"));
        crate::elevation::refuse_here(None);
        assert!(refused.unwrap_err().contains("administrator"));
    }

    /// Of `outside` alone where the tests run as root, as in CI's container:
    /// `open_with` starts nothing there.
    #[test]
    fn a_public_address_of_this_pc_or_a_neighbor_opens_no_browser() {
        let own = || -> Result<Vec<Own>, String> {
            Ok(vec![("2001:db8:1:2::5".parse().unwrap(), 128), ("203.0.113.5".parse().unwrap(), 24), ("198.51.100.7".parse().unwrap(), 0)])
        };
        let open = |raw: &str| {
            let address = WebAddress::read(raw).unwrap();
            let mut started = false;
            let done = open_with(&address, own, |_| {
                started = true;
                Ok(())
            });
            assert_eq!(done.is_ok(), started, "{raw}");
            let said = outside(&address, own);
            if crate::elevation::refusal().is_none() {
                assert_eq!(done, said, "{raw}");
            }
            assert!(said.is_ok() || !started, "{raw}");
            said
        };
        for near in [
            "http://[2001:db8:1:2::5]/",
            "http://[2001:db8:1:2:aaaa::1]:8080/",
            "http://203.0.113.5/",
            "http://203.0.113.200:8080/",
            "http://[::ffff:203.0.113.5]/",
            "http://198.51.100.7/",
        ] {
            assert!(open(near).unwrap_err().contains("this PC's own or on its network"), "{near}");
        }
        for far in ["http://[2001:db8:1:3::5]/", "http://203.0.114.5/", "http://198.51.100.8/", "https://example.org/"] {
            assert_eq!(open(far), Ok(()), "{far}");
        }
        // What cannot be checked is not opened; a name needs no check.
        let unread = || Err("no answer".to_owned());
        let address = |raw| WebAddress::read(raw).unwrap();
        assert!(outside(&address("http://203.0.114.5/"), unread).unwrap_err().contains("no answer"));
        assert!(open_with(&address("http://203.0.114.5/"), unread, |_| panic!("the browser was started")).is_err());
        assert_eq!(outside(&address("https://example.org/"), unread), Ok(()));
    }

    #[test]
    fn this_pcs_addresses_are_read_from_the_system() {
        let own = own_addresses().unwrap();
        assert!(own.contains(&("127.0.0.1".parse().unwrap(), 8)), "{own:?}");
    }

    /// As macOS gives them: cut after the last byte that is not zero, the
    /// family unset or not one.
    #[cfg(unix)]
    #[test]
    fn a_network_mask_is_read_without_its_family() {
        let v4: IpAddr = "203.0.113.5".parse().unwrap();
        let masks: [(&[u8], u8); 6] = [
            (&[7, 0, 0, 0, 255, 255, 255], 24),
            (&[7, 255, 255, 255, 255, 255, 240], 20),
            (&[5, 0, 0, 0, 255], 8),
            (&[8, 2, 0, 0, 255, 255, 255, 255], 32),
            (&[16, 2, 0, 0, 255, 255, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0], 24),
            (&[], 0),
        ];
        for (mask, bits) in masks {
            assert_eq!(shared(v4, mask), bits, "{mask:?}");
        }
        assert!(near("203.0.113.200".parse().unwrap(), &[(v4, shared(v4, &[7, 0, 0, 0, 255, 255, 255]))]));
        let v6 = [&[16, 0, 0, 0, 0, 0, 0, 0][..], &[255; 8]].concat();
        assert_eq!(shared("2001:db8::5".parse().unwrap(), &v6), 64);
    }

    /// Never a browser: a shell with an exit code.
    #[cfg(unix)]
    #[test]
    fn an_opener_that_fails_is_told_of_and_one_at_work_holds_nothing() {
        let run = |script: &str, limit: u64| {
            let mut command = std::process::Command::new("sh");
            command.args(["-c", script]);
            told(command, std::time::Duration::from_millis(limit))
        };
        assert_eq!(run("exit 0", 60_000), Ok(()));
        let failed = run("exit 3", 60_000).unwrap_err();
        assert!(failed.starts_with("sh found no way to open it") && failed.contains('3'), "{failed}");
        assert_eq!(run("sleep 2; exit 3", 100), Ok(()));
        let missing = told(std::process::Command::new("tonarius-no-such-opener"), std::time::Duration::ZERO);
        assert!(missing.unwrap_err().starts_with("tonarius-no-such-opener: "));
    }

    #[test]
    fn an_address_inside_this_pc_is_none_to_open() {
        for inside in ["http://localhost/", "http://127.0.0.1:8080/", "http://[::1]/", "file:///C:/a.txt", "https://a@example.org/"] {
            assert!(WebAddress::read(inside).is_none(), "{inside}");
        }
    }
}
