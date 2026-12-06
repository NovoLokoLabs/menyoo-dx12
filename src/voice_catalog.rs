//! Duration-audited voice/context pairs, selected for the ped's own ambient voice.
//! Prefer complete <=5s contexts. Use <=12s contexts only when fewer than four
//! short contexts exist for the requested style. No audio is truncated.

#[derive(Clone, Copy, Debug)]
pub(crate) struct Entry {
    pub hash: u32,
    pub max_ms: u16,
    pub styles: u16,
}

#[path = "voice_catalog_data.rs"]
mod data;

pub(crate) const RANDOM_STYLE: u8 = 11;

pub(crate) fn entries(voice: u32) -> &'static [Entry] {
    let Ok(index) = data::VOICES.binary_search_by_key(&voice, |v| v.0) else {
        return &[];
    };
    let (_, first, count) = data::VOICES[index];
    &data::ENTRIES[first..first + count]
}

fn eligible(entry: &Entry, style: u8, short_only: bool) -> bool {
    entry.max_ms > 0 && entry.max_ms <= if short_only { 5000 } else { 12000 }
        && (style == RANDOM_STYLE || (1..=9).contains(&style) && entry.styles & (1 << style) != 0)
}

pub(crate) fn choose(pool: &[Entry], style: u8, random: u32, recent: &[u32]) -> Option<Entry> {
    let short_count = pool.iter().filter(|e| eligible(e, style, true)).count();
    let short_only = short_count >= 4;
    let prefer_short = short_count > 0 && random % 4 != 3;
    // Prefer avoiding the last four requests; with a small pool avoid at least
    // the last request. A singleton is deliberately still usable.
    for history in [recent, &recent[recent.len().saturating_sub(1)..], &[]] {
        if prefer_short {
            let count = pool.iter().filter(|e| eligible(e, style, true) && !history.contains(&e.hash)).count();
            if count != 0 {
                return pool.iter().filter(|e| eligible(e, style, true) && !history.contains(&e.hash))
                    .nth(random as usize % count).copied();
            }
        }
        let count = pool.iter().filter(|e| eligible(e, style, short_only) && !history.contains(&e.hash)).count();
        if count != 0 {
            return pool.iter().filter(|e| eligible(e, style, short_only) && !history.contains(&e.hash))
                .nth(random as usize % count).copied();
        }
    }
    None
}

// The engine's voice-name helper called by its audio-ped consistency check
// (0xA29685 -> 0xA296E0). RCX is a u32 output, RDX the raw CPed pointer.
// Validate the full prologue and component-getter call before invoking it.
pub(crate) const VOICE_GETTER_PREFIX: &[u8] = &[
    0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20, 0x8b, 0x9a, 0x9c, 0, 0, 0,
    0x48, 0x89, 0xce, 0x48, 0x89, 0xd7, 0x89, 0xd9, 0xe8, 0x26, 0x11, 0x4b, 0x04,
];

#[cfg(test)]
mod tests {
    use super::*;
    fn entry(hash: u32, ms: u16, style: u8) -> Entry {
        Entry { hash, max_ms: ms, styles: 1 << style }
    }
    #[test]
    fn enough_short_lines_excludes_longer_lines() {
        let pool = [entry(1, 1000, 1), entry(2, 2000, 1), entry(3, 3000, 1), entry(4, 5000, 1), entry(5, 12000, 1)];
        for random in 0..50 { assert!(choose(&pool, 1, random, &[]).unwrap().max_ms <= 5000); }
    }
    #[test]
    fn limited_character_can_use_longer_complete_lines() {
        let pool = [entry(1, 4500, 1), entry(2, 11900, 1), entry(3, 12001, 1), entry(4, 0, 1)];
        assert_eq!(choose(&pool, 1, 0, &[1]).unwrap().hash, 2);
        assert!(choose(&pool, 8, 0, &[]).is_none());
    }
    #[test]
    fn no_immediate_repeat_when_small_pool_exhausts_history() {
        let pool = [entry(1, 1000, 1), entry(2, 2000, 1)];
        assert_eq!(choose(&pool, 1, 0, &[1, 2]).unwrap().hash, 1);
        assert!(choose(&[], RANDOM_STYLE, 0, &[]).is_none());
    }
    #[test]
    fn short_lines_remain_preferred_when_long_options_outnumber_them() {
        let mut pool = vec![entry(1, 1000, 1)];
        pool.extend((2..30).map(|h| entry(h, 11000, 1)));
        let short = (0..1000).filter(|r| choose(&pool, 1, *r, &[]).unwrap().max_ms <= 5000).count();
        assert!(short >= 750);
    }
    #[test]
    fn generated_catalogue_is_sorted_bounded_and_style_tagged() {
        assert!(data::VOICES.windows(2).all(|v| v[0].0 < v[1].0));
        for &(voice, _, count) in data::VOICES {
            let pool = entries(voice);
            assert_eq!(pool.len(), count);
            assert!(pool.windows(2).all(|e| e[0].hash < e[1].hash));
            assert!(pool.iter().all(|e| e.hash != 0 && e.max_ms > 0 && e.max_ms <= 12000 && e.styles != 0));
        }
    }
}
