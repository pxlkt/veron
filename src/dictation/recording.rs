//! Someone's voice for tests of the real models.
use super::gate::RATE;

/// What `VERON_SPEECH_SAMPLE` says, a 16 kHz mono 16-bit WAV file. Without
/// one, what needs it is skipped.
pub fn recording() -> Option<Vec<i16>> {
    let Some(path) = std::env::var_os("VERON_SPEECH_SAMPLE") else {
        println!("skipped: VERON_SPEECH_SAMPLE is not set");
        return None;
    };
    let bytes = std::fs::read(path).unwrap();
    let rate = u32::from_le_bytes(bytes[24..28].try_into().unwrap());
    assert_eq!(rate as usize, RATE);
    let data = bytes.windows(4).position(|w| w == b"data").unwrap() + 8;
    let samples = bytes[data..].as_chunks::<2>().0.iter();
    Some(samples.map(|b| i16::from_le_bytes(*b)).collect())
}
