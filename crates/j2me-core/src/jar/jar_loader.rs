use super::manifest::Manifest;
use std::collections::HashMap;

pub const MAX_JAR_ENTRY_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_JAR_TOTAL_BYTES: usize = 48 * 1024 * 1024;
pub const MAX_JAR_ENTRIES: usize = 4096;

const LOCAL_FILE_HEADER_SIG: u32 = 0x04034b50;

pub fn decode_text_utf8_or_cp1251(bytes: &[u8]) -> String {
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.to_string();
    }
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        let ch = match b {
            0x00..=0x7F => b as char,
            0xA8 => 'Ё',
            0xB8 => 'ё',
            0xB9 => '№',
            0xC0..=0xFF => char::from_u32(0x0410 + (b - 0xC0) as u32).unwrap_or('?'),
            _ => b as char,
        };
        out.push(ch);
    }
    out
}

fn normalize_jar_path(raw: &str) -> String {
    let replaced = raw.replace('\\', "/");
    let trailing_slash = replaced.ends_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for segment in replaced.split('/') {
        if segment.is_empty() || segment == "." {
            continue;
        }
        parts.push(segment);
    }
    let mut normalized = parts.join("/");
    if trailing_slash && !normalized.is_empty() {
        normalized.push('/');
    }
    normalized
}

enum EntryExtract {
    Data(Vec<u8>),
    Skip,
}

fn extract_entry_bytes(
    method: u16,
    comp_data: &[u8],
    entry_name: &str,
    total_uncompressed_bytes: &mut usize,
) -> Result<EntryExtract, String> {
    let remaining_budget = MAX_JAR_TOTAL_BYTES.saturating_sub(*total_uncompressed_bytes);
    let entry_limit = MAX_JAR_ENTRY_BYTES.min(remaining_budget);

    match method {
        0 => {
            if comp_data.len() > MAX_JAR_ENTRY_BYTES {
                return Err(format!(
                    "JAR entry '{}' exceeds max entry size ({} bytes)",
                    entry_name, MAX_JAR_ENTRY_BYTES
                ));
            }
            if comp_data.len() > remaining_budget {
                return Err(format!(
                    "JAR total uncompressed size exceeds limit ({} bytes)",
                    MAX_JAR_TOTAL_BYTES
                ));
            }
            *total_uncompressed_bytes = total_uncompressed_bytes.saturating_add(comp_data.len());
            Ok(EntryExtract::Data(comp_data.to_vec()))
        }
        8 => match miniz_oxide::inflate::decompress_to_vec_with_limit(comp_data, entry_limit) {
            Ok(data) => {
                *total_uncompressed_bytes = total_uncompressed_bytes.saturating_add(data.len());
                Ok(EntryExtract::Data(data))
            }
            Err(err) if err.status == miniz_oxide::inflate::TINFLStatus::HasMoreOutput => Err(
                format!(
                    "JAR entry '{}' exceeds decompression limit (entry max {} bytes, total max {} bytes)",
                    entry_name, MAX_JAR_ENTRY_BYTES, MAX_JAR_TOTAL_BYTES
                ),
            ),
            Err(_) => Ok(EntryExtract::Skip),
        },
        _ => Ok(EntryExtract::Skip),
    }
}

#[derive(Debug, Clone, Default)]
pub struct JarArchive {
    pub manifest: Option<Manifest>,
    pub entries: HashMap<String, Vec<u8>>,
}

impl JarArchive {
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let mut entries = HashMap::new();
        let mut total_uncompressed_bytes: usize = 0;

        // Scan backwards for End of Central Directory (EOCD) signature: 0x06054b50
        if bytes.len() < 22 {
            return Err("File too small to be a valid ZIP/JAR".to_string());
        }

        let search_start = if bytes.len() > 65557 {
            bytes.len() - 65557
        } else {
            0
        };
        let mut eocd_pos = None;
        for i in (search_start..=bytes.len() - 22).rev() {
            if bytes[i] == 0x50
                && bytes[i + 1] == 0x4b
                && bytes[i + 2] == 0x05
                && bytes[i + 3] == 0x06
            {
                eocd_pos = Some(i);
                break;
            }
        }

