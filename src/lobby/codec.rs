//! H.264 through FFmpeg's libraries (codec.c), which give each picture back
//! as soon as it is done. `ffmpeg` itself keeps one or two to itself.
use anyhow::{Context, Result, bail, ensure};
use std::{
    ffi::{CString, c_char, c_int},
    os::fd::{BorrowedFd, RawFd},
    ptr::NonNull,
};

#[repr(C)]
struct VeronEncoder {
    _private: [u8; 0],
}
#[repr(C)]
struct VeronDecoder {
    _private: [u8; 0],
}

unsafe extern "C" {
    fn veron_enc_new(
        kind: c_int,
        device: *const c_char,
        width: c_int,
        height: c_int,
        rate: c_int,
        bits: c_int,
    ) -> *mut VeronEncoder;
    fn veron_enc_free(e: *mut VeronEncoder);
    fn veron_enc_extradata(e: *const VeronEncoder, len: *mut c_int) -> *const u8;
    fn veron_enc_encode(
        e: *mut VeronEncoder,
        bgra: *const u8,
        pts: i64,
        force_key: c_int,
        out_data: *mut *const u8,
        out_len: *mut c_int,
        out_key: *mut c_int,
        out_pts: *mut i64,
    ) -> c_int;

    fn veron_dec_new(device: *const c_char, avcc: *const u8, len: c_int) -> *mut VeronDecoder;
    fn veron_dec_free(d: *mut VeronDecoder);
    fn veron_dec_decode(
        d: *mut VeronDecoder,
        data: *const u8,
        len: c_int,
        pts: i64,
        card: c_int,
        out: *mut Raw,
    ) -> c_int;
    fn veron_dec_draw(
        d: *mut VeronDecoder,
        picture: *const Raw,
        to: *mut u8,
        stride: c_int,
    ) -> c_int;
    fn veron_picture_free(picture: *mut Raw);
}

/// What encodes: a graphics card through VA-API, by its render node, NVIDIA's
/// own, or the processor.
#[derive(Clone, Debug)]
pub enum Way {
    Vaapi(String),
    Nvenc,
    X264,
}
impl Way {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Vaapi(_) => "h264_vaapi",
            Self::Nvenc => "h264_nvenc",
            Self::X264 => "libx264",
        }
    }
}
/// The render node of every graphics card.
pub fn render_nodes() -> Vec<String> {
    let mut nodes: Vec<_> = (std::fs::read_dir("/dev/dri")
        .into_iter()
        .flatten()
        .flatten())
    .map(|e| e.path())
    .filter(|p| p.to_string_lossy().contains("renderD"))
    .map(|p| p.to_string_lossy().into_owned())
    .collect();
    nodes.sort();
    nodes
}

pub struct Encoded {
    pub key: bool,
    pub stamp: u64,
    pub data: Vec<u8>,
}

pub struct Encoder {
    raw: NonNull<VeronEncoder>,
    pub size: [u32; 2],
    pub config: Vec<u8>,
}
// The C context is owned exclusively by one thread at a time.
unsafe impl Send for Encoder {}

