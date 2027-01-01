use crate::encoding::decode_text_auto;
use crate::tools::{silent_command, WorkflowTools};
use quick_xml::events::Event;
use quick_xml::Reader;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::process::Stdio;
use std::sync::OnceLock;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct WimImageInfo {
    pub index: u32,
    pub name: String,
    pub edition_id: String,
    pub build: String,
    pub sp_build: String,
    pub build_ver: String,
    pub arch: String,
}

fn arch_code_to_str(code: &str) -> String {
    match code.trim() {
        "9" => "X64".into(),
        "12" => "ARM64".into(),
        _ => "X86".into(),
    }
}

pub fn parse_wim_xml_images(xml: &str) -> Result<Vec<WimImageInfo>, String> {
    static WIM_RE: OnceLock<Regex> = OnceLock::new();
    let re = WIM_RE.get_or_init(|| Regex::new(r"(?s)<WIM\b.*</WIM>").unwrap());
    let body = re
        .find(xml)
        .map(|m| m.as_str())
        .unwrap_or(xml)
        .trim_start_matches('\u{feff}');

    let mut reader = Reader::from_str(body);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();
    let mut path_stack: Vec<String> = Vec::new();
    let mut images = Vec::new();
    let mut cur: Option<WimImageInfo> = None;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref())
                    .to_ascii_uppercase();
                if tag == "IMAGE" {
                    let mut info = WimImageInfo::default();
                    for attr in e.attributes().flatten() {
                        let k = String::from_utf8_lossy(attr.key.as_ref()).to_ascii_uppercase();
                        if k == "INDEX" {
                            if let Ok(v) = attr.unescape_value() {
                                info.index = v.trim().parse::<u32>().unwrap_or(0);
                            }
                        }
                    }
                    cur = Some(info);
                }
                path_stack.push(tag);
            }
            Ok(Event::End(e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref())
                    .to_ascii_uppercase();
                if tag == "IMAGE" {
                    if let Some(mut info) = cur.take() {
                        info.build_ver = format!("{}.{}", info.build, info.sp_build);
                        if info.arch.is_empty() {
                            info.arch = "X64".into();
                        }
                        images.push(info);
                    }
                }
                path_stack.pop();
            }
            Ok(Event::Text(t)) => {
                if let Some(info) = cur.as_mut() {
                    let text = t.unescape().map(|s| s.into_owned()).unwrap_or_default();
                    let rel_path = path_stack
                        .iter()
                        .skip_while(|s| s.as_str() != "IMAGE")
                        .skip(1)
                        .map(String::as_str)
                        .collect::<Vec<_>>()
                        .join("/");
                    match rel_path.as_str() {
                        "NAME" => info.name = text,
                        "WINDOWS/EDITIONID" => info.edition_id = text,
                        "WINDOWS/ARCH" => info.arch = arch_code_to_str(&text),
                        "WINDOWS/VERSION/BUILD" => info.build = text,
                        "WINDOWS/VERSION/SPBUILD" => info.sp_build = text,
                        _ => {}
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(format!("Failed parsing WIM XML: {e}")),
            _ => {}
        }
        buf.clear();
    }

    Ok(images)
}

fn read_wim_xml_direct(image_path: &Path) -> Option<String> {
    let mut f = File::open(image_path).ok()?;
    let file_len = f.metadata().ok()?.len();
    if file_len < 208 {
        return None;
    }
    let mut hdr = [0u8; 208];
    f.read_exact(&mut hdr).ok()?;

    let magic = &hdr[0..8];
    if magic != b"MSWIM\0\0\0" && magic != b"WLPWM\0\0\0" {
        return None;
    }
    let hdr_size = u32::from_le_bytes(hdr[8..12].try_into().ok()?);
    if hdr_size < 208 {
        return None;
    }

    // RESHDR_DISK_SHORT rhXmlData starts at offset 72 in WIMHEADER_V1_PACKED:
    // [0..8]: size (56-bit LE) | flags (high byte); [8..16]: offset (u64 LE)
    let raw_sf = u64::from_le_bytes(hdr[72..80].try_into().ok()?);
    let size = raw_sf & 0x00FF_FFFF_FFFF_FFFF;
    let flags = (raw_sf >> 56) as u8;
    let offset = u64::from_le_bytes(hdr[80..88].try_into().ok()?);

    // Must be uncompressed (bit 0x04 = compressed) and within sane bounds
    if (flags & 0x04) != 0 || !(16..=32 * 1024 * 1024).contains(&size) {
        return None;
    }
    if offset.checked_add(size)? > file_len {
        return None;
    }

    f.seek(SeekFrom::Start(offset)).ok()?;
    let mut xml_bytes = vec![0u8; size as usize];
    f.read_exact(&mut xml_bytes).ok()?;

    let units: Vec<u16> = xml_bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    let xml = String::from_utf16_lossy(&units)
        .trim_start_matches('\u{feff}')
        .to_string();
    if xml.contains("<WIM") && xml.contains("</WIM>") {
        Some(xml)
    } else {
        None
    }
}

