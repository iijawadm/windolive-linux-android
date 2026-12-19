//! The agent's voice in Live mode: PCM16 24 kHz mono played through the
//! wave mapper (Windows converts to the speaker's own format).

use std::collections::VecDeque;
use std::time::Instant;

use windows::Win32::Media::Audio::{
    CALLBACK_NULL, HWAVEOUT, WAVE_FORMAT_PCM, WAVE_MAPPER, WAVEFORMATEX, WAVEHDR, WHDR_DONE, waveOutClose, waveOutOpen,
    waveOutPrepareHeader, waveOutReset, waveOutUnprepareHeader, waveOutWrite,
};
use windows::core::PSTR;

use crate::app;

/// Plays the agent's voice as it arrives; `flush` stops it at once (the
/// person talked over it, or Live ended).
pub struct Player {
    handle: HWAVEOUT,
    /// Buffers handed to Windows, oldest first, kept until played.
    queue: VecDeque<(Box<WAVEHDR>, Vec<u8>)>,
    /// When the last queued sound should end (a little after, to be safe).
    until: Instant,
}

impl Player {
    pub fn open() -> Result<Player, String> {
        let format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 1,
            nSamplesPerSec: app::SAMPLE_RATE,
            nAvgBytesPerSec: app::SAMPLE_RATE * 2,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let mut handle = HWAVEOUT::default();
        // SAFETY: `format` and `handle` live for the call.
        let r = unsafe { waveOutOpen(Some(&mut handle), WAVE_MAPPER, &format, None, None, CALLBACK_NULL) };
        if r != 0 {
            return Err("No speaker found: Windolive will answer on the bar only.".into());
        }
        Ok(Player {
            handle,
            queue: VecDeque::new(),
            until: Instant::now(),
        })
    }

    /// Queue `pcm` after what is already playing.
    pub fn play(&mut self, pcm: &[u8]) {
        self.reap();
        let pcm = &pcm[..pcm.len() & !1];
        if pcm.is_empty() {
            return;
        }
        let mut data = pcm.to_vec();
        let mut header = Box::new(WAVEHDR {
            lpData: PSTR(data.as_mut_ptr()),
            dwBufferLength: data.len() as u32,
            ..Default::default()
        });
        let size = size_of::<WAVEHDR>() as u32;
        // SAFETY: the header and its data stay in `queue` until Windows is
        // done with them (reap, flush or drop unprepare them first).
        let ok = unsafe {
            waveOutPrepareHeader(self.handle, &mut *header, size) == 0
                && waveOutWrite(self.handle, &mut *header, size) == 0
        };
        if !ok {
            // SAFETY: unprepare is harmless on a header that was not prepared.
            unsafe {
                waveOutUnprepareHeader(self.handle, &mut *header, size);
            }
            return;
        }
        let now = Instant::now();
        self.until = self.until.max(now) + app::pcm_duration(pcm.len());
        self.queue.push_back((header, data));
    }

    /// The agent is talking (sound queued and not over yet).
    pub fn playing(&mut self) -> bool {
        self.reap();
        !self.queue.is_empty() && Instant::now() < self.until
    }

    /// Stop now and drop what is queued.
    pub fn flush(&mut self) {
        // SAFETY: reset returns every queued buffer as done.
        unsafe {
            waveOutReset(self.handle);
        }
        self.reap();
        self.until = Instant::now();
    }

    fn reap(&mut self) {
        while self.queue.front().is_some_and(|(h, _)| h.dwFlags & WHDR_DONE != 0) {
            let (mut header, _data) = self.queue.pop_front().expect("checked");
            // SAFETY: a played header of this device.
            unsafe {
                waveOutUnprepareHeader(self.handle, &mut *header, size_of::<WAVEHDR>() as u32);
            }
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.flush();
        // SAFETY: every buffer is returned by the reset above.
        unsafe {
            for (header, _) in self.queue.iter_mut() {
                waveOutUnprepareHeader(self.handle, &mut **header, size_of::<WAVEHDR>() as u32);
            }
            waveOutClose(self.handle);
        }
    }
}