        let eocd_pos =
            eocd_pos.ok_or_else(|| "ZIP End of Central Directory not found".to_string())?;
        let total_entries =
            u16::from_le_bytes([bytes[eocd_pos + 10], bytes[eocd_pos + 11]]) as usize;
        if total_entries > MAX_JAR_ENTRIES {
            return Err(format!(
                "JAR archive has {} entries, exceeding limit ({})",
                total_entries, MAX_JAR_ENTRIES
            ));
        }
        let cd_offset = u32::from_le_bytes([
            bytes[eocd_pos + 16],
            bytes[eocd_pos + 17],
            bytes[eocd_pos + 18],
            bytes[eocd_pos + 19],
        ]) as usize;

        // Detect prepended / SFX / DoCoMo headers shifting central directory
        let mut shift = 0isize;
        let cd_valid = cd_offset.checked_add(4).is_some_and(|end| {
            end <= bytes.len() && bytes[cd_offset..end] == [0x50, 0x4b, 0x01, 0x02]
        });
        if !cd_valid {
            for i in 0..bytes.len().saturating_sub(4) {
                if bytes[i] == 0x50
                    && bytes[i + 1] == 0x4b
                    && bytes[i + 2] == 0x01
                    && bytes[i + 3] == 0x02
                {
                    shift = i as isize - cd_offset as isize;
                    break;
                }
            }
        }

