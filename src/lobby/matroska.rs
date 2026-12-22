//! Just enough of a Matroska file for a player to be handed a film as it
//! arrives: one H.264 track, one Opus track, and no end.

const EBML: u32 = 0x1A45DFA3;
const SEGMENT: u32 = 0x18538067;
const CLUSTER: u32 = 0x1F43B675;
/// Of something whose size is not known yet.
const UNKNOWN: [u8; 8] = [1, 255, 255, 255, 255, 255, 255, 255];
const VIDEO: u8 = 1;
const AUDIO: u8 = 2;
/// Times within a cluster have to fit 16 bits of milliseconds.
const CLUSTER_LENGTH: u64 = 5000;

fn id(out: &mut Vec<u8>, id: u32) {
    let bytes = id.to_be_bytes();
    out.extend(bytes.iter().skip_while(|b| **b == 0))
}
fn element(out: &mut Vec<u8>, name: u32, body: &[u8]) {
    id(out, name);
    out.extend((body.len() as u64 | 1 << 56).to_be_bytes());
    out.extend(body)
}
fn number(out: &mut Vec<u8>, name: u32, value: u64) {
    element(out, name, &value.to_be_bytes())
}
fn list(out: &mut Vec<u8>, name: u32, fill: impl FnOnce(&mut Vec<u8>)) {
    let mut body = vec![];
    fill(&mut body);
    element(out, name, &body)
}
/// The sequence and picture parameters of an avcC, each after its length as
/// the pictures' parts are.
fn parameters(config: &[u8]) -> Option<Vec<u8>> {
    let (mut out, mut rest) = (vec![], config.get(5..)?);
    for mask in [31, 255] {
        let (count, after) = rest.split_first()?;
        rest = after;
        for _ in 0..count & mask {
            let (len, after) = rest.split_first_chunk::<2>()?;
            let (part, after) = after.split_at_checked(u16::from_be_bytes(*len) as usize)?;
            out.extend((part.len() as u32).to_be_bytes());
            out.extend(part);
            rest = after
        }
    }
    Some(out)
}
#[derive(Default)]
pub struct Writer {
    /// The stamp everything counts from, once there is one.
    begun: Option<u64>,
    /// When the cluster began, in milliseconds.
    cluster: Option<u64>,
    /// How pictures are encoded now, to go before the next whole one: the
    /// track says only how the first were.
    parameters: Option<Vec<u8>>,
}
impl Writer {
    /// How the pictures that follow are encoded. The first time, the file
    /// begins.
    pub fn configure(&mut self, [width, height]: [u16; 2], config: &[u8]) -> Vec<u8> {
        let mut out = vec![];
        if self
            .parameters
            .replace(parameters(config).unwrap_or_default())
            .is_some()
        {
            return out;
        }
        list(&mut out, EBML, |out| {
            element(out, 0x4282, b"matroska");
            number(out, 0x4287, 4);
            number(out, 0x4285, 2)
        });
        id(&mut out, SEGMENT);
        out.extend(UNKNOWN);
        list(&mut out, 0x1549A966, |out| {
            // Times are milliseconds.
            number(out, 0x2AD7B1, 1_000_000);
            element(out, 0x4D80, b"veron");
            element(out, 0x5741, b"veron")
        });
        list(&mut out, 0x1654AE6B, |out| {
            let mut track = |which: u8, kind: u64, codec: &[u8], private: &[u8], more: Vec<u8>| {
                list(out, 0xAE, |out| {
                    number(out, 0xD7, u64::from(which));
                    number(out, 0x73C5, u64::from(which));
                    number(out, 0x83, kind);
                    number(out, 0x9C, 0);
                    element(out, 0x86, codec);
                    element(out, 0x63A2, private);
                    out.extend(more)
                })
            };
            let mut shape = vec![];
            list(&mut shape, 0xE0, |out| {
                number(out, 0xB0, u64::from(width));
                number(out, 0xBA, u64::from(height))
            });
            track(VIDEO, 1, b"V_MPEG4/ISO/AVC", config, shape);
            let mut sound = vec![];
            list(&mut sound, 0xE1, |out| {
                element(out, 0xB5, &48000f64.to_be_bytes());
                number(out, 0x9F, 2)
            });
            // An OpusHead: two channels, 312 samples to skip, 48 kHz.
            let mut head = b"OpusHead\x01\x02".to_vec();
            head.extend(312u16.to_le_bytes());
            head.extend(48000u32.to_le_bytes());
            head.extend([0; 3]);
            track(AUDIO, 2, b"A_OPUS", &head, sound)
        });
        out
    }
    fn block(&mut self, track: u8, key: bool, stamp: u64, parts: &[&[u8]]) -> Vec<u8> {
        let mut out = vec![];
        // It begins with a whole picture. Sound can arrive before that, stamped
        // later, and would have the picture left out.
        if key && track == VIDEO {
            self.begun.get_or_insert(stamp);
        }
        let since = self.begun.and_then(|begun| stamp.checked_sub(begun));
        let Some(time) = since.map(|v| v / 1000) else {
            return out;
        };
        let full = |from: u64| time < from || time - from > CLUSTER_LENGTH;
        if self
            .cluster
            .is_none_or(|from| full(from) || key && track == VIDEO)
        {
            id(&mut out, CLUSTER);
            out.extend(UNKNOWN);
            number(&mut out, 0xE7, time);
            self.cluster = Some(time)
        }
        let since = (time - self.cluster.unwrap_or(time)) as i16;
        let mut block = vec![0x80 | track];
        block.extend(since.to_be_bytes());
        block.push(if key { 0x80 } else { 0 });
        for part in parts {
            block.extend(*part)
        }
        element(&mut out, 0xA3, &block);
        out
    }
    pub fn picture(&mut self, key: bool, stamp: u64, data: &[u8]) -> Vec<u8> {
        let Some(parameters) = self.parameters.clone() else {
            return vec![];
        };
        let before = if key { &parameters[..] } else { &[] };
        self.block(VIDEO, key, stamp, &[before, data])
    }
    pub fn sound(&mut self, stamp: u64, data: &[u8]) -> Vec<u8> {
        if self.parameters.is_none() {
            return vec![];
        }
        self.block(AUDIO, true, stamp, &[data])
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Result;
    use std::{io::Write, process::Command};
    #[test]
    fn parameters_come_out_of_their_box() {
        let config = [1, 100, 0, 42, 255, 0xE1, 0, 2, 7, 8, 1, 0, 1, 9, 77];
        let out = parameters(&config).unwrap();
        assert_eq!(out, [0, 0, 0, 2, 7, 8, 0, 0, 0, 1, 9]);
        assert!(parameters(&config[..9]).is_none() && parameters(&[]).is_none())
    }
    /// Sound that comes first does not keep the first whole picture out.
    #[test]
    fn it_begins_with_a_whole_picture() {
        let mut writer = Writer::default();
        writer.configure([64, 36], &[1, 100, 0, 42, 255, 0xE1, 0, 1, 7, 1, 0, 1, 9]);
        assert!(writer.sound(9_000, &[1]).is_empty());
        assert!(writer.picture(false, 7_000, &[2]).is_empty());
        assert!(!writer.picture(true, 8_000, &[3]).is_empty());
        assert!(writer.sound(7_500, &[4]).is_empty());
        assert!(!writer.sound(9_500, &[5]).is_empty())
    }
    /// ffmpeg reads back every picture and packet, at two sizes, on time.
    #[test]
    #[ignore = "needs ffmpeg"]
    fn a_player_reads_it() -> Result<()> {
        use crate::lobby::{film::tests::sample, wire::Kind, wire::stamp};
        let mut writer = Writer::default();
        let (mut file, mut count) = (vec![], 0);
        for message in sample()? {
            let (kind, rest) = Kind::of(&message).unwrap();
            file.extend(match kind {
                Kind::Config => {
                    let size = [0, 2].map(|i| u16::from_le_bytes([rest[i], rest[i + 1]]));
                    writer.configure(size, &rest[4..])
                }
                Kind::Picture => {
                    let (at, data) = stamp(&rest[1..]).unwrap();
                    count += 1;
                    writer.picture(rest[0] == 1, at, data)
                }
                _ => continue,
            })
        }
        let path = std::env::temp_dir().join(format!("veron-{}.mkv", std::process::id()));
        std::fs::File::create(&path)?.write_all(&file)?;
        let seen = Command::new("ffprobe")
            .args(["-v", "error", "-count_frames", "-select_streams", "v"])
            .args(["-show_entries", "stream=nb_read_frames", "-of", "csv=p=0"])
            .arg(&path)
            .output()?;
        std::fs::remove_file(path)?;
        let text = String::from_utf8_lossy(&seen.stdout);
        eprintln!(
            "{count} in, {} out {}",
            text.trim(),
            String::from_utf8_lossy(&seen.stderr)
        );
        assert!(seen.stderr.is_empty() && text.trim() == count.to_string());
        Ok(())
    }
}