impl Drop for Encoder {
    fn drop(&mut self) {
        unsafe { veron_enc_free(self.raw.as_ptr()) }
    }
}
impl Encoder {
    pub fn new(way: &Way, size: [u32; 2], rate: u32, bits: u32) -> Result<Self> {
        let (kind, dev) = match way {
            Way::Vaapi(path) => (0, Some(CString::new(path.as_str())?)),
            Way::Nvenc => (1, None),
            Way::X264 => (2, None),
        };
        let ptr = unsafe {
            veron_enc_new(
                kind,
                dev.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
                size[0] as c_int,
                size[1] as c_int,
                rate as c_int,
                bits as c_int,
            )
        };
        let raw = NonNull::new(ptr).with_context(|| format!("{} did not open", way.name()))?;
        let mut len: c_int = 0;
        let extra = unsafe {
            let data = veron_enc_extradata(raw.as_ptr(), &mut len);
            std::slice::from_raw_parts(data, len.max(0) as usize)
        };
        let config = avcc_box(extra).context("encoder gave no H.264 parameters")?;
        Ok(Self { raw, size, config })
    }
    pub fn encode(&mut self, bgra: &[u8], stamp: u64, force_key: bool) -> Result<Option<Encoded>> {
        let need = self.size[0] as usize * self.size[1] as usize * 4;
        ensure!(bgra.len() >= need, "a picture of another size");
        let mut data: *const u8 = std::ptr::null();
        let mut len: c_int = 0;
        let mut key: c_int = 0;
        let mut pts: i64 = 0;
        let got = unsafe {
            veron_enc_encode(
                self.raw.as_ptr(),
                bgra.as_ptr(),
                stamp as i64,
                c_int::from(force_key),
                &mut data,
                &mut len,
                &mut key,
                &mut pts,
            )
        };
        if got < 0 {
            bail!("H.264 encode failed");
        }
        if got == 0 {
            return Ok(None);
        }
        let raw = unsafe { std::slice::from_raw_parts(data, len.max(0) as usize) };
        let avcc = annex_b_to_avcc(raw);
        if avcc.is_empty() {
            return Ok(None);
        }
        Ok(Some(Encoded {
            key: key != 0,
            stamp: pts.max(0) as u64,
            data: avcc,
        }))
    }
}

/// `VeronPicture` in codec.c.
#[repr(C)]
struct Raw {
    hold: *mut std::ffi::c_void,
    pts: i64,
    modifier: u64,
    surface: u64,
    width: i32,
    height: i32,
    fd: RawFd,
    offset: u32,
    pitch: u32,
}
/// A decoded picture.
pub struct Picture(Raw);
// Whatever it holds counts who has it on its own.
unsafe impl Send for Picture {}
impl Drop for Picture {
    fn drop(&mut self) {
        unsafe { veron_picture_free(&mut self.0) }
    }
}
/// Where on the graphics card a picture is, as BGRX.
pub struct OnCard<'a> {
    pub file: BorrowedFd<'a>,
    pub modifier: u64,
    pub offset: u32,
    pub stride: u32,
    /// The card has a few places for pictures, and this is which it is in.
    pub place: u64,
}
impl Picture {
    pub fn size(&self) -> [u32; 2] {
        [self.0.width as u32, self.0.height as u32]
    }
    pub fn stamp(&self) -> u64 {
        self.0.pts as u64
    }
    pub fn on_card(&self) -> Option<OnCard<'_>> {
        (self.0.fd >= 0).then(|| OnCard {
            // It is open for as long as we are.
            file: unsafe { BorrowedFd::borrow_raw(self.0.fd) },
            modifier: self.0.modifier,
            offset: self.0.offset,
            stride: self.0.pitch,
            place: self.0.surface,
        })
    }
}
pub struct Decoder(NonNull<VeronDecoder>);
unsafe impl Send for Decoder {}
impl Drop for Decoder {
    fn drop(&mut self) {
        unsafe { veron_dec_free(self.0.as_ptr()) }
    }
}
impl Decoder {
    /// For pictures encoded as this avcC box's contents say. The graphics card
    /// with this render node decodes them, or without one the processor.
    pub fn new(node: Option<&str>, avcc: &[u8]) -> Result<Self> {
        let node = node.map(CString::new).transpose()?;
        let device = node.as_ref().map_or(std::ptr::null(), |v| v.as_ptr());
        let raw = unsafe { veron_dec_new(device, avcc.as_ptr(), avcc.len() as c_int) };
        Ok(Self(NonNull::new(raw).context("nothing decodes H.264")?))
    }
    /// With `card` the picture stays on the graphics card, if it can.
    pub fn decode(&mut self, data: &[u8], stamp: u64, card: bool) -> Result<Option<Picture>> {
        let mut out = std::mem::MaybeUninit::uninit();
        let got = unsafe {
            veron_dec_decode(
                self.0.as_ptr(),
                data.as_ptr(),
                data.len() as c_int,
                stamp as i64,
                card as c_int,
                out.as_mut_ptr(),
            )
        };
        match got {
            0 => Ok(None),
            1 => Ok(Some(Picture(unsafe { out.assume_init() }))),
            _ => bail!("a picture cannot be decoded"),
        }
    }
    /// How many bytes apart the rows are that `draw` draws.
    pub fn stride(width: u32) -> usize {
        (width as usize * 4).next_multiple_of(64)
    }
    /// Draw a picture that is not on the card, as BGRX.
    pub fn draw(&mut self, picture: &Picture, to: &mut [u8]) -> Result<()> {
        let [w, h] = picture.size();
        let stride = Self::stride(w);
        ensure!(
            picture.0.fd < 0 && to.len() >= stride * h as usize,
            "no room for a picture"
        );
        let (to, stride) = (to.as_mut_ptr(), stride as c_int);
        let drawn = unsafe { veron_dec_draw(self.0.as_ptr(), &picture.0, to, stride) };
        ensure!(drawn == 0, "a picture cannot be drawn");
        Ok(())
    }
}

