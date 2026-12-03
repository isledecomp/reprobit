//! Landmarks read from a binary's bytes alone: crypto constants, tagged imports, strings, the
//! debug records a build left behind, and the source file names in its strings.
//! The idea of three byte-only passes in replica (GPL-3.0); none of its code.

use object::{NameOrOrdinal, Object, ObjectSection};
use serde::Serialize;

mod draft;
mod format;
mod names;

pub(crate) use draft::{Draft, draft};
pub(crate) use format::Format;
pub(crate) use names::{Compiler, Symbol};

/// A known table or initial value, as raw bytes or as 32-bit words in either byte order.
enum Constant {
    Bytes(&'static [u8]),
    Words(&'static [u32]),
}

const CONSTANTS: &[(&str, Constant)] = &[
    (
        "aes-sbox",
        Constant::Bytes(&[
            0x63, 0x7c, 0x77, 0x7b, 0xf2, 0x6b, 0x6f, 0xc5, 0x30, 0x01, 0x67, 0x2b, 0xfe, 0xd7,
            0xab, 0x76,
        ]),
    ),
    (
        "aes-inverse-sbox",
        Constant::Bytes(&[
            0x52, 0x09, 0x6a, 0xd5, 0x30, 0x36, 0xa5, 0x38, 0xbf, 0x40, 0xa3, 0x9e, 0x81, 0xf3,
            0xd7, 0xfb,
        ]),
    ),
    // MD4, MD5, and SHA-1 share these four.
    (
        "md5-sha1-init",
        Constant::Words(&[0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476]),
    ),
    (
        "md5-sine-table",
        Constant::Words(&[0xd76a_a478, 0xe8c7_b756, 0x2420_70db, 0xc1bd_ceee]),
    ),
    (
        "sha256-init",
        Constant::Words(&[0x6a09_e667, 0xbb67_ae85, 0x3c6e_f372, 0xa54f_f53a]),
    ),
    (
        "sha256-k",
        Constant::Words(&[0x428a_2f98, 0x7137_4491, 0xb5c0_fbcf, 0xe9b5_dba5]),
    ),
    (
        "crc32-table",
        Constant::Words(&[0, 0x7707_3096, 0xee0e_612c, 0x9909_51ba]),
    ),
    (
        "crc32-msb-table",
        Constant::Words(&[0, 0x04c1_1db7, 0x0982_3b6e, 0x0d43_26d9]),
    ),
    (
        "blowfish-p",
        Constant::Words(&[0x243f_6a88, 0x85a3_08d3, 0x1319_8a2e, 0x0370_7344]),
    ),
];

/// Purposes, each with the import-name prefixes that show it; a trailing `$` asks for the whole
/// name, for short C names such as `open` that would prefix unrelated calls.
const TAGS: &[(&str, &[&str])] = &[
    (
        "file",
        &[
            "createfile",
            "readfile",
            "writefile",
            "deletefile",
            "copyfile",
            "movefile",
            "findfirstfile",
            "findnextfile",
            "getfileattributes",
            "setfilepointer",
            "getfilesize",
            "createdirectory",
            "removedirectory",
            "fopen",
            "fread",
            "fwrite",
            "fclose",
            "fseek",
            "ftell",
            "fgets",
            "fputs",
            "unlink$",
            "open$",
            "read$",
            "write$",
            "close$",
            "lseek",
            "stat$",
            "fstat",
            "opendir",
            "readdir",
            "mkdir",
            "rmdir",
        ],
    ),
    (
        "registry",
        &[
            "regopenkey",
            "regcreatekey",
            "regclosekey",
            "regqueryvalue",
            "regsetvalue",
            "regdeletekey",
            "regdeletevalue",
            "regenumkey",
            "regenumvalue",
        ],
    ),
    (
        "memory",
        &[
            "virtualalloc",
            "virtualfree",
            "virtualprotect",
            "virtualquery",
            "heapalloc",
            "heapfree",
            "heapcreate",
            "heaprealloc",
            "globalalloc",
            "globalfree",
            "localalloc",
            "localfree",
            "malloc$",
            "calloc$",
            "realloc$",
            "free$",
            "mmap$",
            "munmap$",
            "mprotect$",
            "readprocessmemory",
            "writeprocessmemory",
        ],
    ),
    (
        "process",
        &[
            "createprocess",
            "openprocess",
            "terminateprocess",
            "exitprocess",
            "getcurrentprocess",
            "shellexecute",
            "winexec",
            "createtoolhelp32snapshot",
            "process32",
            "fork$",
            "execv",
            "execl",
            "system$",
            "exit$",
            "kill$",
            "getpid$",
        ],
    ),
    (
        "thread",
        &[
            "createthread",
            "createremotethread",
            "exitthread",
            "terminatethread",
            "resumethread",
            "suspendthread",
            "pthread_",
            "entercriticalsection",
            "leavecriticalsection",
            "initializecriticalsection",
            "waitforsingleobject",
            "waitformultipleobjects",
            "createmutex",
            "createevent",
            "setevent",
        ],
    ),
    (
        "network",
        &[
            "socket$",
            "connect$",
            "bind$",
            "listen$",
            "accept$",
            "send$",
            "sendto$",
            "recv$",
            "recvfrom$",
            "closesocket",
            "wsa",
            "gethostbyname",
            "getaddrinfo",
            "inet_",
            "htons",
            "htonl",
            "ntohs",
            "ntohl",
            "internetopen",
            "internetconnect",
            "internetreadfile",
            "httpopenrequest",
            "httpsendrequest",
            "urldownloadtofile",
            "winhttp",
        ],
    ),
    ("crypto", &["crypt", "bcrypt", "ncrypt"]),
    (
        "library",
        &[
            "loadlibrary",
            "getprocaddress",
            "freelibrary",
            "getmodulehandle",
            "dlopen$",
            "dlsym$",
            "dlclose$",
        ],
    ),
    (
        "ui",
        &[
            "messagebox",
            "createwindow",
            "showwindow",
            "getmessage",
            "peekmessage",
            "dispatchmessage",
            "translatemessage",
            "sendmessage",
            "postmessage",
            "defwindowproc",
            "registerclass",
            "getdc$",
            "releasedc$",
        ],
    ),
    (
        "time",
        &[
            "gettickcount",
            "queryperformancecounter",
            "queryperformancefrequency",
            "getsystemtime",
            "getlocaltime",
            "timegettime",
            "sleep",
            "time$",
            "clock$",
            "gettimeofday$",
            "clock_gettime$",
            "nanosleep$",
        ],
    ),
    (
        "debug",
        &[
            "isdebuggerpresent",
            "checkremotedebuggerpresent",
            "outputdebugstring",
            "ptrace$",
        ],
    ),
];

/// One crypto constant found in the file.
#[derive(Debug, Serialize)]
pub(crate) struct Found {
    pub(crate) name: &'static str,
    pub(crate) offset: usize,
    /// `bytes` for a byte table, else `little` or `big` for the word order found.
    pub(crate) endian: &'static str,
}

/// One imported function.
#[derive(Debug, Serialize)]
pub(crate) struct Import {
    pub(crate) library: String,
    pub(crate) name: String,
    pub(crate) tags: Vec<&'static str>,
}

/// One printable run.
#[derive(Debug, Serialize)]
pub(crate) struct Printable {
    pub(crate) offset: usize,
    pub(crate) encoding: &'static str,
    pub(crate) text: String,
}

/// One debug record: which kind, where, and what it says.
#[derive(Debug, Serialize)]
pub(crate) struct Debug {
    /// `dwarf`, `dwarf1`, `mdebug`, `stabs`, `comment` or `pdb`.
    pub(crate) kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) section: Option<String>,
    /// The DWARF version of the first unit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) version: Option<u16>,
    /// A `.comment` line, or the PDB path.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) text: Option<String>,
}

/// Everything `rbit scan` reports.
#[derive(Debug, Serialize)]
pub(crate) struct Scan {
    /// The container, when the file is in a format `format` reads.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) format: Option<Format>,
    pub(crate) crypto: Vec<Found>,
    pub(crate) imports: Vec<Import>,
    pub(crate) debug: Vec<Debug>,
    /// Distinct source file names in the strings, by first offset.
    pub(crate) sources: Vec<String>,
    pub(crate) strings: Vec<Printable>,
    pub(crate) strings_total: usize,
    /// The first `limit` defined function and data symbols, by address.
    pub(crate) symbols: Vec<Symbol>,
    pub(crate) symbols_total: usize,
    pub(crate) compilers: Vec<Compiler>,
}

/// Scans `bytes`, keeping the first `limit` strings of at least `min` characters.
pub(crate) fn scan(bytes: &[u8], min: usize, limit: usize) -> Scan {
    let runs = runs(bytes, min.max(1));
    let Recon {
        format,
        mut symbols,
        compilers,
    } = recon(bytes, &runs);
    let symbols_total = symbols.len();
    symbols.truncate(limit);
    Scan {
        symbols,
        symbols_total,
        compilers,
        format,
        crypto: crypto(bytes),
        imports: imports(bytes),
        debug: debug(bytes),
        sources: sources(bytes, &runs),
        strings: runs
            .iter()
            .take(limit)
            .map(|&run| printed(bytes, run))
            .collect(),
        strings_total: runs.len(),
    }
}

/// What a project needs from a binary: its container, every symbol it defines, and the
/// compilers it names.
pub(crate) struct Recon {
    pub(crate) format: Option<Format>,
    pub(crate) symbols: Vec<Symbol>,
    pub(crate) compilers: Vec<Compiler>,
}

/// The [`Recon`] of `bytes`, with compiler strings of at least 4 characters, as `rbit scan`
/// reads them by default.
pub(crate) fn identify(bytes: &[u8]) -> Recon {
    recon(bytes, &runs(bytes, 4))
}

fn recon(bytes: &[u8], runs: &[(usize, usize, bool)]) -> Recon {
    let file = object::File::parse(bytes).ok();
    Recon {
        format: format::format(bytes),
        symbols: names::symbols(file.as_ref()),
        compilers: names::compilers(
            bytes,
            file.as_ref(),
            runs.iter().map(|&run| printed(bytes, run).text),
        ),
    }
}

/// Sections that carry debug records, by the kind each names.
const DEBUG_SECTIONS: &[(&str, &str)] = &[
    (".debug_info", "dwarf"),
    (".debug", "dwarf1"),
    (".mdebug", "mdebug"),
    (".stab", "stabs"),
];

/// The debug records of an ELF, COFF or PE file, in section order, then its PDB path.
fn debug(bytes: &[u8]) -> Vec<Debug> {
    let Ok(file) = object::File::parse(bytes) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for section in file.sections() {
        let Ok(name) = section.name() else { continue };
        let data = section.data().unwrap_or_default();
        if name == ".comment" {
            for line in data.split(|&byte| byte == 0) {
                let text = String::from_utf8_lossy(line).trim().to_owned();
                if !text.is_empty()
                    && !found
                        .iter()
                        .any(|item: &Debug| item.text.as_ref() == Some(&text))
                {
                    found.push(Debug {
                        kind: "comment",
                        section: Some(name.to_owned()),
                        version: None,
                        text: Some(text),
                    });
                }
            }
            continue;
        }
        let Some(&(_, kind)) = DEBUG_SECTIONS.iter().find(|(prefix, _)| {
            name == *prefix
                || name
                    .strip_prefix(prefix)
                    .is_some_and(|rest| rest.starts_with('.'))
        }) else {
            continue;
        };
        found.push(Debug {
            kind,
            section: Some(name.to_owned()),
            version: (kind == "dwarf")
                .then(|| dwarf_version(data, file.is_little_endian()))
                .flatten(),
            text: None,
        });
    }
    if let Ok(Some(pdb)) = file.pdb_info() {
        found.push(Debug {
            kind: "pdb",
            section: None,
            version: None,
            text: Some(String::from_utf8_lossy(pdb.path()).into_owned()),
        });
    }
    found
}

/// The version of the first unit in `.debug_info`: a u16 after the unit length, which is 4
/// bytes, or 12 when its first word is `0xffffffff` (64-bit DWARF).
fn dwarf_version(data: &[u8], little: bool) -> Option<u16> {
    let at = if data.get(..4)? == [0xff; 4] { 12 } else { 4 };
    let pair: [u8; 2] = data.get(at..at + 2)?.try_into().ok()?;
    Some(if little {
        u16::from_le_bytes(pair)
    } else {
        u16::from_be_bytes(pair)
    })
}

/// Extensions of C, C++ and assembly sources and headers.
const SOURCE_EXTENSIONS: &[&str] = &["c", "cc", "cpp", "cxx", "h", "hpp", "s", "asm"];

/// Each distinct source file name in the strings, such as an assertion's `__FILE__`.
fn sources(bytes: &[u8], runs: &[(usize, usize, bool)]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for &run in runs {
        let text = printed(bytes, run).text;
        let tokens = text.split(|c: char| {
            !(c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '/' | '\\' | ':' | '+' | '-'))
        });
        for token in tokens {
            let token = token.trim_end_matches(['.', ':']);
            let Some((stem, extension)) = token.rsplit_once('.') else {
                continue;
            };
            let named = !stem.is_empty() && !stem.ends_with(['/', '\\', ':']);
            if named
                && SOURCE_EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str())
                && !names.iter().any(|seen| seen == token)
            {
                names.push(token.to_owned());
            }
        }
    }
    names
}