        let mut pos = (cd_offset as isize).saturating_add(shift).max(0) as usize;
        for _ in 0..total_entries {
            if pos.checked_add(46).is_none_or(|end| end > bytes.len()) {
                break;
            }
            let sig =
                u32::from_le_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]]);
            if sig != 0x02014b50 {
                break;
            }
            let method = u16::from_le_bytes([bytes[pos + 10], bytes[pos + 11]]);
            let compressed_size = u32::from_le_bytes([
                bytes[pos + 20],
                bytes[pos + 21],
                bytes[pos + 22],
                bytes[pos + 23],
            ]) as usize;
            let _uncompressed_size = u32::from_le_bytes([
                bytes[pos + 24],
                bytes[pos + 25],
                bytes[pos + 26],
                bytes[pos + 27],
            ]) as usize;
            let fname_len = u16::from_le_bytes([bytes[pos + 28], bytes[pos + 29]]) as usize;
            let extra_len = u16::from_le_bytes([bytes[pos + 30], bytes[pos + 31]]) as usize;
            let comment_len = u16::from_le_bytes([bytes[pos + 32], bytes[pos + 33]]) as usize;
            let raw_local_offset = u32::from_le_bytes([
                bytes[pos + 42],
                bytes[pos + 43],
                bytes[pos + 44],
                bytes[pos + 45],
            ]) as usize;
            let local_header_offset = (raw_local_offset as isize).saturating_add(shift).max(0) as usize;

            let fname_start = pos + 46;
            let fname_end = match fname_start.checked_add(fname_len) {
                Some(end) if end <= bytes.len() => end,
                _ => break,
            };
            let name_bytes = &bytes[fname_start..fname_end];
            let name = decode_text_utf8_or_cp1251(name_bytes);

            // Next entry in Central Directory
            pos = match fname_end
                .checked_add(extra_len)
                .and_then(|p| p.checked_add(comment_len))
            {
                Some(next_pos) => next_pos,
                None => break,
            };

            // Extract file content from local header (validating local signature 0x04034b50)
            if local_header_offset
                .checked_add(30)
                .is_some_and(|end| end <= bytes.len())
            {
                let local_sig = u32::from_le_bytes([
                    bytes[local_header_offset],
                    bytes[local_header_offset + 1],
                    bytes[local_header_offset + 2],
                    bytes[local_header_offset + 3],
                ]);
                if local_sig != LOCAL_FILE_HEADER_SIG {
                    continue;
                }
                let loc_fname_len = u16::from_le_bytes([
                    bytes[local_header_offset + 26],
                    bytes[local_header_offset + 27],
                ]) as usize;
                let loc_extra_len = u16::from_le_bytes([
                    bytes[local_header_offset + 28],
                    bytes[local_header_offset + 29],
                ]) as usize;
                let data_start = match (local_header_offset + 30)
                    .checked_add(loc_fname_len)
                    .and_then(|p| p.checked_add(loc_extra_len))
                {
                    Some(ds) => ds,
                    None => continue,
                };

                if let Some(data_end) = data_start.checked_add(compressed_size) {
                    if data_end <= bytes.len() {
                        let clean_name = normalize_jar_path(&name);
                        if clean_name.is_empty() {
                            continue;
                        }
                        if !entries.contains_key(&clean_name) && entries.len() >= MAX_JAR_ENTRIES {
                            return Err(format!(
                                "JAR archive exceeds maximum entry limit ({})",
                                MAX_JAR_ENTRIES
                            ));
                        }
                        let comp_data = &bytes[data_start..data_end];
                        match extract_entry_bytes(
                            method,
                            comp_data,
                            &clean_name,
                            &mut total_uncompressed_bytes,
                        )? {
                            EntryExtract::Data(uncomp_data) => {
                                entries.insert(clean_name, uncomp_data);
                            }
                            EntryExtract::Skip => {}
                        }
                    }
                }
            }
        }

        // Resilient fallback: scan local file headers directly if central directory yielded 0 entries
        if entries.is_empty() {
            let mut i: usize = 0;
            while i.checked_add(30).is_some_and(|end| end <= bytes.len()) {
                let sig = u32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
                if sig == LOCAL_FILE_HEADER_SIG {
                    let method = u16::from_le_bytes([bytes[i + 8], bytes[i + 9]]);
                    let comp_size = u32::from_le_bytes([
                        bytes[i + 18],
                        bytes[i + 19],
                        bytes[i + 20],
                        bytes[i + 21],
                    ]) as usize;
                    let fname_len = u16::from_le_bytes([bytes[i + 26], bytes[i + 27]]) as usize;
                    let extra_len = u16::from_le_bytes([bytes[i + 28], bytes[i + 29]]) as usize;
                    let name_start = i + 30;
                    if let Some(name_end) = name_start.checked_add(fname_len) {
                        if name_end <= bytes.len() {
                            let name = decode_text_utf8_or_cp1251(&bytes[name_start..name_end]);
                            if let Some(data_start) = name_end.checked_add(extra_len) {
                                if let Some(data_end) = data_start.checked_add(comp_size) {
                                    if comp_size > 0 && data_end <= bytes.len() {
                                        let clean_name = normalize_jar_path(&name);
                                        if !clean_name.is_empty() {
                                            if !entries.contains_key(&clean_name)
                                                && entries.len() >= MAX_JAR_ENTRIES
                                            {
                                                return Err(format!(
                                                    "JAR archive exceeds maximum entry limit ({})",
                                                    MAX_JAR_ENTRIES
                                                ));
                                            }
                                            let comp_data = &bytes[data_start..data_end];
                                            if let EntryExtract::Data(uncomp) = extract_entry_bytes(
                                                method,
                                                comp_data,
                                                &clean_name,
                                                &mut total_uncompressed_bytes,
                                            )? {
                                                entries.insert(clean_name, uncomp);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                i += 1;
            }
        }

        let mut manifest = entries
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("META-INF/MANIFEST.MF"))
            .map(|(_, data)| decode_text_utf8_or_cp1251(data))
            .map(|text| Manifest::parse(&text));

        // Auto-heal missing or incomplete manifest
        let needs_synthesis = match &manifest {
            None => true,
            Some(m) => m.get_primary_midlet_class().is_none(),
        };

        if needs_synthesis {
            let mut candidate_class = None;
            for (name, data) in &entries {
                if name.ends_with(".class") && data.len() >= 8 {
                    if let Ok(cf) = crate::classfile::class_file::ClassFile::parse(data) {
                        let has_start_app = cf.methods.iter().any(|m| m.name == "startApp");
                        let is_midlet =
                            cf.super_class.as_deref() == Some("javax/microedition/midlet/MIDlet");
                        if has_start_app || is_midlet {
                            candidate_class = Some(cf.this_class.replace('/', "."));
                            break;
                        }
                    }
                }
            }
            if let Some(cls) = candidate_class {
                let mut m = manifest.unwrap_or_default();
                m.properties
                    .entry("MIDlet-1".to_string())
                    .or_insert_with(|| format!("App, , {}", cls));
                m.properties
                    .entry("MIDlet-Name".to_string())
                    .or_insert_with(|| cls.clone());
                m.properties
                    .entry("MIDlet-Version".to_string())
                    .or_insert_with(|| "1.0.0".to_string());
                m.properties
                    .entry("MIDlet-Vendor".to_string())
                    .or_insert_with(|| "AutoGenerated".to_string());
                m.properties
                    .entry("MicroEdition-Configuration".to_string())
                    .or_insert_with(|| "CLDC-1.1".to_string());
                m.properties
                    .entry("MicroEdition-Profile".to_string())
                    .or_insert_with(|| "MIDP-2.0".to_string());
                manifest = Some(m);
            }
        }

        Ok(Self { manifest, entries })
    }

    pub fn get_entry(&self, path: &str) -> Option<&[u8]> {
        let normalized = normalize_jar_path(path.trim());
        let clean = normalized.trim_end_matches('/');

        // 1. Exact match
        if let Some(data) = self.entries.get(clean) {
            return Some(data.as_slice());
        }

        // 2. Case-insensitive match
        for (key, val) in &self.entries {
            if key.eq_ignore_ascii_case(clean) {
                return Some(val.as_slice());
            }
        }

        // 3. Basename/suffix search
        let filename = if let Some(idx) = clean.rfind('/') {
            &clean[idx + 1..]
        } else {
            clean
        };

        if !filename.is_empty() {
            for (key, val) in &self.entries {
                let entry_fname = if let Some(idx) = key.rfind('/') {
                    &key[idx + 1..]
                } else {
                    key.as_str()
                };
                if entry_fname.eq_ignore_ascii_case(filename) {
                    return Some(val.as_slice());
                }
            }
        }

        None
    }

    pub fn class_names(&self) -> Vec<String> {
        self.entries
            .keys()
            .filter(|k| k.ends_with(".class"))
            .map(|k| k.trim_end_matches(".class").replace('/', "."))
            .collect()
    }

    pub fn decode_text_utf8_or_cp1251(bytes: &[u8]) -> String {
        decode_text_utf8_or_cp1251(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a minimal valid ZIP archive with stored (0) or raw-deflated (8) entries.
    fn build_zip(entries: &[(&str, u16, &[u8], u32)]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut cd = Vec::new();

        for &(name, method, comp_data, uncomp_len) in entries {
            let local_offset = out.len() as u32;
            let name_bytes = name.as_bytes();

            // Local file header
            out.extend_from_slice(&0x04034b50u32.to_le_bytes());
            out.extend_from_slice(&20u16.to_le_bytes()); // version
            out.extend_from_slice(&0u16.to_le_bytes()); // flags
            out.extend_from_slice(&method.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes()); // mod time
            out.extend_from_slice(&0u16.to_le_bytes()); // mod date
            out.extend_from_slice(&0u32.to_le_bytes()); // crc32
            out.extend_from_slice(&(comp_data.len() as u32).to_le_bytes());
            out.extend_from_slice(&uncomp_len.to_le_bytes());
            out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes()); // extra len
            out.extend_from_slice(name_bytes);
            out.extend_from_slice(comp_data);

            // Central directory header
            cd.extend_from_slice(&0x02014b50u32.to_le_bytes());
            cd.extend_from_slice(&20u16.to_le_bytes()); // version made by
            cd.extend_from_slice(&20u16.to_le_bytes()); // version needed
            cd.extend_from_slice(&0u16.to_le_bytes()); // flags
            cd.extend_from_slice(&method.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes()); // mod time
            cd.extend_from_slice(&0u16.to_le_bytes()); // mod date
            cd.extend_from_slice(&0u32.to_le_bytes()); // crc32
            cd.extend_from_slice(&(comp_data.len() as u32).to_le_bytes());
            cd.extend_from_slice(&uncomp_len.to_le_bytes());
            cd.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes()); // extra len
            cd.extend_from_slice(&0u16.to_le_bytes()); // comment len
            cd.extend_from_slice(&0u16.to_le_bytes()); // disk start
            cd.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
            cd.extend_from_slice(&0u32.to_le_bytes()); // external attrs
            cd.extend_from_slice(&local_offset.to_le_bytes());
            cd.extend_from_slice(name_bytes);
        }

        let cd_offset = out.len() as u32;
        let cd_size = cd.len() as u32;
        out.extend_from_slice(&cd);

        // EOCD
        out.extend_from_slice(&0x06054b50u32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());

        out
    }

    #[test]
    fn rejects_single_entry_deflate_zip_bomb() {
        // Compress 16 MiB + 4 KiB of zeros (~16 KB compressed)
        let raw_len = MAX_JAR_ENTRY_BYTES + 4096;
        let payload = vec![0u8; raw_len];
        let compressed = miniz_oxide::deflate::compress_to_vec(&payload, 6);
        assert!(compressed.len() < 64 * 1024);

        let zip = build_zip(&[("bomb.bin", 8, &compressed, raw_len as u32)]);
        let err = JarArchive::parse(&zip).expect_err("single entry > 16 MiB must be rejected");
        assert!(
            err.contains("exceeds decompression limit"),
            "unexpected error: {}",
            err
        );
    }

    #[test]
    fn rejects_multi_entry_total_size_zip_bomb() {
        // 4 entries of 13 MiB each = 52 MiB > MAX_JAR_TOTAL_BYTES (48 MiB)
        let chunk_len = 13 * 1024 * 1024;
        let payload = vec![0u8; chunk_len];
        let compressed = miniz_oxide::deflate::compress_to_vec(&payload, 6);

        let zip = build_zip(&[
            ("a.bin", 8, &compressed, chunk_len as u32),
            ("b.bin", 8, &compressed, chunk_len as u32),
            ("c.bin", 8, &compressed, chunk_len as u32),
            ("d.bin", 8, &compressed, chunk_len as u32),
        ]);
        let err = JarArchive::parse(&zip).expect_err("total > 48 MiB must be rejected");
        assert!(
            err.contains("exceeds decompression limit"),
            "unexpected error: {}",
            err
        );
    }

    #[test]
    fn rejects_excessive_entry_count() {
        // Synthetic EOCD claiming MAX_JAR_ENTRIES + 1 entries
        let mut eocd = Vec::new();
        eocd.extend_from_slice(&0x06054b50u32.to_le_bytes());
        eocd.extend_from_slice(&0u16.to_le_bytes());
        eocd.extend_from_slice(&0u16.to_le_bytes());
        eocd.extend_from_slice(&((MAX_JAR_ENTRIES + 1) as u16).to_le_bytes());
        eocd.extend_from_slice(&((MAX_JAR_ENTRIES + 1) as u16).to_le_bytes());
        eocd.extend_from_slice(&0u32.to_le_bytes());
        eocd.extend_from_slice(&0u32.to_le_bytes());
        eocd.extend_from_slice(&0u16.to_le_bytes());

        let err = JarArchive::parse(&eocd).expect_err("entry count > MAX_JAR_ENTRIES must fail");
        assert!(err.contains("exceeding limit"), "unexpected error: {}", err);
    }

    #[test]
    fn normalizes_backslashes_and_dot_slash_paths() {
        let manifest_data = b"MIDlet-Name: NormTest\r\nMIDlet-1: NormTest, , Main\r\n";
        let img_data = b"PNGDATA";
        let zip = build_zip(&[
            (".\\META-INF\\MANIFEST.MF", 0, manifest_data, manifest_data.len() as u32),
            ("./res/./sub\\sprite.png", 0, img_data, img_data.len() as u32),
        ]);

        let jar = JarArchive::parse(&zip).expect("valid JAR must parse");
        assert!(jar.entries.contains_key("META-INF/MANIFEST.MF"));
        assert!(jar.entries.contains_key("res/sub/sprite.png"));
        assert_eq!(
            jar.manifest.as_ref().and_then(|m| m.midlet_name()),
            Some("NormTest")
        );
        assert_eq!(jar.get_entry(".\\res\\sub\\sprite.png"), Some(&img_data[..]));
    }

    #[test]
    fn skips_entry_with_invalid_local_header_signature() {
        let payload = b"hello";
        let mut zip = build_zip(&[("a.txt", 0, payload, payload.len() as u32)]);
        // Corrupt local file header signature (0x04034b50 -> 0xdeadbeef)
        zip[0] = 0xef;
        zip[1] = 0xbe;
        zip[2] = 0xad;
        zip[3] = 0xde;

        let jar = JarArchive::parse(&zip).expect("should safely skip corrupted local header");
        assert!(!jar.entries.contains_key("a.txt"));
    }
}
