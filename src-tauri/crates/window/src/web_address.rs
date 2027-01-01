//! A web address a program wrote, read for the browser of This PC. The text
//! may be a hostile guest's, so what goes to the browser is never its bytes:
//! `read` takes them apart and writes the address out again, and that spelling
//! is the one a person is shown and the one the desktop is given.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::ops::Range;
use std::sync::LazyLock;
use url::{Host, Url};

/// The longest address, as written and as Tonarius writes it. Windows' shell takes
/// no more than 2,083 characters of one (INTERNET_MAX_URL_LENGTH), and what is
/// cut there would open another page than the one shown.
pub const MAX_ADDRESS: usize = 2048;

/// Names that by custom or by standard are a private network's, or the PC's
/// own. A name with no dot is one of these too.
const PRIVATE_ENDINGS: [&str; 10] =
    ["localhost", "localdomain", "local", "internal", "intranet", "private", "corp", "home", "lan", "home.arpa"];

/// What some countries register names under in place of their two letters.
const SECOND_LEVEL: [&str; 11] = ["ac", "co", "com", "edu", "gov", "go", "mil", "ne", "net", "or", "org"];

/// An `http` or `https` address that `read` has read. Only it makes one, so
/// the desktop opens nothing else.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebAddress {
    text: String,
    site: String,
}

impl WebAddress {
    /// `raw` where it can be opened.
    pub fn read(raw: &str) -> Option<Self> {
        match read(raw, own_names())? {
            Web::Opens(address) => Some(address),
            Web::Inside(_) => None,
        }
    }

    /// All of it, in printable ASCII.
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// Whose page it is: the host as it is looked up, with a port that is not
    /// the scheme's own.
    pub fn site(&self) -> &str {
        &self.site
    }

    /// The end of `site` that somebody registered, with the port: what stands
    /// before it is that owner's to give out. By the count of its labels, not
    /// by a list of what is registered under what. So it is the host's name
    /// where many share one (`github.io`), or a country's ending that
    /// `SECOND_LEVEL` lacks (`me.uk`), and the label before it says whose page
    /// it is.
    pub fn domain(&self) -> Range<usize> {
        let host = &self.site[..self.site.find(':').unwrap_or(self.site.len())];
        let name = host.strip_suffix('.').unwrap_or(host);
        let labels: Vec<&str> = name.split('.').collect();
        let count = match labels[..] {
            // Numbers are one name.
            _ if !self.numbers().is_empty() => labels.len(),
            [.., second, country] if country.len() == 2 && SECOND_LEVEL.contains(&second) => 3,
            _ => 2,
        };
        let before: usize = labels.iter().rev().skip(count).map(|label| label.len() + 1).sum();
        before..self.site.len()
    }

    /// Where `site` stands in `as_str`.
    pub fn site_at(&self) -> usize {
        self.text.len() - after_scheme(&self.text).map_or(0, str::len)
    }

    /// The address it names in numbers, and the IPv4 one an IPv6 one carries.
    /// None of a name.
    pub fn numbers(&self) -> Vec<IpAddr> {
        match Url::parse(&self.text).ok().as_ref().and_then(Url::host) {
            Some(Host::Ipv4(ip)) => vec![ip.into()],
            Some(Host::Ipv6(ip)) => std::iter::once(ip.into()).chain(carried(ip).map(IpAddr::from)).collect(),
            _ => Vec::new(),
        }
    }
}

/// What an address is to Tonarius, where it is one at all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Web {
    Opens(WebAddress),
    /// It leads into this PC, its network or the environment. A program in an
    /// environment must not reach the services there through the browser.
    Inside(String),
}