fn crypto(bytes: &[u8]) -> Vec<Found> {
    let mut patterns: Vec<(&'static str, &'static str, Vec<u8>)> = Vec::new();
    for (name, constant) in CONSTANTS {
        match constant {
            Constant::Bytes(table) => patterns.push((name, "bytes", table.to_vec())),
            Constant::Words(words) => {
                patterns.push((
                    name,
                    "little",
                    words.iter().flat_map(|w| w.to_le_bytes()).collect(),
                ));
                patterns.push((
                    name,
                    "big",
                    words.iter().flat_map(|w| w.to_be_bytes()).collect(),
                ));
            }
        }
    }
    // One pass over the file, trying only the patterns that start with the byte at hand.
    let mut by_first: [Vec<usize>; 256] = std::array::from_fn(|_| Vec::new());
    for (index, (_, _, pattern)) in patterns.iter().enumerate() {
        by_first[usize::from(pattern[0])].push(index);
    }
    let mut found = Vec::new();
    for (offset, &byte) in bytes.iter().enumerate() {
        for &index in &by_first[usize::from(byte)] {
            let (name, endian, pattern) = &patterns[index];
            if bytes[offset..].starts_with(pattern) {
                found.push(Found {
                    name,
                    offset,
                    endian,
                });
            }
        }
    }
    found
}

