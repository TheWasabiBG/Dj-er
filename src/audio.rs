//! Plays sound through Windows.

use std::thread;
use std::time::Duration;
use windows::Win32::Media::Audio::*;

pub const RATE: u32 = 44_100;
/// Samples for one ear in one block, about 12 ms.
const BLOCK: usize = 512;
const BLOCKS: usize = 4;

/// Plays stereo sound on this thread. `fill` writes the next block, and returns false when there is no more.
/// Does nothing on a computer without sound.
pub fn play(mut fill: impl FnMut(&mut [i16]) -> bool) {
    let format = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: 2,
        nSamplesPerSec: RATE,
        nAvgBytesPerSec: RATE * 4,
        nBlockAlign: 4,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    let size = size_of::<WAVEHDR>() as u32;
    let mut sound = vec![[0i16; BLOCK * 2]; BLOCKS];
    let mut headers = vec![WAVEHDR::default(); BLOCKS];
    let mut device = HWAVEOUT::default();
    // SAFETY: the format and the device handle live until waveOutOpen returns.
    if unsafe { waveOutOpen(Some(&mut device), WAVE_MAPPER, &format, None, None, CALLBACK_NULL) } != 0 {
        return;
    }
    // Windows writes to the headers from another thread.
    let busy = |header: *const WAVEHDR| unsafe { (&raw const (*header).dwFlags).read_volatile() } & WHDR_INQUEUE != 0;
    'playing: loop {
        for (block, header) in sound.iter_mut().zip(&mut headers) {
            while busy(header) {
                thread::sleep(Duration::from_millis(2));
            }
            if !fill(block) {
                break 'playing;
            }
            // SAFETY: Windows is done with this block, and both it and its header stay in place until the
            // waiting below has ended.
            unsafe {
                if header.dwFlags & WHDR_PREPARED == 0 {
                    header.lpData = windows::core::PSTR(block.as_mut_ptr().cast());
                    header.dwBufferLength = size_of_val(block) as u32;
                    waveOutPrepareHeader(device, header, size);
                }
                if waveOutWrite(device, header, size) != 0 {
                    break 'playing; // Such as when the headphones were unplugged.
                }
            }
        }
    }
    // SAFETY: the reset gives every block back, so nothing uses them after this.
    unsafe {
        while headers.iter().any(|header| busy(header)) {
            if waveOutReset(device) != 0 {
                break;
            }
        }
        for header in &mut headers {
            waveOutUnprepareHeader(device, header, size);
        }
        waveOutClose(device);
    }
}