/// `raw` as a web address, or None where it is anything else or can be read in
/// more than one way. `own`: this PC's names, in lowercase.
pub fn read(raw: &str, own: &[String]) -> Option<Web> {
    if raw.len() > MAX_ADDRESS
        || raw.chars().any(|c| c.is_whitespace() || c.is_control() || matches!(c, '\\' | '"' | '<' | '>' | char::REPLACEMENT_CHARACTER))
        || !escapes_are_whole(raw)
    {
        return None;
    }
    let rest = after_scheme(raw)?;
    let authority = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    // The `url` crate mends what is odd here instead of refusing it.
    if authority.contains(['@', '%']) {
        return None;
    }
    let (name, port) = match authority.find(']') {
        Some(end) => authority.split_at(end + 1),
        None => authority.split_at(authority.find(':').unwrap_or(authority.len())),
    };
    if name.is_empty() || !(port.is_empty() || port.strip_prefix(':').is_some_and(is_port)) {
        return None;
    }
    let url = Url::parse(raw).ok()?;
    let text = url.as_str();
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || text.len() > MAX_ADDRESS
        || !text.bytes().all(|b| b.is_ascii_graphic() && !matches!(b, b'"' | b'\\' | b'<' | b'>'))
    {
        return None;
    }
    let inside = match url.host()? {
        // Digits of another script are no spelling of a number.
        Host::Ipv4(_) | Host::Ipv6(_) if !name.is_ascii() => return None,
        Host::Ipv4(ip) => !public_v4(ip),
        Host::Ipv6(ip) => !public_v6(ip),
        Host::Domain(found) => {
            if !same_name(name, found) {
                return None;
            }
            inside_name(found, own)
        }
    };
    if inside {
        return Some(Web::Inside(text.to_owned()));
    }
    let host = url.host_str()?;
    let site = url.port().map_or_else(|| host.to_owned(), |port| format!("{host}:{port}"));
    Some(Web::Opens(WebAddress { text: text.to_owned(), site }))
}

/// What follows `http://` or `https://`.
pub(crate) fn after_scheme(text: &str) -> Option<&str> {
    ["https://", "http://"]
        .iter()
        .find_map(|scheme| text.get(..scheme.len()).filter(|s| s.eq_ignore_ascii_case(scheme)).map(|_| &text[scheme.len()..]))
}

/// Windows' shell has taken an address with a broken `%` for a file's name
/// before (CVE-2007-3896).
fn escapes_are_whole(text: &str) -> bool {
    let bytes = text.as_bytes();
    (0..bytes.len()).filter(|&i| bytes[i] == b'%').all(|i| bytes.get(i + 1..i + 3).is_some_and(|hex| hex.iter().all(u8::is_ascii_hexdigit)))
}

fn is_port(text: &str) -> bool {
    (1..=5).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit()) && text.parse::<u16>().is_ok_and(|port| port != 0)
}

/// Whether `found`, the name as it is looked up, is `written` label by label:
/// unchanged where that is ASCII, else punycode. The mapping of names drops
/// some characters and turns others into ASCII or into a dot, so that one name
/// would be shown on the screen and another one opened.
fn same_name(written: &str, found: &str) -> bool {
    let labels = found.strip_suffix('.').unwrap_or(found);
    let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_');
    labels.len() <= 253
        && labels.split('.').all(|label| (1..=63).contains(&label.len()) && label.bytes().all(plain))
        && written.split('.').count() == found.split('.').count()
        && written.split('.').zip(found.split('.')).all(|(written, found)| {
            if written.is_ascii() {
                written.eq_ignore_ascii_case(found)
            } else {
                found.starts_with("xn--") && !written.chars().any(crate::unsafe_text)
            }
        })
}

/// A name of this PC, of a computer on its network or of the environment. One
/// that only resolves to such an address looks like any other.
fn inside_name(name: &str, own: &[String]) -> bool {
    let name = name.strip_suffix('.').unwrap_or(name);
    !name.contains('.')
        || PRIVATE_ENDINGS.iter().any(|end| name.strip_suffix(end).is_some_and(|rest| rest.ends_with('.')))
        || own.iter().any(|own| own.eq_ignore_ascii_case(name))
}

fn public_v4(ip: Ipv4Addr) -> bool {
    !matches!(
        ip.octets(),
        [0 | 10 | 127 | 224..=255, ..]
            | [100, 64..=127, ..]
            | [169, 254, ..]
            | [172, 16..=31, ..]
            | [192, 0, 0, _]
            | [192, 168, ..]
            | [198, 18 | 19, ..]
    )
}

/// Only the range given out for the internet, and of it no address that
/// carries an IPv4 one from inside.
fn public_v6(ip: Ipv6Addr) -> bool {
    if let Some(ip) = carried(ip) {
        return public_v4(ip);
    }
    match ip.segments() {
        // Teredo hides the address of whoever is behind it.
        [0x2001, 0, ..] => false,
        [first, ..] => first & 0xe000 == 0x2000,
    }
}

/// The IPv4 address an IPv6 one leads to.
fn carried(ip: Ipv6Addr) -> Option<Ipv4Addr> {
    let (high, low) = match ip.segments() {
        // Mapped, translated by NAT64, and 6to4.
        [0, 0, 0, 0, 0, 0xffff, high, low] | [0x64, 0xff9b, 0, 0, 0, 0, high, low] | [0x2002, high, low, ..] => (high, low),
        _ => return None,
    };
    Some(Ipv4Addr::from((u32::from(high) << 16) | u32::from(low)))
}