fn imports(bytes: &[u8]) -> Vec<Import> {
    let Ok(file) = object::File::parse(bytes) else {
        return Vec::new();
    };
    let Ok(imports) = file.imports() else {
        return Vec::new();
    };
    // A malformed entry ends the table: what follows it can't be trusted to be an import.
    imports
        .map_while(Result::ok)
        .map(|import| {
            let name = match import.name() {
                NameOrOrdinal::Name(name) => String::from_utf8_lossy(name).into_owned(),
                NameOrOrdinal::Ordinal(ordinal) => format!("#{ordinal}"),
            };
            Import {
                library: String::from_utf8_lossy(import.library()).into_owned(),
                tags: tags(&name),
                name,
            }
        })
        .collect()
}

fn tags(name: &str) -> Vec<&'static str> {
    let lower = name.to_ascii_lowercase();
    let bare = lower
        .strip_prefix("__imp_")
        .unwrap_or(&lower)
        .trim_start_matches('_');
    TAGS.iter()
        .filter(|(_, prefixes)| {
            prefixes
                .iter()
                .any(|prefix| match prefix.strip_suffix('$') {
                    Some(whole) => bare == whole,
                    None => bare.starts_with(prefix),
                })
        })
        .map(|(tag, _)| *tag)
        .collect()
}