/// Split an Annex B H.264 byte stream into individual NAL units.
fn nalus(bytes: &[u8]) -> Vec<&[u8]> {
    let mut out = vec![];
    let mut i = 0;
    let mut start = None;
    while i < bytes.len() {
        let code = if i + 3 < bytes.len() && bytes[i..i + 4] == [0, 0, 0, 1] {
            4
        } else if i + 2 < bytes.len() && bytes[i..i + 3] == [0, 0, 1] {
            3
        } else {
            0
        };
        if code > 0 {
            if let Some(s) = start
                && i > s
            {
                out.push(&bytes[s..i]);
            }
            i += code;
            start = Some(i);
        } else {
            i += 1;
        }
    }
    if let Some(s) = start
        && s < bytes.len()
    {
        out.push(&bytes[s..]);
    }
    out
}

/// Build an avcC decoder configuration record from Annex B extradata, or pass
/// through an existing avcC box.
fn avcc_box(extradata: &[u8]) -> Option<Vec<u8>> {
    if extradata.first() == Some(&1) && extradata.len() >= 7 {
        return Some(extradata.to_vec());
    }
    let units = nalus(extradata);
    let sps: Vec<&[u8]> = units
        .iter()
        .copied()
        .filter(|n| !n.is_empty() && (n[0] & 0x1f) == 7)
        .collect();
    let pps: Vec<&[u8]> = units
        .iter()
        .copied()
        .filter(|n| !n.is_empty() && (n[0] & 0x1f) == 8)
        .collect();
    let first = sps.first()?;
    if first.len() < 4 || pps.is_empty() {
        return None;
    }
    let mut out = vec![
        1,
        first[1],
        first[2],
        first[3],
        0xff, // 4-byte NALU lengths
        0xe0 | (sps.len().min(31) as u8),
    ];
    for s in sps.iter().take(31) {
        out.extend((s.len() as u16).to_be_bytes());
        out.extend(*s);
    }
    out.push(pps.len().min(255) as u8);
    for p in pps.iter().take(255) {
        out.extend((p.len() as u16).to_be_bytes());
        out.extend(*p);
    }
    Some(out)
}