/// This PC's full names, where it has one with a dot; those without are never
/// public (`inside_name`).
pub(crate) fn own_names() -> &'static [String] {
    static NAMES: LazyLock<Vec<String>> = LazyLock::new(|| dotted(full_names()));
    &NAMES
}

/// As `inside_name` compares them.
fn dotted(mut names: Vec<String>) -> Vec<String> {
    for name in &mut names {
        *name = name.trim_end_matches('.').to_ascii_lowercase();
    }
    names.retain(|name| name.contains('.'));
    names
}

#[cfg(windows)]
fn full_names() -> Vec<String> {
    use windows::Win32::System::SystemInformation::{
        ComputerNameDnsFullyQualified, ComputerNamePhysicalDnsFullyQualified, GetComputerNameExW,
    };
    [ComputerNameDnsFullyQualified, ComputerNamePhysicalDnsFullyQualified]
        .into_iter()
        .filter_map(|kind| {
            let mut buffer = [0u16; 512];
            let mut length = buffer.len() as u32;
            // SAFETY: the buffer is writable for the length passed with it.
            unsafe { GetComputerNameExW(kind, Some(windows::core::PWSTR(buffer.as_mut_ptr())), &mut length) }.ok()?;
            Some(String::from_utf16_lossy(buffer.get(..length as usize)?))
        })
        .collect()
}