pub fn read_wim_xml_images(image_path: &Path, tools: &WorkflowTools) -> Result<Vec<WimImageInfo>, String> {
    // 1. Direct pure-Rust WIMHEADER_V1_PACKED rhXmlData read (<1 ms, zero external tools, exact UTF-16LE)
    if let Some(xml) = read_wim_xml_direct(image_path) {
        if let Ok(imgs) = parse_wim_xml_images(&xml) {
            if !imgs.is_empty() {
                return Ok(imgs);
            }
        }
    }

    // 2. Fallback: 7-Zip [1].xml stream (works on multi-image WIM/ESD)
    if let Some(ref sz) = tools.seven_zip_path {
        if let Ok(out) = silent_command(sz)
            .args(["x", "-so"])
            .arg(image_path)
            .arg("[1].xml")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
        {
            if out.stdout.len() > 10 {
                let text = decode_text_auto(&out.stdout);
                if let Ok(imgs) = parse_wim_xml_images(&text) {
                    if !imgs.is_empty() {
                        return Ok(imgs);
                    }
                }
            }
        }

        // 3. Fallback: 7-Zip metadata comment (`7z l -slt -sccUTF-8` exposes <WIM> XML on single-image WIMs)
        if let Ok(out) = silent_command(sz)
            .args(["l", "-slt", "-sccUTF-8"])
            .arg(image_path)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
        {
            if !out.stdout.is_empty() {
                let text = decode_text_auto(&out.stdout);
                if let Ok(imgs) = parse_wim_xml_images(&text) {
                    if !imgs.is_empty() {
                        return Ok(imgs);
                    }
                }
            }
        }
    }

    // 4. Fallback: wimlib info --xml
    if let Some(ref wimlib) = tools.wimlib_path {
        if let Ok(out) = silent_command(wimlib)
            .arg("info")
            .arg(image_path)
            .arg("--xml")
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
        {
            let text = decode_text_auto(&out.stdout);
            if let Ok(imgs) = parse_wim_xml_images(&text) {
                if !imgs.is_empty() {
                    return Ok(imgs);
                }
            }
            let combined = format!("{text}\n{}", decode_text_auto(&out.stderr));
            if let Ok(imgs) = parse_wim_xml_images(&combined) {
                if !imgs.is_empty() {
                    return Ok(imgs);
                }
            }
        }
    }

    Err(format!(
        "无法从源镜像读取 WIM/ESD XML 元数据: {}",
        image_path.display()
    ))
}

pub fn select_image_for_scan<'a>(
    images: &'a [WimImageInfo],
    image_index: u32,
    preferred_edition: &str,
) -> Result<&'a WimImageInfo, String> {
    if images.is_empty() {
        return Err("源镜像中不包含任何 WIM/ESD 卷。".into());
    }
    if image_index > 0 {
        if let Some(img) = images.iter().find(|i| i.index == image_index) {
            return Ok(img);
        }
    }
    if !preferred_edition.trim().is_empty() {
        if let Some(img) = images
            .iter()
            .find(|i| i.edition_id.eq_ignore_ascii_case(preferred_edition.trim()))
        {
            return Ok(img);
        }
    }
    Ok(&images[0])
}