/// Convert Annex B H.264 NALUs into 4-byte length-prefixed AVCC format.
fn annex_b_to_avcc(bytes: &[u8]) -> Vec<u8> {
    let units = nalus(bytes);
    if units.is_empty() {
        return bytes.to_vec();
    }
    let mut out = Vec::with_capacity(bytes.len() + units.len() * 4);
    for nalu in units {
        // Skip AUD (type 9) which adds nothing on a framed WebSocket.
        if nalu.is_empty() || (nalu[0] & 0x1f) == 9 {
            continue;
        }
        out.extend((nalu.len() as u32).to_be_bytes());
        out.extend(nalu);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn annex_b_converts_to_avcc() {
        let extra = [
            0, 0, 0, 1, 0x67, 0x64, 0x00, 0x2a, 0xac, 0, 0, 1, 0x68, 0xee,
        ];
        let box_bytes = avcc_box(&extra).unwrap();
        assert_eq!(
            box_bytes,
            [
                1, 0x64, 0x00, 0x2a, 0xff, 0xe1, 0, 5, 0x67, 0x64, 0x00, 0x2a, 0xac, 1, 0, 2, 0x68,
                0xee
            ]
        );
        let pkt = annex_b_to_avcc(&[0, 0, 0, 1, 0x09, 0x10, 0, 0, 1, 0x65, 1, 2, 3]);
        assert_eq!(pkt, [0, 0, 0, 4, 0x65, 1, 2, 3]);
    }

    /// Every picture comes out when it went in, in its colors to the edge.
    #[test]
    fn pictures_do_not_wait_for_the_next() -> Result<()> {
        let size = [326, 180];
        let mut encoder = Encoder::new(&Way::X264, size, 60, 1_000_000)?;
        let mut decoder = Decoder::new(None, &encoder.config)?;
        let color = [40, 120, 220, 255];
        let pixels = color.repeat(326 * 180);
        for i in 0..5 {
            let stamp = i * 16_667;
            let encoded = encoder.encode(&pixels, stamp, i == 0)?.unwrap();
            assert_eq!((encoded.key, encoded.stamp), (i == 0, stamp));
            let picture = decoder.decode(&encoded.data, stamp, true)?.unwrap();
            assert_eq!((picture.size(), picture.stamp()), (size, stamp));
            let stride = Decoder::stride(size[0]);
            let mut drawn = vec![0; stride * 180];
            decoder.draw(&picture, &mut drawn)?;
            for [x, y] in [[0, 0], [160, 90], [325, 0], [325, 179]] {
                let at = &drawn[y * stride + x * 4..][..3];
                assert!(
                    at.iter().zip(color).all(|(a, b)| a.abs_diff(b) < 8),
                    "{x} {y} {at:?}"
                )
            }
        }
        Ok(())
    }
    /// Another film altogether is no reason for a whole picture.
    #[test]
    fn whole_pictures_do_not_come_unasked() -> Result<()> {
        let mut encoder = Encoder::new(&Way::X264, [320, 180], 30, 1_000_000)?;
        for i in 0..90u64 {
            let cut = i >= 60;
            let pixels: Vec<u8> = (0..320 * 180 * 4u64)
                .map(|v| if cut { (v * v / 7) as u8 } else { 20 })
                .collect();
            let encoded = encoder.encode(&pixels, i * 33_333, i == 0)?.unwrap();
            assert_eq!(encoded.key, i == 0, "{i}")
        }
        Ok(())
    }
    /// The graphics card has them decoded within a few milliseconds, in few
    /// places.
    #[test]
    #[ignore = "needs VA-API"]
    fn pictures_stay_on_the_card() -> Result<()> {
        let size = [1920, 1080];
        for node in render_nodes() {
            let mut encoder = Encoder::new(&Way::Vaapi(node.clone()), size, 60, 8_000_000)?;
            let mut decoder = Decoder::new(Some(&node), &encoder.config)?;
            let mut places = std::collections::BTreeSet::new();
            let (mut times, mut shown) = (vec![], None);
            for i in 0..90usize {
                let pixels: Vec<u8> = (0..1920 * 1080)
                    .flat_map(|p| {
                        let (x, y) = (p % 1920 + i * 4, p / 1920);
                        [(x ^ y) as u8, (x / 3) as u8, (y / 2) as u8, 255]
                    })
                    .collect();
                let start = std::time::Instant::now();
                let encoded = encoder.encode(&pixels, i as u64, i == 0)?.unwrap();
                let middle = start.elapsed();
                let picture = decoder.decode(&encoded.data, i as u64, true)?.unwrap();
                times.push((start.elapsed() - middle, middle));
                places.insert(picture.on_card().unwrap().place);
                // One is shown while the next is made.
                shown = Some(picture)
            }
            assert_eq!(shown.unwrap().size(), size);
            times.sort();
            eprintln!(
                "{node}: {:?} (decoded, encoded), {} places",
                times[45],
                places.len()
            );
            assert!(places.len() <= 16)
        }
        Ok(())
    }
}