#[cfg(unix)]
fn full_names() -> Vec<String> {
    let mut buffer = [0u8; 512];
    // SAFETY: the buffer is writable for its length less one, so that the name
    // always ends in a NUL.
    if unsafe { libc::gethostname(buffer.as_mut_ptr().cast(), buffer.len() - 1) } != 0 {
        return Vec::new();
    }
    let end = buffer.iter().position(|&b| b == 0).unwrap_or(0);
    vec![String::from_utf8_lossy(&buffer[..end]).into_owned()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(raw: &str) -> Option<Web> {
        read(raw, &["desk.example.org".to_owned()])
    }

    fn opens(raw: &str) -> Option<(String, String)> {
        match found(raw)? {
            Web::Opens(address) => Some((address.as_str().to_owned(), address.site().to_owned())),
            Web::Inside(_) => None,
        }
    }

    #[test]
    fn a_web_address_is_written_out_again_by_tonarius() {
        for (raw, text, site) in [
            ("https://example.org", "https://example.org/", "example.org"),
            ("HTTPS://Example.ORG/A?b=C#d", "https://example.org/A?b=C#d", "example.org"),
            ("http://example.org:8080/a", "http://example.org:8080/a", "example.org:8080"),
            ("https://example.org:443/", "https://example.org/", "example.org"),
            ("https://example.org./a", "https://example.org./a", "example.org."),
            ("https://example.org/a/../b/./c", "https://example.org/b/c", "example.org"),
            ("https://example.org/a%20b?u=https://example.com/@x", "https://example.org/a%20b?u=https://example.com/@x", "example.org"),
            ("https://203.0.113.5/", "https://203.0.113.5/", "203.0.113.5"),
            ("https://0xcb.0.0x7105/", "https://203.0.113.5/", "203.0.113.5"),
            ("https://[2001:DB8::1]:8443/", "https://[2001:db8::1]:8443/", "[2001:db8::1]:8443"),
        ] {
            assert_eq!(opens(raw), Some((text.into(), site.into())), "{raw}");
        }
    }

    /// Whatever the letters look like, what is shown is what is looked up.
    #[test]
    fn a_web_address_spells_out_other_scripts_and_what_cannot_be_seen() {
        for (raw, text) in [
            // The Cyrillic letter that looks like the Latin one.
            ("https://ex\u{430}mple.org/", "https://xn--exmple-4nf.org/"),
            ("https://b\u{fc}cher.example/", "https://xn--bcher-kva.example/"),
            ("https://example.org/\u{43f}", "https://example.org/%D0%BF"),
            ("https://example.org/a\u{202e}b\u{200b}c", "https://example.org/a%E2%80%AEb%E2%80%8Bc"),
            ("https://example.org/?q=\u{ff0f}#\u{ad}", "https://example.org/?q=%EF%BC%8F#%C2%AD"),
        ] {
            let (found, _) = opens(raw).unwrap_or_else(|| panic!("{raw}"));
            assert!(found.is_ascii());
            assert_eq!(found, text, "{raw}");
        }
    }

    /// The mapping of a name takes these out, or makes ASCII or a dot of them.
    #[test]
    fn a_web_address_with_a_name_that_changes_as_it_is_read_is_refused() {
        for raw in [
            "https://exam\u{200b}ple.org/",
            "https://exam\u{ad}ple.org/",
            "https://b\u{fc}\u{ad}cher.example/",
            "https://\u{ff45}xample.org/",
            "https://example\u{3002}org/",
            "https://example\u{ff0e}org/",
            "https://\u{24db}ocalhost/",
            "https://\u{ff11}\u{ff12}\u{ff17}.0.0.1/",
            "https://example.org\u{ff0f}@example.com/",
            "https://example\u{2024}org/",
        ] {
            assert_eq!(found(raw), None, "{raw:?}");
        }
    }

    #[test]
    fn a_web_address_of_any_other_kind_is_refused() {
        for raw in [
            "",
            "example.org",
            "//example.org/",
            "file:///C:/a.txt",
            "ftp://example.org/",
            "javascript:alert(1)",
            "data:text/html,a",
            "mailto:dev@example.org",
            "ms-settings:display",
            "search-ms:query=a",
            "shell:startup",
            "view-source:https://example.org/",
            "ws://example.org/",
            "httpsx://example.org/",
            "https:example.org",
            "https:/example.org",
            "https:///example.org",
            r"https:\\example.org",
            " https://example.org/",
        ] {
            assert_eq!(found(raw), None, "{raw}");
        }
    }

    #[test]
    fn a_web_address_with_a_trap_in_it_is_refused() {
        for raw in [
            // A user name or a password.
            "https://example.org@example.com/",
            "https://a:b@example.com/",
            "https://@example.com/",
            "https://:@example.com/",
            "https://example.org%40example.com/",
            // Controls, spaces, backslashes and what a command line reads.
            "https://example.org/a b",
            "https://example.org/a\u{a0}b",
            "https://example.org/a\tb",
            "https://example.org/a\r\nb",
            "https://exam\nple.org/",
            "https://example.org/\u{0}",
            "https://example.org/\u{1b}[0m",
            "https://example.org/\u{85}",
            r"https://example.org\@example.com/",
            r"https://example.org/a\b",
            "https://example.org/\" --flag",
            "https://example.org/<a>",
            // No host, or none that can be.
            "https://",
            "https:///",
            "https://?a",
            "https://#a",
            "https://:80/",
            "https://./",
            "https://.example.org/",
            "https://example..org/",
            "https://exa$mple.org/",
            "https://256.1.1.1/",
            "https://1.2.3.4.5/",
            "https://[::1/",
            "https://[fe80::1%25eth0]/",
            "https://[2001:db8::1]a/",
            // A port that is none.
            "https://example.org:/",
            "https://example.org:0/",
            "https://example.org:65536/",
            "https://example.org:443443/",
            "https://example.org:+80/",
            "https://example.org:8o/",
            "https://example.org:80:80/",
            // An escape cut short, and a character lost on the way.
            "https://example.org/%",
            "https://example.org/%2",
            "https://example.org/%zz",
            "https://example.org/\u{fffd}",
        ] {
            assert_eq!(found(raw), None, "{raw:?}");
        }
        let label = "a".repeat(64);
        assert_eq!(found(&format!("https://{label}.example.org/")), None);
        assert_eq!(found(&format!("https://{}org/", "abcdefg.".repeat(32))), None);
    }

    #[test]
    fn a_web_address_is_held_to_its_length_as_written_and_as_opened() {
        let base = "https://example.org/";
        let longest = format!("{base}{}", "a".repeat(MAX_ADDRESS - base.len()));
        assert_eq!(opens(&longest).unwrap().0, longest);
        assert_eq!(found(&format!("{longest}a")), None);
        // Short as written, long once its characters are spelled out.
        assert_eq!(found(&format!("{base}{}", "\u{43f}".repeat(400))), None);
    }

    #[test]
    fn a_web_address_inside_this_pc_or_the_environment_is_told_and_not_opened() {
        for raw in [
            "http://localhost:3000/",
            "http://LOCALHOST./",
            "http://app.localhost/",
            "http://127.0.0.1/",
            "http://127.1/",
            "http://127.0.0.1./",
            "http://2130706433/",
            "http://0x7f000001/",
            "http://0x7f.1/",
            "http://0177.0.0.1/",
            "http://017700000001/",
            "http://0/",
            "http://0.0.0.0:80/",
            "http://10.1.2.3/",
            "http://100.64.0.1/",
            "http://169.254.169.254/",
            "http://172.16.0.1/",
            "http://172.31.255.255/",
            "http://192.168.1.1/",
            "http://198.18.0.1/",
            "http://224.0.0.1/",
            "http://255.255.255.255/",
            "http://[::1]/",
            "http://[::]/",
            "http://[0:0:0:0:0:0:0:1]/",
            "http://[::127.0.0.1]/",
            "http://[::ffff:127.0.0.1]/",
            "http://[::ffff:7f00:1]/",
            "http://[::ffff:0:127.0.0.1]/",
            "http://[64:ff9b::10.0.0.1]/",
            "http://[64:ff9b:1::1]/",
            "http://[2002:7f00:1::]/",
            "http://[2002:c0a8:101::1]/",
            "http://[2001:0:1:2::3]/",
            "http://[fe80::1]/",
            "http://[fec0::1]/",
            "http://[fd00::1]/",
            "http://[ff02::1]/",
            // By name: this PC's own, a neighbor's, Docker's.
            "http://desk/",
            "http://DESK.example.org/",
            "http://desk.example.org./",
            "http://nas.local/",
            "http://router.lan/",
            "http://printer.home.arpa/",
            "http://host.docker.internal:8080/",
        ] {
            assert!(matches!(found(raw), Some(Web::Inside(_))), "{raw}: {:?}", found(raw));
        }
        for raw in [
            "http://172.32.0.1/",
            "http://100.128.0.1/",
            "http://192.0.2.1/",
            "http://[::ffff:203.0.113.5]/",
            "http://[2002:cb00:7105::1]/",
            "http://localhost.example.org/",
            "http://mylocal.example/",
            "http://notlocal.example.org/",
            "http://other.example.org/",
        ] {
            assert!(opens(raw).is_some(), "{raw}");
        }
    }

    #[test]
    fn this_pcs_full_names_have_a_dot_and_no_capitals() {
        let given = ["Desk.Example.ORG.", "desk", "DESK.", "", ".", "desk.example.com"].map(String::from);
        let kept = dotted(given.to_vec());
        assert_eq!(kept, ["desk.example.org", "desk.example.com"]);
        let inside = |raw: &str| matches!(read(raw, &kept), Some(Web::Inside(_)));
        assert!(inside("https://desk.example.org/") && inside("https://DESK.example.com./"));
        assert!(!inside("https://example.org/") && !inside("https://a.desk.example.org/"));
    }

    #[test]
    fn the_end_of_a_web_addresss_site_is_the_name_that_was_registered() {
        for (raw, domain) in [
            ("https://example.org/", "example.org"),
            ("https://github.com.evil.example/github.com", "evil.example"),
            ("https://www.example.co.uk:8443/", "example.co.uk:8443"),
            ("https://a.b.example.de/", "example.de"),
            ("https://a.example.org./", "example.org."),
            ("https://203.0.113.5:81/", "203.0.113.5:81"),
            ("https://[2001:db8::1]:81/", "[2001:db8::1]:81"),
        ] {
            let Some(Web::Opens(address)) = found(raw) else { panic!("{raw}") };
            assert_eq!(&address.site()[address.domain()], domain, "{raw}");
            assert!(address.as_str()[address.site_at()..].starts_with(address.site()), "{raw}");
        }
    }

    #[test]
    fn a_web_address_in_numbers_tells_all_of_them() {
        for (raw, numbers) in [
            ("https://example.org/", vec![]),
            ("https://3405803781/", vec!["203.0.113.5"]),
            ("https://[2001:db8::1]/", vec!["2001:db8::1"]),
            ("https://[::ffff:203.0.113.5]/", vec!["::ffff:203.0.113.5", "203.0.113.5"]),
            ("https://[64:ff9b::cb00:7105]/", vec!["64:ff9b::cb00:7105", "203.0.113.5"]),
            ("https://[2002:cb00:7105::1]/", vec!["2002:cb00:7105::1", "203.0.113.5"]),
        ] {
            let Some(Web::Opens(address)) = found(raw) else { panic!("{raw}") };
            let numbers: Vec<IpAddr> = numbers.iter().map(|ip| ip.parse().unwrap()).collect();
            assert_eq!(address.numbers(), numbers, "{raw}");
        }
    }
}