const fn printable(byte: u8) -> bool {
    matches!(byte, b'\t' | 0x20..=0x7e)
}

/// The printable runs in ASCII and UTF-16LE of at least `min` characters, by offset, as
/// `(offset, characters, wide)`; text is built only for the runs read.
fn runs(bytes: &[u8], min: usize) -> Vec<(usize, usize, bool)> {
    let mut runs: Vec<(usize, usize, bool)> = Vec::new();
    let mut start = 0;
    for (offset, &byte) in bytes.iter().chain([&0]).enumerate() {
        if !printable(byte) {
            if offset - start >= min {
                runs.push((start, offset - start, false));
            }
            start = offset + 1;
        }
    }
    for alignment in 0..2 {
        let mut start = alignment;
        let mut offset = alignment;
        while offset < bytes.len() {
            let wide =
                offset + 1 < bytes.len() && printable(bytes[offset]) && bytes[offset + 1] == 0;
            if !wide {
                if (offset - start) / 2 >= min {
                    runs.push((start, (offset - start) / 2, true));
                }
                start = offset + 2;
            }
            offset += 2;
        }
        if start < bytes.len() && (offset - start) / 2 >= min {
            runs.push((start, (offset - start) / 2, true));
        }
    }
    runs.sort_unstable();
    runs
}

/// The text of one run.
fn printed(bytes: &[u8], (offset, length, wide): (usize, usize, bool)) -> Printable {
    Printable {
        offset,
        encoding: if wide { "utf-16le" } else { "ascii" },
        text: if wide {
            bytes[offset..offset + length * 2]
                .iter()
                .step_by(2)
                .map(|&b| char::from(b))
                .collect()
        } else {
            String::from_utf8_lossy(&bytes[offset..offset + length]).into_owned()
        },
    }
}