pub fn select_image_for_build<'a>(
    images: &'a [WimImageInfo],
    preferred_index: u32,
    preferred_edition: &str,
) -> Result<&'a WimImageInfo, String> {
    if images.is_empty() {
        return Err("No images found inside source WIM/ESD.".into());
    }
    let ed_trimmed = preferred_edition.trim();
    // 1. Honor explicit index first when edition is unspecified OR matches the image at that index
    //    (fixes multi-volume images where multiple volumes share the same EditionID, e.g. Admin + NewAccount Pro).
    if preferred_index > 0 {
        if let Some(img) = images.iter().find(|i| i.index == preferred_index) {
            if ed_trimmed.is_empty() || img.edition_id.eq_ignore_ascii_case(ed_trimmed) {
                return Ok(img);
            }
        }
    }
    // 2. Otherwise match preferred_edition (e.g. default editionIndex=1 + editionName="Professional"
    //    against an MSDN multi-edition ISO where index 1 is Home/Core and index 2 is Professional).
    if !ed_trimmed.is_empty() {
        if let Some(img) = images
            .iter()
            .find(|i| i.edition_id.eq_ignore_ascii_case(ed_trimmed))
        {
            return Ok(img);
        }
    }
    // 3. Fall back to preferred_index if edition did not match any volume.
    if preferred_index > 0 {
        if let Some(img) = images.iter().find(|i| i.index == preferred_index) {
            return Ok(img);
        }
    }
    Ok(&images[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_wim_xml_with_trailing_warning() {
        let raw = r#"WARNING: ignoring something
<WIM>
  <IMAGE INDEX="1">
    <NAME>Windows 11 Home</NAME>
    <WINDOWS>
      <ARCH>9</ARCH>
      <EDITIONID>Core</EDITIONID>
      <VERSION><BUILD>26300</BUILD><SPBUILD>10253</SPBUILD></VERSION>
    </WINDOWS>
  </IMAGE>
  <IMAGE INDEX="2">
    <NAME>Windows 11 Pro</NAME>
    <WINDOWS>
      <ARCH>9</ARCH>
      <EDITIONID>Professional</EDITIONID>
      <VERSION><BUILD>26300</BUILD><SPBUILD>10253</SPBUILD></VERSION>
    </WINDOWS>
  </IMAGE>
</WIM>
trailing note"#;
        let imgs = parse_wim_xml_images(raw).unwrap();
        assert_eq!(imgs.len(), 2);
        assert_eq!(imgs[1].edition_id, "Professional");
        assert_eq!(imgs[1].build_ver, "26300.10253");
        assert_eq!(imgs[1].arch, "X64");
        let picked = select_image_for_build(&imgs, 1, "Professional").unwrap();
        assert_eq!(picked.index, 2);

        // Multi-volume same-EditionID image: selecting index 2 with edition="Professional" must pick index 2
        let dual_pro = vec![
            WimImageInfo {
                index: 1,
                name: "Admin Pro".into(),
                edition_id: "Professional".into(),
                ..Default::default()
            },
            WimImageInfo {
                index: 2,
                name: "NewAccount Pro".into(),
                edition_id: "Professional".into(),
                ..Default::default()
            },
        ];
        assert_eq!(
            select_image_for_build(&dual_pro, 2, "Professional").unwrap().index,
            2
        );
        assert_eq!(
            select_image_for_scan(&dual_pro, 2, "Professional").unwrap().index,
            2
        );
    }

    #[test]
    fn reads_wim_xml_directly_from_binary_header() {
        let xml_body = "\u{feff}<WIM><IMAGE INDEX=\"1\"><NAME>Windows 11 专业版</NAME><WINDOWS><ARCH>9</ARCH><EDITIONID>Professional</EDITIONID><VERSION><BUILD>26300</BUILD><SPBUILD>10253</SPBUILD></VERSION></WINDOWS></IMAGE></WIM>";
        let xml_bytes: Vec<u8> = xml_body
            .encode_utf16()
            .flat_map(|u| u.to_le_bytes())
            .collect();
        let offset = 208u64;
        let size = xml_bytes.len() as u64;

        let mut hdr = [0u8; 208];
        hdr[0..8].copy_from_slice(b"MSWIM\0\0\0");
        hdr[8..12].copy_from_slice(&208u32.to_le_bytes());
        hdr[72..80].copy_from_slice(&size.to_le_bytes()); // flags = 0 (uncompressed)
        hdr[80..88].copy_from_slice(&offset.to_le_bytes());
        hdr[88..96].copy_from_slice(&size.to_le_bytes());

        let tmp = std::env::temp_dir().join(format!("ws_wim_hdr_test_{}.wim", std::process::id()));
        let mut payload = Vec::with_capacity(208 + xml_bytes.len());
        payload.extend_from_slice(&hdr);
        payload.extend_from_slice(&xml_bytes);
        std::fs::write(&tmp, payload).unwrap();

        let xml = read_wim_xml_direct(&tmp).expect("should read xml directly from header");
        let imgs = parse_wim_xml_images(&xml).unwrap();
        let _ = std::fs::remove_file(&tmp);

        assert_eq!(imgs.len(), 1);
        assert_eq!(imgs[0].name, "Windows 11 专业版");
        assert_eq!(imgs[0].edition_id, "Professional");
        assert_eq!(imgs[0].build_ver, "26300.10253");
        assert_eq!(imgs[0].arch, "X64");
    }
}
