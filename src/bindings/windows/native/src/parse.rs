//! Markup in encodings that are not Unicode's, decoded by Windows or the Rust core.

#[cfg(all(not(feature = "rust-encodings"), any(feature = "rust-xml", feature = "native-xml")))]
use math_motif_c::common::clear;
use math_motif_c::common::{MMLStatus, MMLText, internal};
use math_motif_c::guard;
#[cfg(all(not(feature = "rust-encodings"), any(feature = "rust-xml", feature = "native-xml")))]
use math_motif_c::limits::MML_LIMIT_MARKUP_BYTES;
use math_motif_c::node::{MMLNode, mml_node_parse};
#[cfg(all(not(feature = "rust-encodings"), any(feature = "rust-xml", feature = "native-xml")))]
use windows::Win32::Foundation::{ERROR_INVALID_FLAGS, ERROR_SUCCESS, GetLastError};
#[cfg(all(not(feature = "rust-encodings"), any(feature = "rust-xml", feature = "native-xml")))]
use windows::Win32::Globalization::{MB_ERR_INVALID_CHARS, MULTI_BYTE_TO_WIDE_CHAR_FLAGS, MultiByteToWideChar};
#[cfg(all(not(feature = "rust-encodings"), any(feature = "rust-xml", feature = "native-xml")))]
use windows::Win32::System::Registry::{HKEY_CLASSES_ROOT, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW};
#[cfg(all(not(feature = "rust-encodings"), any(feature = "rust-xml", feature = "native-xml")))]
use windows::core::{HSTRING, w};

/// `mml_node_parse`, also for a document whose XML declaration names a legacy encoding.
/// The build selects Windows code pages or the Rust core's encoding tables.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mmlw_node_parse(data: *const u8, length: usize, result: *mut *mut MMLNode, detail: *mut *mut MMLText) -> MMLStatus {
    guard!(unsafe { internal(result, detail) }, {
        #[cfg(any(feature = "rust-encodings", not(any(feature = "rust-xml", feature = "native-xml"))))]
        {
            unsafe { mml_node_parse(data, length, result, detail) }
        }
        #[cfg(all(not(feature = "rust-encodings"), any(feature = "rust-xml", feature = "native-xml")))]
        {
            let markup = if data.is_null() { &[][..] } else { unsafe { std::slice::from_raw_parts(data, length) } };
            match unicode(markup) {
                Ok(None) => unsafe { mml_node_parse(data, length, result, detail) },
                Ok(Some(decoded)) => unsafe { mml_node_parse(decoded.as_ptr(), decoded.len(), result, detail) },
                Err(()) => {
                    // As `mml_node_parse` leaves them: no tree, and no detail without a place for the tree.
                    unsafe { clear(result, detail) };
                    if result.is_null() {
                        return MMLStatus::InvalidArgument;
                    }
                    if !detail.is_null() {
                        unsafe { detail.write(MMLText::new("encoding".to_string())) };
                    }
                    MMLStatus::InvalidMarkup
                }
            }
        }
    })
}

/// `markup` as UTF-8, if its XML declaration names an encoding that is not Unicode's: `None` for markup
/// to parse as it is, and an error for an encoding that Windows does not know or bytes that are not in
/// it. What else is wrong with a document the core finds.
#[cfg(all(not(feature = "rust-encodings"), any(feature = "rust-xml", feature = "native-xml")))]
fn unicode(markup: &[u8]) -> Result<Option<Vec<u8>>, ()> {
    if markup.len() > MML_LIMIT_MARKUP_BYTES || !markup.starts_with(b"<?xml") {
        return Ok(None);
    }
    let Some(end) = markup.windows(2).position(|pair| pair == b"?>") else { return Ok(None) };
    let Some(name) = encoding(&markup[..end]) else { return Ok(None) };
    if name.len() >= 3 && name[..3].eq_ignore_ascii_case(b"utf") {
        return Ok(None);
    }
    let page = code_page(name).ok_or(())?;
    let text = String::from_utf16(&decode(page, markup).ok_or(())?).map_err(|_| ())?;
    // The declaration was read as ASCII, so in this encoding it must say the same.
    if !text.starts_with("<?xml") {
        return Err(());
    }
    // A byte order mark goes before what the declaration says.
    let mut decoded = vec![0xEF, 0xBB, 0xBF];
    decoded.extend_from_slice(text.as_bytes());
    Ok(Some(decoded))
}

/// The name after `encoding=` in an XML declaration, between its quotes.
#[cfg(all(not(feature = "rust-encodings"), any(feature = "rust-xml", feature = "native-xml")))]
fn encoding(declaration: &[u8]) -> Option<&[u8]> {
    let start = declaration.windows(8).position(|word| word == b"encoding")? + 8;
    let mut rest = declaration[start..].trim_ascii_start();
    rest = rest.strip_prefix(b"=")?.trim_ascii_start();
    let quote = *rest.first().filter(|quote| matches!(quote, b'"' | b'\''))?;
    let length = rest[1..].iter().position(|&byte| byte == quote)?;
    Some(&rest[1..=length])
}

/// The code page for a character set's name, from the names Windows keeps in its registry, where one
/// name may stand for another.
#[cfg(all(not(feature = "rust-encodings"), any(feature = "rust-xml", feature = "native-xml")))]
fn code_page(name: &[u8]) -> Option<u32> {
    // A name is letters, digits and a few signs: nothing that names another key.
    let is_name = |name: &str| !name.is_empty() && name.len() <= 64 && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_.:".contains(&byte));
    let mut name = std::str::from_utf8(name).ok()?.to_string();
    for _ in 0..4 {
        if !is_name(&name) {
            return None;
        }
        let key = HSTRING::from(format!("MIME\\Database\\Charset\\{name}"));
        let mut page = 0u32;
        let mut size = size_of::<u32>() as u32;
        let found = unsafe { RegGetValueW(HKEY_CLASSES_ROOT, &key, w!("InternetEncoding"), RRF_RT_REG_DWORD, None, Some((&raw mut page).cast()), Some(&mut size)) };
        if found == ERROR_SUCCESS {
            return Some(page);
        }
        let mut alias = [0u16; 128];
        let mut size = size_of_val(&alias) as u32;
        let found = unsafe { RegGetValueW(HKEY_CLASSES_ROOT, &key, w!("AliasForCharset"), RRF_RT_REG_SZ, None, Some(alias.as_mut_ptr().cast()), Some(&mut size)) };
        if found != ERROR_SUCCESS {
            return None;
        }
        let length = alias.iter().position(|&unit| unit == 0).unwrap_or(alias.len());
        name = String::from_utf16(&alias[..length]).ok()?;
    }
    None
}

/// `bytes` of a code page as UTF-16, or `None` where they are not characters of it.
#[cfg(all(not(feature = "rust-encodings"), any(feature = "rust-xml", feature = "native-xml")))]
fn decode(page: u32, bytes: &[u8]) -> Option<Vec<u16>> {
    if bytes.is_empty() {
        return Some(Vec::new());
    }
    // Some code pages, such as ISO-2022-JP's, take no flags, and then say nothing of what is malformed.
    for flags in [MB_ERR_INVALID_CHARS, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0)] {
        let length = unsafe { MultiByteToWideChar(page, flags, bytes, None) };
        if length <= 0 {
            if unsafe { GetLastError() } == ERROR_INVALID_FLAGS {
                continue;
            }
            return None;
        }
        let mut text = vec![0u16; length as usize];
        let written = unsafe { MultiByteToWideChar(page, flags, bytes, Some(&mut text)) };
        return (written == length).then_some(text);
    }
    None
}
