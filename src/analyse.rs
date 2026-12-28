//! Works out the tempo and the musical key of a song.

use std::f32::consts::TAU;

/// The sound to analyse has one channel at this rate.
pub const RATE: u32 = 11_025;
const NAMES: [&str; 12] = ["C", "Db", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B"];
/// How much each note, counted from the key's own note, is heard in a song in that key. From Sha'ath's KeyFinder.
const MAJOR: [f32; 12] = [7.24, 3.50, 3.58, 2.85, 5.82, 4.56, 2.45, 7.00, 3.39, 4.56, 4.07, 4.46];
const MINOR: [f32; 12] = [7.00, 3.14, 4.36, 5.40, 3.67, 4.09, 3.91, 6.20, 3.63, 2.87, 5.36, 3.83];

/// Beats per minute, or None for sound without a steady beat. Very fast songs may get half their tempo.
pub fn tempo(sound: &[f32]) -> Option<u32> {
    const WINDOW: usize = 512;
    const HOP: usize = 64;
    let per_second = RATE as f32 / HOP as f32;
    if sound.len() < RATE as usize * 8 {
        return None;
    }
    // How much louder the sound got at each moment, over all pitches.
    let mut before = vec![0.0; WINDOW / 2];
    let mut onsets: Vec<f32> = sound
        .windows(WINDOW)
        .step_by(HOP)
        .map(|window| {
            let now: Vec<f32> = spectrum(window).iter().map(|power| (1.0 + 100.0 * power.sqrt()).ln()).collect();
            let rise = now.iter().zip(&before).map(|(now, before)| (now - before).max(0.0)).sum();
            before = now;
            rise
        })
        .collect();
    // Take away the local average, so that loud and quiet parts count the same.
    let half = (per_second * 0.4) as usize;
    let mut sums = vec![0.0f64];
    onsets.iter().for_each(|onset| sums.push(sums[sums.len() - 1] + *onset as f64));
    for (i, onset) in onsets.iter_mut().enumerate() {
        let (from, to) = (i.saturating_sub(half), (i + half).min(sums.len() - 1));
        *onset = (*onset - ((sums[to] - sums[from]) / (to - from) as f64) as f32).max(0.0);
    }
    let average = onsets.iter().sum::<f32>() / onsets.len() as f32;
    onsets.iter_mut().for_each(|onset| *onset -= average);

    // How well the song matches itself when moved by each number of steps.
    let longest = (per_second * 60.0 / 60.0 * 8.0) as usize + 2;
    let matches: Vec<f32> = (0..longest.min(onsets.len()))
        .map(|lag| onsets.iter().zip(&onsets[lag..]).map(|(a, b)| a * b).sum::<f32>() / (onsets.len() - lag) as f32)
        .collect();
    let at = |lag: f32| {
        let (i, part) = (lag as usize, lag.fract());
        matches.get(i + 1).map_or(0.0, |next| matches[i] * (1.0 - part) + next * part)
    };
    let score = |bpm: f32| {
        let beat = per_second * 60.0 / bpm;
        // One beat counts double, because a tempo of two thirds fits at two, four and eight beats too.
        let fit: f32 = [1.0, 1.0, 2.0, 4.0, 8.0].iter().map(|beats| at(beat * beats)).sum();
        // Half and double tempo fit nearly as well. People choose the one nearest to this.
        fit * (-0.5 * ((bpm / 125.0).log2() / 0.8).powi(2)).exp()
    };
    let best = (600..2000).map(|bpm| bpm as f32 / 10.0).max_by(|a, b| score(*a).total_cmp(&score(*b)))?;
    // A steady beat gives a clear match compared to the song's match with itself unmoved.
    (at(per_second * 60.0 / best) > 0.05 * matches[0]).then(|| best.round() as u32)
}

/// The key as DJs write it, with its name: "8A Am".
pub fn key(sound: &[f32]) -> Option<String> {
    const WINDOW: usize = 8192;
    // Every peak as a note number and its strength. Each moment counts the same, loud or quiet.
    let mut peaks = Vec::new();
    for window in sound.windows(WINDOW).step_by(WINDOW / 2) {
        let power = spectrum(window);
        // Only peaks are notes. Drums are spread out.
        let bins = (40..1500).filter(|bin| power[*bin] > power[bin - 1] && power[*bin] > power[bin + 1]);
        let heard: Vec<(f32, f32)> = bins
            .map(|bin| {
                // The real peak is between the bins. A curve through the three loudest finds it.
                let [a, b, c] = [power[bin - 1], power[bin], power[bin + 1]].map(|power| (power + 1e-20).ln());
                let bin_at = bin as f32 + 0.5 * (a - c) / (a - 2.0 * b + c);
                let pitch = bin_at * RATE as f32 / WINDOW as f32;
                (69.0 + 12.0 * (pitch / 440.0).log2(), b.exp().sqrt())
            })
            .collect();
        let total: f32 = heard.iter().map(|(_, strength)| strength).sum();
        if total > 1e-3 {
            peaks.extend(heard.into_iter().map(|(note, strength)| (note, strength / total)));
        }
    }
    // How far the song is tuned from the usual 440 Hz, as part of a note.
    let (sin, cos) = peaks.iter().fold((0.0, 0.0), |(sin, cos), (note, strength)| {
        let (s, c) = (note * TAU).sin_cos();
        (sin + s * strength, cos + c * strength)
    });
    let tuning = sin.atan2(cos) / TAU;
    let mut notes = [0.0f32; 12];
    for (note, strength) in peaks {
        notes[(note - tuning).round() as usize % 12] += strength;
    }
    if notes.iter().sum::<f32>() == 0.0 {
        return None;
    }
    let fit = |profile: &[f32; 12], root: usize| {
        let (a, b) = (notes.iter().sum::<f32>() / 12.0, profile.iter().sum::<f32>() / 12.0);
        let spread = profile.iter().map(|p| (p - b).powi(2)).sum::<f32>().sqrt();
        (0..12).map(|i| (notes[(root + i) % 12] - a) * (profile[i] - b)).sum::<f32>() / spread
    };
    let (minor, root) = (0..24)
        .map(|i| (i >= 12, i % 12))
        .max_by(|a, b| {
            let fit = |(minor, root): (bool, usize)| fit(if minor { &MINOR } else { &MAJOR }, root);
            fit(*a).total_cmp(&fit(*b))
        })?;
    Some(key_name(root, minor))
}

/// The number goes around the circle of fifths. A minor key has the number of the major key with the same notes.
fn key_name(root: usize, minor: bool) -> String {
    let same_notes = if minor { root + 3 } else { root };
    let number = (same_notes * 7 + 7) % 12 + 1;
    format!("{number}{} {}{}", if minor { "A" } else { "B" }, NAMES[root], if minor { "m" } else { "" })
}

/// The power at each pitch from zero to half the rate. The length has to be a power of two.
fn spectrum(sound: &[f32]) -> Vec<f32> {
    let n = sound.len();
    let bits = n.trailing_zeros();
    // A window that fades in and out, in the order the steps below need.
    let mut re: Vec<f32> = (0..n)
        .map(|i| {
            let i = i.reverse_bits() >> (usize::BITS - bits);
            sound[i] * (0.5 - 0.5 * (TAU * i as f32 / n as f32).cos())
        })
        .collect();
    let mut im = vec![0.0f32; n];
    let mut half = 1;
    while half < n {
        for k in 0..half {
            let (sin, cos) = (-TAU / 2.0 * k as f32 / half as f32).sin_cos();
            for a in (k..n).step_by(half * 2) {
                let b = a + half;
                let (x, y) = (re[b] * cos - im[b] * sin, re[b] * sin + im[b] * cos);
                (re[b], im[b]) = (re[a] - x, im[a] - y);
                (re[a], im[a]) = (re[a] + x, im[a] + y);
            }
        }
        half *= 2;
    }
    let scale = 1.0 / (n * n) as f32;
    (0..n / 2).map(|i| (re[i] * re[i] + im[i] * im[i]) * scale).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Chords, each for two beats, with a drum on every beat. Tuned a third of a note too high.
    fn song(bpm: f32, chords: &[[f32; 3]]) -> Vec<f32> {
        let beat = 60.0 / bpm;
        (0..RATE as usize * 30)
            .map(|i| {
                let t = i as f32 / RATE as f32;
                let since = t % beat;
                let drum = (TAU * 60.0 * since).sin() * (-since * 25.0).exp();
                let chord = chords[(t / beat / 2.0) as usize % chords.len()];
                let tone: f32 = chord.iter().map(|note| (TAU * 440.0 * 2f32.powf((note + 0.33 - 69.0) / 12.0) * t).sin()).sum();
                0.6 * drum + 0.1 * tone
            })
            .collect()
    }

    #[test]
    fn finds_tempo_and_key() {
        let a_minor = [[57.0, 60.0, 64.0], [62.0, 65.0, 69.0], [64.0, 67.0, 71.0], [57.0, 60.0, 64.0]];
        let g_major = [[55.0, 59.0, 62.0], [60.0, 64.0, 67.0], [62.0, 66.0, 69.0], [55.0, 59.0, 62.0]];
        for (bpm, chords, name) in [(128.0, a_minor, "8A Am"), (92.0, g_major, "9B G"), (140.0, a_minor, "8A Am")] {
            let song = song(bpm, &chords);
            assert_eq!((tempo(&song), key(&song).as_deref()), (Some(bpm as u32), Some(name)));
        }
    }

    #[test]
    fn silence_has_neither() {
        let silence = vec![0.0; RATE as usize * 20];
        assert_eq!((tempo(&silence), key(&silence)), (None, None));
        assert_eq!(tempo(&[0.5; 100]), None);
    }

    #[test]
    fn keys_have_their_place_on_the_wheel() {
        assert_eq!(key_name(0, false), "8B C");
        assert_eq!(key_name(11, false), "1B B");
        assert_eq!(key_name(4, true), "9A Em");
        assert_eq!(key_name(6, true), "11A F#m");
    }
}
